#!/usr/bin/env python3
"""Generates crates/td-data/src/terrains.rs from EA's C++ (TDATA.CPP, DEFINES.H).

Terrain objects are trees and rocks: map objects that occupy cells and can be
destroyed. The script cross-checks three things: the TerrainType enum order in
DEFINES.H, the TerrainTypeClass::Pointers[] order in TDATA.CPP (which As_Reference
indexes), and each object's own TERRAIN_* argument. Every object must appear in
Pointers[] exactly once. It also evaluates the _List* occupy/overlap arrays (cell
offsets written with MAP_CELL_W, ending in REFRESH_EOL) and each XYP_COORD(x,y)
center base, reading MAP_CELL_W, REFRESH_EOL and the pixel/lepton sizes from
DEFINES.H, DISPLAY.H and FUNCTION.H.

Usage: gen_terrains.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/terrains.rs
"""
import re
import sys
from pathlib import Path

src = Path(sys.argv[1])
defines = (src / "DEFINES.H").read_text(encoding="latin-1")
tdata = (src / "TDATA.CPP").read_text(encoding="latin-1")


def fail(msg):
    sys.exit(f"gen_terrains: {msg}")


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


# TerrainType enum order: the numbers TerrainTypeClass::Pointers[] is indexed by.
enum, none = enum_values("TerrainType", "TERRAIN", "char")
if none != -1:
    fail(f"TERRAIN_NONE is {none}; lib.rs says -1")

# Pointers[]: the object for each enum value, in order.
m = re.search(r"TerrainTypeClass const \* const TerrainTypeClass::Pointers\[TERRAIN_COUNT\]\s*=\s*\{(.*?)\};",
              tdata, re.S)
if not m:
    fail("no TerrainTypeClass::Pointers[] in TDATA.CPP")
ptrs = m.group(1)
pointers = re.findall(r"&(\w+)\s*,?\s*//\s*(TERRAIN_\w+)", ptrs)
if len(pointers) != ptrs.count("&"):
    fail("some Pointers[] entries didn't parse")
if [e for _, e in pointers] != enum:
    fail("Pointers[] comments don't match the TerrainType enum order")
if len({v for v, _ in pointers}) != len(pointers):
    fail("an object appears twice in Pointers[]")

# Check As_Reference really is *Pointers[type].
typeh = (src / "TYPE.H").read_text(encoding="latin-1")
if not re.search(r"static TerrainTypeClass const &\s*As_Reference\(TerrainType type\)\s*"
                 r"\{return \*Pointers\[type\];\};", typeh):
    fail("TerrainTypeClass::As_Reference isn't *Pointers[type]")

# The constructor's parameters, so a reordered signature can't slip through.
code = strip_comments(tdata)
ctor = re.search(r"TerrainTypeClass::TerrainTypeClass\s*\(", code)
PARAMS = ["TerrainType terrain", "int theater", "COORDINATE centerbase", "bool is_spawn",
          "bool is_destroyable", "bool is_transformable", "bool is_flammable", "bool is_crushable",
          "bool is_selectable", "bool is_legal_target", "bool is_insignificant", "bool is_immune",
          "char const *ininame", "int fullname", "unsigned short strength", "ArmorType armor",
          "short const *occupy", "short const *overlap"]
if not ctor or call_args(code, ctor.end() - 1) != PARAMS:
    fail("TerrainTypeClass constructor signature changed")


def define(text, name, where):
    m = re.search(rf"^\s*#define\s+{name}\s+(.+?)\s*$", strip_comments(text), re.M)
    if not m:
        fail(f"no #define {name} in {where}")
    return m.group(1)


# Constants the occupy/overlap lists and XYP_COORD are built from.
x_bits = int(define(defines, "MAP_CELL_MAX_X_BITS", "DEFINES.H"))
if define(defines, "MAP_CELL_W", "DEFINES.H") != "(1<<MAP_CELL_MAX_X_BITS)":
    fail("MAP_CELL_W isn't (1<<MAP_CELL_MAX_X_BITS)")
