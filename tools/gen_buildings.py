#!/usr/bin/env python3
"""Generates crates/td-data/src/buildings.rs from EA's C++ (BDATA.CPP, DEFINES.H, TYPE.H).

Buildings are the BuildingTypeClass objects: bases, defenses, civilian structures and walls.
The C++ is preprocessed first (see cpp_source.MACROS: ADVANCED is undefined, so e.g. the
weapons factory keeps 200 strength; PATCH is defined, which here only touches costs). The
script cross-checks the StructType enum order in DEFINES.H against the order of
BuildingTypeClass::Pointers[] in BDATA.CPP (which As_Reference indexes) through each
object's own STRUCT_* argument; the Pointers[] comments are ignored because several are
wrong (STRUCT_OBLISK, STRUCT_POWER twice, STRUCT_V1...). Every object must appear in
Pointers[] exactly once. It also evaluates the occupy/overlap lists (cell offsets written
with MCW = MAP_CELL_W, ending in REFRESH_EOL), reads the width/height tables of
BuildingTypeClass::Width()/Height(), and applies the animation defaults the constructor sets
plus the _anims[] table of BuildingTypeClass::One_Time.

Usage: gen_buildings.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/buildings.rs
"""
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # no tools/__pycache__ from importing cpp_source
from cpp_source import (armor, boolean, call_args, check_macros, constructor_params, define,
                        enum_values, evaluate, fail, weapon, ini_name, integer, lib_consts, objects,
                        ownable, pointers, prerequisites, read_source, strip_comments, techno_sets, text_id)

src = Path(sys.argv[1])
check_macros(src)
defines = strip_comments((src / "DEFINES.H").read_text(encoding="latin-1"))
code = read_source(src, "BDATA.CPP")
typeh = strip_comments((src / "TYPE.H").read_text(encoding="latin-1"))
techno = strip_comments((src / "TECHNO.CPP").read_text(encoding="latin-1"))

# StructType enum order: the numbers BuildingTypeClass::Pointers[] is indexed by.
enum, none = enum_values(defines, "StructType", "STRUCT", "char")
if none != -1:
    fail(f"STRUCT_NONE is {none}; lib.rs says -1")
sizes, _ = enum_values(defines, "BSizeType", "BSIZE", "char")
states, _ = enum_values(defines, "BStateType", "BSTATE", "char")
lib_states = lib_consts("BSTATE")
if lib_states != [(s, i) for i, s in enumerate(states)] + [("BSTATE_COUNT", len(states))]:
    fail(f"lib.rs BSTATE_* consts {lib_states} don't match the BStateType enum {states}")

pointer_vars = pointers(code, "BuildingTypeClass", "STRUCT_COUNT")
if not re.search(r"BuildingTypeClass const &\s*BuildingTypeClass::As_Reference\(StructType type\)\s*"
                 r"\{\s*return\s*\(\s*\* Pointers\[type\]\s*\)\s*;\s*\}", code):
    fail("BuildingTypeClass::As_Reference isn't *Pointers[type]")

# The constructor's parameters, so a reordered signature can't slip through.
PARAMS = ["StructType type", "int name", "char const *ininame", "COORDINATE exitpoint",
          "unsigned char level", "long pre", "bool is_scanner", "bool is_regulated", "bool is_bibbed",
          "bool is_nominal", "bool is_wall", "bool is_factory", "bool is_captureable",
          "bool is_flammable", "bool is_simpledamage", "bool is_stealthy", "bool is_selectable",
          "bool is_legal_target", "bool is_insignificant", "bool is_immune", "bool is_theater",
          "bool is_turret_equipped", "bool is_twoshooter", "bool is_repairable", "bool is_buildable",
          "bool is_crew", "bool is_sturdy", "RTTIType tobuild", "DirType sframe",
          "unsigned short strength", "int sightrange", "int cost", "int scenario", "int risk",
          "int reward", "int ownable", "WeaponType primary", "WeaponType secondary",
          "ArmorType armor", "unsigned long canenter", "unsigned capacity", "int power", "int drain",
          "BSizeType size", "short const *exitlist", "short const *sizelist",
          "short const *overlap", "bool is_unsellable"]
