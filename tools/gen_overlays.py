#!/usr/bin/env python3
"""Generates crates/td-data/src/overlays.rs from EA's C++ (ODATA.CPP, DEFINES.H).

Overlays are walls, Tiberium, concrete, crates and the like: one per cell, drawn over
the terrain. The script cross-checks three things: the OverlayType enum order in
DEFINES.H, the OverlayTypeClass::Pointers[] order in ODATA.CPP (which As_Reference
indexes), and each object's own OVERLAY_* argument. Every object must appear in
Pointers[] exactly once.

Usage: gen_overlays.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/overlays.rs
"""
import re
import sys
from pathlib import Path

src = Path(sys.argv[1])
defines = (src / "DEFINES.H").read_text(encoding="latin-1")
odata = (src / "ODATA.CPP").read_text(encoding="latin-1")


def fail(msg):
    sys.exit(f"gen_overlays: {msg}")


def strip_comments(text):
    """Blanks out // and /* */ comments, leaving string literals alone."""
    token = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"', re.S)
    return token.sub(lambda m: m.group(0) if m.group(0).startswith('"') else " ", text)


def call_args(text, start):
    """Splits the argument list whose '(' is at text[start] on top-level commas."""
    depth, args, cur = 0, [], []
    for i in range(start, len(text)):
        ch = text[i]
        if ch == "(":
            depth += 1
            if depth == 1:
                continue
        elif ch == ")":
            depth -= 1
            if depth == 0:
                args.append("".join(cur).strip())
                return [" ".join(a.split()) for a in args]
        elif ch == "," and depth == 1:
            args.append("".join(cur).strip())
            cur = []
            continue
        cur.append(ch)
    fail("unbalanced parentheses")


def enum_values(name, prefix, base):
    m = re.search(rf"typedef enum {name}\s*:\s*([\w ]+?)\s*\{{(.*?)\}}\s*{name};", defines, re.S)
    if not m:
        fail(f"no {name} enum in DEFINES.H")
    if m.group(1) != base:
        fail(f"{name} is based on '{m.group(1)}', expected '{base}'")
    values, none = [], None
    for line in strip_comments(m.group(2)).splitlines():
        e = re.match(rf"\s*({prefix}_\w+)\s*(?:=\s*([^,]+))?,?\s*$", line)
        if not e:
            if line.strip():
                fail(f"can't parse {name} line: {line.strip()}")
            continue
        ident, value = e.groups()
        if ident == f"{prefix}_NONE":
            none = int(value)
        elif ident == f"{prefix}_FIRST":
            if value.strip() != "0":
                fail(f"{prefix}_FIRST is {value}")
        elif ident == f"{prefix}_COUNT":
            if value:
                fail(f"{prefix}_COUNT has an explicit value")
        elif value:
            fail(f"{ident} has an explicit value")
        else:
            values.append(ident)
    return values, none


# OverlayType enum order: the numbers OverlayTypeClass::Pointers[] is indexed by.
enum, none = enum_values("OverlayType", "OVERLAY", "char")
if none != -1:
    fail(f"OVERLAY_NONE is {none}; lib.rs says -1")

# Pointers[]: the object for each enum value, in order.
m = re.search(r"OverlayTypeClass const \* const OverlayTypeClass::Pointers\[OVERLAY_COUNT\]\s*=\s*\{(.*?)\};",
              odata, re.S)
if not m:
    fail("no OverlayTypeClass::Pointers[] in ODATA.CPP")
ptrs = m.group(1)
pointers = re.findall(r"&(\w+)\s*,?\s*//\s*(OVERLAY_\w+)", ptrs)
if len(pointers) != ptrs.count("&"):
    fail("some Pointers[] entries didn't parse")
if [e for _, e in pointers] != enum:
    fail("Pointers[] comments don't match the OverlayType enum order")
if len({v for v, _ in pointers}) != len(pointers):
    fail("an object appears twice in Pointers[]")