MAP_CELL_W = 1 << x_bits
REFRESH_EOL = int(define(defines, "REFRESH_EOL", "DEFINES.H"))

display = (src / "DISPLAY.H").read_text(encoding="latin-1")
ICON_LEPTON_W = int(define(display, "ICON_LEPTON_W", "DISPLAY.H"))
ICON_LEPTON_H = int(define(display, "ICON_LEPTON_H", "DISPLAY.H"))
if define(display, "CELL_PIXEL_W", "DISPLAY.H") != "ICON_PIXEL_W" or \
        define(display, "CELL_PIXEL_H", "DISPLAY.H") != "ICON_PIXEL_H":
    fail("CELL_PIXEL_W/H aren't ICON_PIXEL_W/H")
CELL_PIXEL_W = int(define(display, "ICON_PIXEL_W", "DISPLAY.H"))
CELL_PIXEL_H = int(define(display, "ICON_PIXEL_H", "DISPLAY.H"))

# TDATA.CPP includes function.h, whose XYP_COORD converts a pixel offset into a COORDINATE.
function_h = (src / "FUNCTION.H").read_text(encoding="latin-1")
XYP = ("(unsigned long)(((x)*ICON_LEPTON_W)/CELL_PIXEL_W + "
       "((((y)*ICON_LEPTON_H)/CELL_PIXEL_H)<<16))")
if define(function_h, r"XYP_COORD\(x,y\)", "FUNCTION.H") != XYP:
    fail("XYP_COORD's definition changed")


def xyp_coord(x, y):
    return (x * ICON_LEPTON_W) // CELL_PIXEL_W + (((y * ICON_LEPTON_H) // CELL_PIXEL_H) << 16)


# Strength constants local to TDATA.CPP.
strengths = dict(re.findall(r"^\s*#define\s+(TREE_\w+)\s+(\d+)\s*$", code, re.M))


def offset(expr):
    """Evaluates one occupy/overlap list element, e.g. MAP_CELL_W*2+1."""
    expr = expr.replace("MAP_CELL_W", str(MAP_CELL_W)).replace(" ", "")
    if not re.fullmatch(r"\d+(?:[*+]\d+)*", expr):
        fail(f"can't evaluate list element {expr}")
    total = 0
    for term in expr.split("+"):
        product = 1
        for factor in term.split("*"):
            product *= int(factor)
        total += product
    if total >= REFRESH_EOL:
        fail(f"list element {expr} reaches REFRESH_EOL")
    return total


# The occupy/overlap lists: cell offsets from the object's upper-left cell, ending
# with REFRESH_EOL. The terminator is dropped; the slice length carries it.
lists = {}
for name, values in re.findall(r"static short const (_List\w+)\[\]\s*=\s*\{([^}]*)\};", code):
    items = [v.strip() for v in values.split(",")]
    if items[-1] != "REFRESH_EOL" or "REFRESH_EOL" in items[:-1]:
        fail(f"{name} isn't terminated by a single trailing REFRESH_EOL")
    if name in lists:
        fail(f"{name} defined twice")
    lists[name] = [offset(v) for v in items[:-1]]
if len(lists) != len(re.findall(r"\b_List\w+\[\]", code)):
    fail("some _List arrays didn't parse")


def offsets(var, arg):
    """A list argument: NULL (Occupy_List/Overlap_List then return just REFRESH_EOL) or a _List."""
    if arg == "NULL":
        return [], "NULL"
    m = re.fullmatch(r"\(short const \*\)\s*(_List\w+)", arg)
    if not m or m.group(1) not in lists:
        fail(f"{var}: unknown list {arg}")
    return lists[m.group(1)], m.group(1)


# Each TerrainTypeClass object (comments stripped, so commented-out ones don't count).
decl = re.compile(r"\b(?:(?:static|volatile)\s+)*TerrainTypeClass\s+const\s+(\w+)\s*\(")
objects = {}
for d in decl.finditer(code):
    args = call_args(code, d.end() - 1)
    if len(args) != len(PARAMS):
        fail(f"{d.group(1)} has {len(args)} arguments, expected {len(PARAMS)}")
    objects[d.group(1)] = args