if constructor_params(code, "BuildingTypeClass") != PARAMS:
    fail("BuildingTypeClass constructor signature changed")
if not re.search(r"\bbool\s+is_unsellable\s*=\s*false\s*\)\s*;", typeh):
    fail("TYPE.H no longer defaults is_unsellable to false")

# The constructor hands TechnoTypeClass (TECHNO.CPP) these values: check the ones the table
# uses, including that MaxStrength is twice the STRNTH argument.
ctor = re.search(r"\bBuildingTypeClass::BuildingTypeClass\s*\(", code)
after = code[ctor.end() - 1:]
base = re.search(r"\)\s*:\s*TechnoTypeClass\s*\(", after)
base_args = call_args(after, base.end() - 1)
techno_params = constructor_params(techno, "TechnoTypeClass")
passed = dict(zip(techno_params, base_args))
for param, arg in [("int risk", "risk"), ("int reward", "reward"), ("bool is_legal_target", "is_legal_target"),
                   ("bool is_twoshooter", "is_twoshooter"), ("bool is_theater", "is_theater"), ("bool is_turret_equipped", "is_turret_equipped"),
                   ("bool is_buildable", "is_buildable"), ("unsigned short strength", "strength*2"),
                   ("int sightrange", "sightrange"),
                   ("ArmorType armor", "armor"), ("bool is_crew", "is_crew"),
                   ("bool is_repairable", "is_repairable"), ("bool is_immune", "is_immune"),
                   ("int cost", "cost"), ("int scenario", "scenario"), ("int ownable", "ownable"),
                   ("long pre", "pre")]:
    if passed.get(param) != arg:
        fail(f"BuildingTypeClass passes {passed.get(param)} as TechnoTypeClass's {param}, expected {arg}")
techno_sets(techno, "Pre", "pre")

# The constructor body's Anims[] defaults. Anims[] of a static object starts zeroed, so any
# state the constructor doesn't set (BSTATE_FULL) stays {0, 0, 0}.
body_start = after.index("{", base.end())
depth = 0
for i in range(body_start, len(after)):
    depth += {"{": 1, "}": -1}.get(after[i], 0)
    if depth == 0:
        body = after[body_start:i]
        break
anims_default = {s: [0, 0, 0] for s in states}
for state, field, value in re.findall(r"Anims\[(BSTATE_\w+)\]\.(Start|Count|Rate)\s*=\s*(-?\d+)\s*;", body):
    anims_default[state][["Start", "Count", "Rate"].index(field)] = int(value)
for member, arg in [("Power", "power"), ("Drain", "drain"), ("Capacity", "capacity")]:
    if not re.search(rf"\b{member}\s*=\s*{arg}\s*;", body):
        fail(f"the constructor no longer sets {member} = {arg}")
if body.count("Anims[") != 15:
    fail("the constructor's Anims[] defaults changed shape")

# BuildingTypeClass::One_Time's _anims[] table, applied in order through Init_Anim after
# the construction animation is set from <INI>MAKE.SHP.
m = re.search(r"\}\s*_anims\[\]\s*=\s*\{(.*?)\};", code, re.S)
if not m:
    fail("no _anims[] in BuildingTypeClass::One_Time")
special = {}
entries = re.findall(r"\{([^{}]*)\}", m.group(1))
if re.sub(r"\{[^{}]*\}|[\s,]", "", m.group(1)):
    fail("_anims[] has entries that didn't parse")
for entry in entries:
    cls, stage, start, length, rate = [a.strip() for a in entry.split(",")]
    if cls not in enum or stage not in states:
        fail(f"_anims[] entry {entry} names an unknown building or state")
    if stage == "BSTATE_CONSTRUCTION":
        fail("_anims[] sets a construction animation")
    values = []
    for v in (start, length, rate):
        if not re.fullmatch(r"\d+", v):
            v = define(defines, v, "DEFINES.H")
        values.append(integer(entry, v, 0, 32767))
    if (cls, stage) in special:
        fail(f"_anims[] sets {cls} {stage} twice")
    special[(cls, stage)] = values

