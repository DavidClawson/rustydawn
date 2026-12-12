#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow>=11", "numpy>=2"]
# ///
"""Makes the drone team's picture for the Remastered sidebar.

    tools/large_icon.py ../assetpipeline-large

It's the small picture's scene (`icon` in pack_drone.py) at 341×256, so it
needs the renders that much bigger: a copy of assetpipeline whose
drone_crew, drone_pilot and drone units have `scale` multiplied by 341/144,
and of their clips only the crew's `launch` and the pilot's `fly`, with the
drone in 8 facings. The other new units' pictures are assetpipeline's own
`_HD` ones, at this size.
"""

import json
import sys
from pathlib import Path

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent
PIPELINE = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(PIPELINE))

import asset  # noqa: E402
import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

W, H = 341, 256
LARGER = W / 144


def tan(unit, clip, facing, step):
    """A frame in GDI's colours."""
    out = PIPELINE / "out" / unit
    part = json.loads((out / "unit.json").read_text())["parts"][0]
    size = part["canvas"]
    i = facing
    if clip:
        c = part["clips"][clip]
        i = c["start"] + facing * c["count"] + step
    y, x = (v * size for v in divmod(i, asset.COLUMNS))
    own, team = (asset.load(out / f"body{s}.png")[y : y + size, x : x + size] for s in ("", "_team"))
    own[..., :3], team[..., :3] = asset.to_linear(own[..., :3]), asset.to_linear(team[..., :3])
    team[..., :3] *= asset.to_linear(np.array(asset.TEAMS["gold"]) / 255)
    return asset.merge(team, own)


def put(canvas, picture, at):
    """Lays a frame on the canvas, its middle `at` (in the small picture's
    pixels) from the canvas's."""
    size = picture.shape[0]
    left = (W - size) // 2 + round(at[0] * LARGER)
    top = (H - size) // 2 + round(at[1] * LARGER)
    x0, y0, x1, y1 = max(left, 0), max(top, 0), min(left + size, W), min(top + size, H)
    whole = np.zeros_like(canvas)
    whole[y0:y1, x0:x1] = picture[y0 - top : y1 - top, x0 - left : x1 - left]
    return asset.merge(whole, canvas)


fade = np.linspace(0, 1, H, dtype=np.float32)[:, None, None]
back = np.ones((H, W, 4), np.float32)
back[..., :3] = np.array([0.05, 0.065, 0.08]) * (1 - fade) + np.array([0.23, 0.17, 0.09]) * fade
back = put(back, tan("drone_crew", "launch", 3, 2), (-28, 33))
back = put(back, tan("drone_pilot", "fly", 3, 0), (6, 35))
back = put(back, tan("drone", None, 3, 0), (34, -20))
image = (np.clip(asset.to_srgb(back[..., :3]), 0, 1) * 255).round().astype(np.uint8)
Image.fromarray(image).save(ROOT / "expansion" / "ICONS" / "UAVTEAM_HD.png", optimize=True)
