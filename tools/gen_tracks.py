#!/usr/bin/env python3
"""Generates crates/td-data/src/tracks.rs from EA's C++ (DRIVE.CPP, DRIVE.H, DEFINES.H, DISPLAY.H).

Tracks are the paths a vehicle's centre follows, one step per 10 leptons of
travel, to drive into the next cell or curve round a corner. DriveClass has
thirteen raw tracks (Track1..Track13), RawTracks[] (each track with its jump,
entry and per-cell indexes) and TrackControl[] (which raw track, mirrored how,
for each pair of path facings).

Offsets are kept as the 32-bit COORDINATE the C++ computes: XYP_COORD adds the
y word shifted up to a possibly negative x, so a negative x borrows one from y,
and the game reads them back with Coord_X/Coord_Y like any coordinate.

Usage: gen_tracks.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/tracks.rs
"""
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # no tools/__pycache__ from importing cpp_source
from cpp_source import check_macros, define, evaluate, fail, read_source, strip_comments

src = Path(sys.argv[1])
check_macros(src)
defines = strip_comments((src / "DEFINES.H").read_text(encoding="latin-1"))
display = strip_comments((src / "DISPLAY.H").read_text(encoding="latin-1"))
function_h = strip_comments((src / "FUNCTION.H").read_text(encoding="latin-1"))
drive_h = strip_comments((src / "DRIVE.H").read_text(encoding="latin-1"))
code = read_source(src, "DRIVE.CPP")

# The pixel and lepton sizes XYP_COORD scales by.
sizes = {}
for name in ["ICON_PIXEL_W", "ICON_PIXEL_H", "ICON_LEPTON_W", "ICON_LEPTON_H"]:
    sizes[name] = evaluate(define(display, name, "DISPLAY.H"), {})
for name, alias in [("CELL_PIXEL_W", "ICON_PIXEL_W"), ("CELL_PIXEL_H", "ICON_PIXEL_H")]:
    if define(display, name, "DISPLAY.H") != alias:
        fail(f"{name} is no longer {alias}")
    sizes[name] = sizes[alias]
if sizes["ICON_LEPTON_W"] != 256 or sizes["ICON_PIXEL_W"] != 24:
    fail("cells are no longer 256 leptons and 24 pixels across")
xyp = define(function_h, r"XYP_COORD\(x,y\)", "FUNCTION.H")
if re.sub(r"\s", "", xyp) != ("(unsignedlong)(((x)*ICON_LEPTON_W)/CELL_PIXEL_W+"
                              "((((y)*ICON_LEPTON_H)/CELL_PIXEL_H)<<16))"):
    fail(f"XYP_COORD changed: {xyp}")


def c_div(a, b):
    """C's integer division, which truncates toward zero."""
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def xyp_coord(x, y):
    lx = c_div(x * sizes["ICON_LEPTON_W"], sizes["CELL_PIXEL_W"])
    ly = c_div(y * sizes["ICON_LEPTON_H"], sizes["CELL_PIXEL_H"])
    return (lx + (ly << 16)) & 0xFFFFFFFF


# The DirType constants, whose values are written as shifts.
m = re.search(r"typedef enum DirType\s*:\s*unsigned char\s*\{(.*?)\}\s*DirType;", defines, re.S)
if not m:
    fail("no DirType enum in DEFINES.H")
dirs = {}
for entry in m.group(1).split(","):
    if not entry.strip():
        continue
    e = re.fullmatch(r"\s*(DIR_\w+)\s*=\s*(.+?)\s*", entry)
    if not e:
        fail(f"can't parse DirType entry {entry.strip()}")
    expr = re.sub(r"(\d+)\s*<<\s*(\d+)", lambda s: str(int(s.group(1)) << int(s.group(2))), e.group(2))
    dirs[e.group(1)] = evaluate(expr, {})
if (dirs["DIR_N"], dirs["DIR_E"], dirs["DIR_SW"], dirs["DIR_SW_X2"]) != (0, 64, 160, 144):
    fail("DirType values changed")


def direction(v):
    v = re.sub(r"\(DirType\)", "", v).strip()
    value = evaluate(v, dirs)
    if not 0 <= value <= 255:
        fail(f"direction {v} is out of range")
    return value


def offset(v):
    v = v.strip()
    x = re.fullmatch(r"XYP_COORD\(\s*(-?\d+)\s*,\s*(-?\d+)\s*\)", v)
    if x:
        return xyp_coord(int(x.group(1)), int(x.group(2)))
    h = re.fullmatch(r"0x([0-9A-Fa-f]{1,8})L?", v)
    if h:
        return int(h.group(1), 16)
    fail(f"can't read track offset {v}")


# The track structures' layouts, so a reordered field can't slip through.
for struct, fields in [
    ("TurnTrackType", ["char Track", "char StartTrack", "DirType Facing", "DriveClass::TrackControlType Flag"]),
    ("TrackType", ["COORDINATE Offset", "DirType Facing"]),
    ("RawTrackType", ["DriveClass::TrackType const * Track", "int Jump", "int Entry", "int Cell"]),
]:
    s = re.search(r"typedef struct\s*\{([^}]*)\}\s*" + struct + ";", drive_h)
    if not s:
        fail(f"no {struct} in DRIVE.H")
    got = [re.sub(r"\s+", " ", f).strip() for f in s.group(1).split(";") if f.strip()]
    if got != fields:
        fail(f"{struct} fields changed: {got}")