# Width()/Height() tables and the _dimensions[] table of Dimensions(), indexed by BSizeType.
def size_table(func):
    m = re.search(rf"int BuildingTypeClass::{func}\(void\) const\s*\{{\s*static int \w+\[BSIZE_COUNT\]\s*=\s*"
                  rf"\{{([^}}]*)\}};\s*return\(\w+\[Size\]\);", code)
    if not m:
        fail(f"BuildingTypeClass::{func}() changed shape")
    values = [int(v) for v in m.group(1).replace(",", " ").split()]
    if len(values) != len(sizes):
        fail(f"{func}() has {len(values)} entries for {len(sizes)} sizes")
    return values


widths, heights = size_table("Width"), size_table("Height")
dims = re.search(r"_dimensions\[BSIZE_COUNT\]\s*=\s*\{(.*?)\};", code, re.S)
if not dims or re.findall(r"\{(\d+),(\d+)\}", dims.group(1).replace(" ", "")) != \
        [(str(w), str(h)) for w, h in zip(widths, heights)]:
    fail("Dimensions()'s _dimensions[] disagrees with Width()/Height()")
for name, w, h in zip(sizes, widths, heights):
    if not re.fullmatch(rf"BSIZE_{w}{h}", name):
        fail(f"{name} is {w}x{h}")

# The occupy/overlap lists: cell offsets from the building's upper-left cell, ending with
# REFRESH_EOL. The terminator is dropped; the slice length carries it.
if define(code, "MCW", "BDATA.CPP") != "MAP_CELL_W":
    fail("MCW isn't MAP_CELL_W")
x_bits = int(define(defines, "MAP_CELL_MAX_X_BITS", "DEFINES.H"))
if define(defines, "MAP_CELL_W", "DEFINES.H") != "(1<<MAP_CELL_MAX_X_BITS)":
    fail("MAP_CELL_W isn't (1<<MAP_CELL_MAX_X_BITS)")
MAP_CELL_W = 1 << x_bits
REFRESH_EOL = int(define(defines, "REFRESH_EOL", "DEFINES.H"))
arrays = dict(re.findall(r"static short const (\w+)\[\]\s*=\s*\{([^}]*)\};", code))

# The exit lists are written with BDATA.CPP's own XYCELL macro, expanded here as the
# preprocessor does: textually, with no parentheses round the arguments.
if define(code, r"XYCELL\(x,y\)", "BDATA.CPP") != "(y*MAP_CELL_W+x)":
    fail("BDATA.CPP's XYCELL changed")


def xycell(text):
    return re.sub(r"XYCELL\(\s*([^,()]+?)\s*,\s*([^,()]+?)\s*\)", r"(\2*MAP_CELL_W+\1)", text)


# Exit points are XYP_COORD(x,y) (FUNCTION.H): a pixel offset as a COORDINATE.
display = (src / "DISPLAY.H").read_text(encoding="latin-1")
ICON_LEPTON_W = int(define(display, "ICON_LEPTON_W", "DISPLAY.H"))
ICON_LEPTON_H = int(define(display, "ICON_LEPTON_H", "DISPLAY.H"))
if define(display, "CELL_PIXEL_W", "DISPLAY.H") != "ICON_PIXEL_W" or \
        define(display, "CELL_PIXEL_H", "DISPLAY.H") != "ICON_PIXEL_H":
    fail("CELL_PIXEL_W/H aren't ICON_PIXEL_W/H")
CELL_PIXEL_W = int(define(display, "ICON_PIXEL_W", "DISPLAY.H"))
CELL_PIXEL_H = int(define(display, "ICON_PIXEL_H", "DISPLAY.H"))
function_h = (src / "FUNCTION.H").read_text(encoding="latin-1")
if define(function_h, r"XYP_COORD\(x,y\)", "FUNCTION.H") != (
        "(unsigned long)(((x)*ICON_LEPTON_W)/CELL_PIXEL_W + ((((y)*ICON_LEPTON_H)/CELL_PIXEL_H)<<16))"):
    fail("XYP_COORD's definition changed")
