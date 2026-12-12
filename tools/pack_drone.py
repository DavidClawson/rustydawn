#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow>=11", "numpy>=2"]
# ///
"""Packs the drone and its team into expansion/, in the Remaster's format.

    tools/pack_drone.py ../assetpipeline

The pictures are our own: modelled and rendered by assetpipeline, which packs
vehicles itself (its `asset.py remaster`) but not soldiers or aircraft. This
uses its code for the colours and the files, so they match.

The team is one soldier to the game, and drawn as two: one who throws the
drone and keeps watch, and one who flies it. The frames, each for eight
facings, are in the order `DRONE_TEAM_DOS` in td-data's `expansion.rs` has.
"""

import json
import sys
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent
PIPELINE = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(PIPELINE))

import asset  # noqa: E402
import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

CANVAS = 256  # 48 classic pixels

# What each of the two does in each of the team's moves: the clip, and which
# of its frames.
MOVES = [
    ("stand", ("stand", [0]), ("stand", [0])),
    ("walk", ("walk", [0, 1, 2, 3, 4, 5]), ("walk", [3, 4, 5, 0, 1, 2])),
    ("launch", ("launch", [0, 1, 2]), ("fly", [0, 0, 0])),
    ("fly", ("fire", [0, 0]), ("fly", [0, 1])),
    ("lie_down", ("lie_down", [0, 1]), ("lie_down", [0, 1])),
    ("prone", ("prone", [0]), ("prone", [0])),
    ("crawl", ("crawl", [0, 1, 2, 3]), ("crawl", [2, 3, 0, 1])),
    ("die", ("die", [0, 1, 2, 3, 4]), ("die", [0, 1, 2, 3, 4])),
    ("get_up", ("lie_down", [1, 0]), ("lie_down", [1, 0])),
]
# Where their feet are, right and down of the canvas's middle.
CREW, PILOT = (-19, -14), (21, -4)


class Unit:
    """A rendered unit's frames: the body in the Remaster's green, and its
    shadow."""

    def __init__(self, name):
        out = PIPELINE / "out" / name
        part = json.loads((out / "unit.json").read_text())["parts"][0]
        self.size, self.clips = part["canvas"], part["clips"]
        self.sheets = []
        for suffix in ("", "_team", "_shadow"):
            sheet = asset.load(out / f"body{suffix}.png")
            sheet[..., :3] = asset.to_linear(sheet[..., :3])
            self.sheets.append(sheet)

    def frame(self, i):
        y, x = (v * self.size for v in divmod(i, asset.COLUMNS))
        own, team, shadow = (s[y : y + self.size, x : x + self.size] for s in self.sheets)
        return own, team, shadow

    def pose(self, clip, facing, step):
        clip = self.clips[clip]
        return self.frame(clip["start"] + facing * clip["count"] + step)


def green(own, team):
    return asset.merge(asset.painted_green(team), own)


def put(canvas, picture, at):
    """Lays a frame on the canvas, its middle `at` right and down of the
    canvas's."""
    size = picture.shape[0]
    whole = np.zeros_like(canvas)
    left, top = (canvas.shape[1] - size) // 2 + at[0], (canvas.shape[0] - size) // 2 + at[1]
    x0, y0 = max(left, 0), max(top, 0)
    x1, y1 = min(left + size, canvas.shape[1]), min(top + size, canvas.shape[0])
    whole[y0:y1, x0:x1] = picture[y0 - top : y1 - top, x0 - left : x1 - left]
    return asset.merge(whole, canvas)


def blank():
    return np.zeros((CANVAS, CANVAS, 4), np.float32)


def bolder(frame):
    """Its rotors a blur that shows against grass, at the size it's drawn."""
    frame = frame.copy()
    frame[..., 3] = np.minimum(frame[..., 3] * 2.2, 1)
    return frame


def shade(a, b):
    """Two shadows together are no darker than one."""
    return np.where(a[..., 3:] >= b[..., 3:], a, b)


def pack(name, pictures):
    target = ROOT / "expansion" / "UNITS" / f"{name}.ZIP"
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as out:
        def add(file, data):
            # A fixed date, so the same pictures always make the same file.
            out.writestr(zipfile.ZipInfo(file, (1995, 8, 31, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)

        for i, picture in enumerate(pictures):
            ys, xs = np.nonzero(picture[..., 3] > 1 / 255)
            x0, y0, x1, y1 = int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1
            assert 0 < x0 and 0 < y0 and x1 < CANVAS and y1 < CANVAS, f"{name} {i} is cut off"
            stem = f"{name.lower()}-{i:04}"
            add(f"{stem}.tga", asset.tga(picture[y0:y1, x0:x1]))
            meta = {"size": [CANVAS, CANVAS], "crop": [x0, y0, x1, y1]}
            add(f"{stem}.meta", json.dumps(meta, separators=(",", ":")))
    print(f"{target.relative_to(ROOT)}: {len(pictures)} frames, {target.stat().st_size // 1024} KB")


def team_frames(crew, pilot):
    for _, (crew_clip, crew_steps), (pilot_clip, pilot_steps) in MOVES:
        for facing in range(8):
            for a, b in zip(crew_steps, pilot_steps):
                one, two = crew.pose(crew_clip, facing, a), pilot.pose(pilot_clip, facing, b)
                picture = shade(put(blank(), one[2], CREW), put(blank(), two[2], PILOT))
                for (own, team, _), at in ((one, CREW), (two, PILOT)):
                    picture = put(picture, green(own, team), at)
                yield picture


def icon(crew, pilot, drone):
    """The sidebar's picture, in desert tan: the team, and the drone above."""
    def tan(frame):
        own, team, _ = frame
        team = team.copy()
        team[..., :3] *= asset.to_linear(np.array(asset.TEAMS["gold"]) / 255)
        return asset.merge(team, own)

    h, w = 108, 144
    fade = np.linspace(0, 1, h, dtype=np.float32)[:, None, None]
    back = np.ones((h, w, 4), np.float32)
    back[..., :3] = np.array([0.05, 0.065, 0.08]) * (1 - fade) + np.array([0.23, 0.17, 0.09]) * fade
    back = put(back, tan(crew.pose("launch", 3, 2)), (-28, 33))
    back = put(back, tan(pilot.pose("fly", 3, 0)), (6, 35))
    back = put(back, tan(drone.frame(12)), (34, -20))
    image = Image.fromarray((np.clip(asset.to_srgb(back[..., :3]), 0, 1) * 255).round().astype(np.uint8))
    image.resize((64, 48), Image.LANCZOS).save(ROOT / "expansion" / "ICONS" / "UAVTEAM.png", optimize=True)


crew, pilot, drone = Unit("drone_crew"), Unit("drone_pilot"), Unit("drone")
pack("UAVTEAM", list(team_frames(crew, pilot)))
# Its shadow is the game's: it's a way off, and gets nearer as it lands.
pack("UAV", [put(blank(), bolder(green(*drone.frame(i)[:2])), (0, 0)) for i in range(32)])
icon(crew, pilot, drone)
at = 0
for move, (_, steps), _ in MOVES:
    print(f"  {move}: from {at}, {len(steps)} a facing")
    at += 8 * len(steps)