flags = {}
f = re.search(r"typedef enum TrackControlType\s*:\s*unsigned char\s*\{(.*?)\}\s*TrackControlType;", drive_h, re.S)
if not f:
    fail("no TrackControlType in DRIVE.H")
for name, value in re.findall(r"(F_\w*)\s*=\s*(0x[0-9A-Fa-f]+)", f.group(1)):
    flags[name] = int(value, 16)
if flags != {"F_": 0, "F_T": 1, "F_X": 2, "F_Y": 4, "F_D": 8}:
    fail(f"TrackControlType flags changed: {flags}")

# The raw tracks.
tracks = {}
for t in re.finditer(r"DriveClass::TrackType const DriveClass::(Track\d+)\[(\d*)\]\s*=\s*\{(.*?)\};", code, re.S):
    steps = re.findall(r"\{\s*(XYP_COORD\([^()]*\)|0x[0-9A-Fa-f]+L?)\s*,\s*([^{}]+?)\s*\}", t.group(3))
    leftover = re.sub(r"\{[^{}]*\}|[\s,]", "", t.group(3))
    if leftover:
        fail(f"{t.group(1)} has entries that aren't {{offset, facing}}: {leftover[:40]}")
    if t.group(2) and int(t.group(2)) != len(steps):
        fail(f"{t.group(1)} declares {t.group(2)} steps but lists {len(steps)}")
    tracks[t.group(1)] = [(offset(o), direction(d)) for o, d in steps]
if sorted(tracks) != sorted(f"Track{i}" for i in range(1, 14)):
    fail(f"expected Track1..Track13, found {sorted(tracks)}")

raw = re.search(r"DriveClass::RawTrackType const DriveClass::RawTracks\[(\d+)\]\s*=\s*\{(.*?)\};", code, re.S)
if not raw:
    fail("no RawTracks[]")
raw_rows = re.findall(r"\{\s*(Track\d+)\s*,\s*(-?\d+)\s*,\s*(-?\d+)\s*,\s*(-?\d+)\s*\}", raw.group(2))
if len(raw_rows) != int(raw.group(1)) or [r[0] for r in raw_rows] != [f"Track{i}" for i in range(1, 14)]:
    fail("RawTracks[] isn't Track1..Track13 in order")

control = re.search(r"DriveClass::TurnTrackType const DriveClass::TrackControl\[(\d+)\]\s*=\s*\{(.*?)\};",
                    code, re.S)
if not control:
    fail("no TrackControl[]")
control_rows = []
for c in re.finditer(r"\{\s*(\d+)\s*,\s*(\d+)\s*,\s*(DIR_\w+)\s*,\s*(.*?)\s*\}\s*,?", control.group(2)):
    flag_expr = re.sub(r"\(DriveClass::TrackControlType\)", "", c.group(4)).strip()
    names = re.findall(r"F_\w*", flag_expr)
    if re.sub(r"F_\w*|[()|\s]", "", flag_expr) or any(n not in flags for n in names):
        fail(f"can't read track flags {c.group(4)}")
    value = 0
    for n in names:
        value |= flags[n]
    track, start = int(c.group(1)), int(c.group(2))
    if track > 13 or start > 13:
        fail(f"TrackControl entry names track {track}/{start}")
    control_rows.append((track, start, dirs[c.group(3)], value))
if len(control_rows) != int(control.group(1)):
    fail(f"TrackControl[] declares {control.group(1)} entries but lists {len(control_rows)}")

out = ["// @generated by tools/gen_tracks.py from EA's DRIVE.CPP, DRIVE.H, DEFINES.H and DISPLAY.H. Do not edit.",
       "//",
       "// port: DRIVE.CPP DriveClass::Track1..Track13, RawTracks[] and TrackControl[]",
       "",
       "use crate::{RawTrack, TrackStep, TurnTrack};",
       ""]
for i in range(1, 14):
    steps = tracks[f"Track{i}"]
    out.append(f"static TRACK{i}: [TrackStep; {len(steps)}] = [")
    for o, d in steps:
        out.append(f"    TrackStep {{ offset: 0x{o:08X}, facing: {d} }},")
    out.append("];")
out.append("")
out.append("/// The raw tracks (`RawTracks[]`): track `n` in [`TRACK_CONTROL`] is entry `n - 1`.")
out.append(f"pub static RAW_TRACKS: [RawTrack; {len(raw_rows)}] = [")
for name, jump, entry, cell in raw_rows:
    out.append(f"    RawTrack {{ steps: &{name.upper()}, jump: {jump}, entry: {entry}, cell: {cell} }},")
out.append("];")
out.append("")
out.append("/// Which track to drive for each pair of facings (`from * 8 + to`), then the")
out.append("/// refinery and factory tracks.")
out.append(f"pub static TRACK_CONTROL: [TurnTrack; {len(control_rows)}] = [")
for i, (track, start, facing, flag) in enumerate(control_rows):
    note = f"{i // 8}-{i % 8}" if i < 64 else ["back into refinery", "out of refinery", "out of factory"][i - 64]
    out.append(f"    TurnTrack {{ track: {track}, start_track: {start}, facing: {facing}, flag: {flag} }}, // {note}")
out.append("];")
print("\n".join(out))