PIXELS = {"CELL_PIXEL_W": CELL_PIXEL_W, "CELL_PIXEL_H": CELL_PIXEL_H}


def exit_point(var, arg):
    m = re.fullmatch(r"XYP_COORD\((.*)\)", arg)
    if not m:
        fail(f"{var}: exit point {arg} isn't XYP_COORD(x,y)")
    x, y = (evaluate(v, PIXELS) for v in call_args("(" + m.group(1) + ")", 0))
    if x < 0 or y < 0:
        fail(f"{var}: negative exit point {arg}")
    return (x * ICON_LEPTON_W) // CELL_PIXEL_W + (((y * ICON_LEPTON_H) // CELL_PIXEL_H) << 16)


TO_BUILD = {"RTTI_NONE": "None", "RTTI_BUILDINGTYPE": "Some(BuildKind::Building)",
            "RTTI_UNITTYPE": "Some(BuildKind::Unit)", "RTTI_INFANTRYTYPE": "Some(BuildKind::Infantry)",
            "RTTI_AIRCRAFTTYPE": "Some(BuildKind::Aircraft)"}


def to_build(var, arg):
    if arg not in TO_BUILD:
        fail(f"{var}: unknown tobuild {arg}")
    return TO_BUILD[arg]


def start_face(var, arg):
    """DIR_N, or a cast number: the facing once built."""
    if arg == "DIR_N":
        return 0
    m = re.fullmatch(r"\(DirType\)\s*(\d+)", arg)
    if not m or not 0 <= int(m.group(1)) <= 255:
        fail(f"{var}: unknown sframe {arg}")
    return int(m.group(1))


def offsets(var, arg):
    """A list argument: NULL (Occupy_List/Overlap_List then return just REFRESH_EOL) or an array."""
    if arg in ("NULL", "(short const *)NULL"):
        return [], "NULL"
    m = re.fullmatch(r"(?:\(short const \*\)\s*)?(\w+)", arg)
    if not m or m.group(1) not in arrays:
        fail(f"{var}: unknown list {arg}")
    items = [v.strip() for v in xycell(arrays[m.group(1)]).split(",")]
    if items[-1] != "REFRESH_EOL" or "REFRESH_EOL" in items[:-1]:
        fail(f"{m.group(1)} isn't terminated by a single trailing REFRESH_EOL")
    values = [evaluate(v, {"MCW": MAP_CELL_W, "MAP_CELL_W": MAP_CELL_W}) for v in items[:-1]]
    if any(abs(v) >= REFRESH_EOL for v in values):
        fail(f"{m.group(1)} has an element that reaches REFRESH_EOL")
    return values, m.group(1)


objs = objects(code, "BuildingTypeClass")
if set(objs) != set(pointer_vars):
    fail(f"objects and Pointers[] differ: {sorted(set(objs) ^ set(pointer_vars))}")
if len(pointer_vars) != len(enum):
    fail(f"Pointers[] has {len(pointer_vars)} entries for {len(enum)} StructType values")


def rs_anim(v):
    return f"anim({v[0]}, {v[1]}, {v[2]})"