if set(objects) != {v for v, _ in pointers}:
    fail(f"objects and Pointers[] differ: {sorted(set(objects) ^ {v for v, _ in pointers})}")

THEATER = {"THEATERF_DESERT": "DESERT", "THEATERF_JUNGLE": "JUNGLE",
           "THEATERF_TEMPERATE": "TEMPERATE", "THEATERF_WINTER": "WINTER"}
ARMOR = {"ARMOR_NONE": "None", "ARMOR_WOOD": "Wood", "ARMOR_ALUMINUM": "Aluminum",
         "ARMOR_STEEL": "Steel", "ARMOR_CONCRETE": "Concrete"}


def boolean(var, v):
    if v not in ("true", "false"):
        fail(f"{var}: expected true/false, got {v}")
    return v


rows = []
for index, (var, enum_name) in enumerate(pointers):
    (ttype, theaters, center, spawn, destroyable, transformable, flammable, crushable,
     selectable, legal_target, insignificant, immune, ini, fullname, strength, armor,
     occupy, overlap) = objects[var]
    if ttype != enum_name:
        fail(f"{var} says {ttype} but sits at {enum_name}")
    flags = theaters.replace(" ", "").split("|")
    if any(t not in THEATER for t in flags):
        fail(f"{var}: unknown theaters {theaters}")
    m = re.fullmatch(r"XYP_COORD\((\d+),(\d+)\)", center.replace(" ", ""))
    if not m:
        fail(f"{var}: center base {center} isn't XYP_COORD(x,y)")
    x, y = int(m.group(1)), int(m.group(2))
    if not re.fullmatch(r'"\w+"', ini):
        fail(f"{var}: bad INI name {ini}")
    if not re.fullmatch(r"TXT_\w+", fullname):
        fail(f"{var}: bad full name {fullname}")
    value = strengths.get(strength, strength)
    if not re.fullmatch(r"\d+", value) or int(value) > 0xFFFF:
        fail(f"{var}: bad strength {strength}")
    if armor not in ARMOR:
        fail(f"{var}: unknown armor {armor}")
    occ, occ_name = offsets(var, occupy)
    ovl, ovl_name = offsets(var, overlap)
    theater_expr = " | ".join(f"Theaters::{THEATER[t]}.0" for t in flags)
    rows.append(
        f"    TerrainType {{ id: {index}, name: {ini}, full_name: \"{fullname}\", "
        f"theaters: Theaters({theater_expr}), center_base_x: {x}, center_base_y: {y}, "
        f"center_base: 0x{xyp_coord(x, y):08X}, "
        f"is_spawn: {boolean(var, spawn)}, is_destroyable: {boolean(var, destroyable)}, "
        f"is_transformable: {boolean(var, transformable)}, is_flammable: {boolean(var, flammable)}, "
        f"is_crushable: {boolean(var, crushable)}, is_selectable: {boolean(var, selectable)}, "
        f"is_legal_target: {boolean(var, legal_target)}, "
        f"is_insignificant: {boolean(var, insignificant)}, is_immune: {boolean(var, immune)}, "
        f"strength: {int(value)}, armor: ArmorType::{ARMOR[armor]}, "
        f"occupy: &{occ}, overlap: &{ovl} }}, // {enum_name} ({occ_name}, {ovl_name})"
    )

print(f"""// @generated by tools/gen_terrains.py from EA's TDATA.CPP and DEFINES.H. Do not edit.
//
// port: TDATA.CPP TerrainTypeClass objects, _List* arrays and TerrainTypeClass::Pointers[]

use crate::{{ArmorType, TerrainType, Theaters}};

/// Every terrain object type (trees, rocks), indexed by its number (the TerrainType enum).
pub static TERRAINS: [TerrainType; {len(rows)}] = [
{chr(10).join(rows)}
];""")