# Check As_Reference really is *Pointers[type].
typeh = (src / "TYPE.H").read_text(encoding="latin-1")
if not re.search(r"static OverlayTypeClass const &\s*As_Reference\(OverlayType type\)\s*"
                 r"\{return \*Pointers\[type\];\};", typeh):
    fail("OverlayTypeClass::As_Reference isn't *Pointers[type]")

# The constructor's parameters, so a reordered signature can't slip through.
code = strip_comments(odata)
ctor = re.search(r"OverlayTypeClass::OverlayTypeClass\s*\(", code)
PARAMS = ["OverlayType iconset", "char const *ininame", "int fullname", "LandType ground",
          "int damagelevels", "int damagepoints", "bool isradarvisible", "bool iswooden",
          "bool istarget", "bool iscrushable", "bool istiberium", "bool high", "bool theater",
          "bool walltype", "bool iscrate"]
if not ctor or call_args(code, ctor.end() - 1) != PARAMS:
    fail("OverlayTypeClass constructor signature changed")

# Each OverlayTypeClass object (comments stripped, so commented-out ones don't count).
decl = re.compile(r"\b(?:(?:static|volatile)\s+)*OverlayTypeClass\s+const\s+(\w+)\s*\(")
objects = {}
for d in decl.finditer(code):
    args = call_args(code, d.end() - 1)
    if len(args) != len(PARAMS):
        fail(f"{d.group(1)} has {len(args)} arguments, expected {len(PARAMS)}")
    objects[d.group(1)] = args
if set(objects) != {v for v, _ in pointers}:
    fail(f"objects and Pointers[] differ: {sorted(set(objects) ^ {v for v, _ in pointers})}")

LAND = {"LAND_CLEAR": "Clear", "LAND_ROAD": "Road", "LAND_WATER": "Water", "LAND_ROCK": "Rock",
        "LAND_WALL": "Wall", "LAND_TIBERIUM": "Tiberium", "LAND_BEACH": "Beach"}


def boolean(var, v):
    if v not in ("true", "false"):
        fail(f"{var}: expected true/false, got {v}")
    return v


def integer(var, v, hi):
    if not re.fullmatch(r"\d+", v) or int(v) > hi:
        fail(f"{var}: expected an integer 0..{hi}, got {v}")
    return int(v)


rows = []
for index, (var, enum_name) in enumerate(pointers):
    (otype, ini, fullname, ground, levels, points, radar, wooden, target, crushable, tiberium,
     high, theater, wall, crate) = objects[var]
    if otype != enum_name:
        fail(f"{var} says {otype} but sits at {enum_name}")
    if not re.fullmatch(r'"\w+"', ini):
        fail(f"{var}: bad INI name {ini}")
    if not re.fullmatch(r"TXT_\w+", fullname):
        fail(f"{var}: bad full name {fullname}")
    if ground not in LAND:
        fail(f"{var}: unknown land {ground}")
    rows.append(
        f"    OverlayType {{ id: {index}, name: {ini}, full_name: \"{fullname}\", "
        f"land: LandType::{LAND[ground]}, damage_levels: {integer(var, levels, 255)}, "
        f"damage_points: {integer(var, points, 65535)}, "
        f"is_radar_visible: {boolean(var, radar)}, is_wooden: {boolean(var, wooden)}, "
        f"is_target: {boolean(var, target)}, is_crushable: {boolean(var, crushable)}, "
        f"is_tiberium: {boolean(var, tiberium)}, is_high: {boolean(var, high)}, "
        f"is_theater: {boolean(var, theater)}, is_wall: {boolean(var, wall)}, "
        f"is_crate: {boolean(var, crate)} }}, // {enum_name}"
    )

print(f"""// @generated by tools/gen_overlays.py from EA's ODATA.CPP and DEFINES.H. Do not edit.
//
// port: ODATA.CPP OverlayTypeClass objects and OverlayTypeClass::Pointers[]

use crate::{{LandType, OverlayType}};

/// Every overlay type, indexed by its number (the OverlayType enum).
pub static OVERLAYS: [OverlayType; {len(rows)}] = [
{chr(10).join(rows)}
];""")