rows = []
for index, (var, enum_name) in enumerate(zip(pointer_vars, enum)):
    args = objs[var]
    if len(args) == len(PARAMS) - 1:
        args = args + ["false"]  # is_unsellable's default
    if len(args) != len(PARAMS):
        fail(f"{var} has {len(args)} arguments, expected {len(PARAMS)}")
    a = dict(zip([p.split()[-1].lstrip("*") for p in PARAMS], args))
    if a["type"] != enum_name:
        fail(f"{var} says {a['type']} but sits at {enum_name}")
    if a["size"] not in sizes:
        fail(f"{var}: unknown size {a['size']}")
    size = sizes.index(a["size"])
    w, h = widths[size], heights[size]
    strength = integer(var, a["strength"], 0, 0xFFFF // 2)
    occ, occ_name = offsets(var, a["sizelist"])
    ovl, ovl_name = offsets(var, a["overlap"])
    exits, _ = offsets(var, a["exitlist"])
    anims = []
    for state in states:
        anims.append(rs_anim(special.get((enum_name, state), anims_default[state])))
    rows.append(
        f"    BuildingType {{ id: {index}, name: {ini_name(var, a['ininame'])}, "
        f"full_name: {text_id(var, a['name'])}, size: {size}, width: {w}, height: {h}, "
        f"is_bibbed: {boolean(var, a['is_bibbed'])}, is_wall: {boolean(var, a['is_wall'])}, "
        f"is_simple_damage: {boolean(var, a['is_simpledamage'])}, "
        f"is_theater: {boolean(var, a['is_theater'])}, "
        f"is_turret_equipped: {boolean(var, a['is_turret_equipped'])}, "
        f"is_scanner: {boolean(var, a['is_scanner'])}, "
        f"is_regulated: {boolean(var, a['is_regulated'])}, is_factory: {boolean(var, a['is_factory'])}, "
        f"is_captureable: {boolean(var, a['is_captureable'])}, "
        f"is_buildable: {boolean(var, a['is_buildable'])}, "
        f"strength: {strength}, max_strength: {strength * 2}, armor: {armor(var, a['armor'])}, "
        f"sight_range: {integer(var, a['sightrange'], 0, 255)}, "
        f"is_selectable: {boolean(var, a['is_selectable'])}, "
        f"is_legal_target: {boolean(var, a['is_legal_target'])}, "
        f"is_two_shooter: {boolean(var, a['is_twoshooter'])}, "
        f"risk: {integer(var, a['risk'], 0, 0x7FFF)}, reward: {integer(var, a['reward'], 0, 0x7FFF)}, "
        f"primary: {weapon(var, a['primary'], defines)}, secondary: {weapon(var, a['secondary'], defines)}, "
        f"power: {integer(var, a['power'], 0, 0x7FFF)}, drain: {integer(var, a['drain'], 0, 0x7FFF)}, "
        f"capacity: {integer(var, a['capacity'], 0, 0x7FFF)}, "
        f"is_crew: {boolean(var, a['is_crew'])}, is_repairable: {boolean(var, a['is_repairable'])}, "
        f"is_immune: {boolean(var, a['is_immune'])}, "
        f"is_unsellable: {boolean(var, a['is_unsellable'])}, cost: {integer(var, a['cost'], 0, 0x7FFF)}, "
        f"scenario: {integer(var, a['scenario'], 0, 255)}, ownable: {ownable(var, a['ownable'], defines)}, "
        f"pre: {prerequisites(var, a['pre'], defines)}, to_build: {to_build(var, a['tobuild'])}, exit_point: {exit_point(var, a['exitpoint']):#010x}, "
        f"exit_list: &{exits}, start_face: {start_face(var, a['sframe'])}, "
        f"occupy: &{occ}, overlap: &{ovl}, anims: [{', '.join(anims)}] }}, "
        f"// {enum_name} ({var}: {a['size']}, {occ_name}, {ovl_name})"
    )
missing = {k for k in special if k[0] not in enum}
if missing:
    fail(f"_anims[] entries for unknown buildings: {missing}")

print(f"""// @generated by tools/gen_buildings.py from EA's BDATA.CPP and DEFINES.H. Do not edit.
//
// port: BDATA.CPP BuildingTypeClass objects, list arrays, BuildingTypeClass::Pointers[],
// Width()/Height() and the Anims[] set by the constructor and One_Time's _anims[]

use crate::{{ArmorType, BuildingAnim, BuildingType, BuildKind}};

const fn anim(start: i16, count: i16, rate: i16) -> BuildingAnim {{
    BuildingAnim {{ start, count, rate }}
}}

/// Every building type, indexed by its number (the StructType enum).
pub static BUILDINGS: [BuildingType; {len(rows)}] = [
{chr(10).join(rows)}
];""")
