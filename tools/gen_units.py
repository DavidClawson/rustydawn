#!/usr/bin/env python3
"""Generates crates/td-data/src/units.rs from EA's C++ (UDATA.CPP, DEFINES.H, TECHNO.CPP).

Units are the UnitTypeClass objects: ground vehicles, the gunboat, the hovercraft and the
dinosaurs. The C++ is preprocessed first (see cpp_source.MACROS: ADVANCED is undefined, so
e.g. the mammoth tank keeps its non-ADVANCED strength; PETROGLYPH_EXAMPLE_MOD is undefined,
so the example nuke tank and UNIT_NUKE_TANK don't exist). The script cross-checks three
things: the UnitType enum order in DEFINES.H, the UnitTypeClass::Pointers[] order in
UDATA.CPP (which As_Reference indexes) and its comments, and each object's own UNIT_*
argument. Every object must appear in Pointers[] exactly once.

Usage: gen_units.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/units.rs
"""
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # no tools/__pycache__ from importing cpp_source
from cpp_source import (armor, boolean, call_args, check_macros, constructor_params,
                        enum_values, fail, weapon, ini_name, integer, objects, ownable, pointers,
                        preprocess, prerequisites, techno_sets,
                        read_source,
                        strip_comments, text_id)

src = Path(sys.argv[1])
check_macros(src)
defines = strip_comments((src / "DEFINES.H").read_text(encoding="latin-1"))
code = read_source(src, "UDATA.CPP")
techno = strip_comments((src / "TECHNO.CPP").read_text(encoding="latin-1"))

# UnitType enum order: the numbers UnitTypeClass::Pointers[] is indexed by.
enum, none = enum_values(defines, "UnitType", "UNIT", "char")
if none != -1:
    fail(f"UNIT_NONE is {none}; lib.rs says -1")

pointer_vars = pointers(code, "UnitTypeClass", "UNIT_COUNT")
# The comments were stripped from `code`; read them from preprocessed but uncommented text.
raw = preprocess((src / "UDATA.CPP").read_text(encoding="latin-1"), "UDATA.CPP (with comments)")
m = re.search(r"UnitTypeClass::Pointers\[UNIT_COUNT\]\s*=\s*\{(.*?)\};", raw, re.S)
comments = re.findall(r"&(\w+)\s*,?\s*//\s*(UNIT_\w+)", m.group(1))
if comments != list(zip(pointer_vars, enum)):
    fail("Pointers[] comments don't match the UnitType enum order")
if not re.search(r"UnitTypeClass const &\s*UnitTypeClass::As_Reference\(UnitType type\)\s*"
                 r"\{\s*return\s*\(\s*\*Pointers\[type\]\s*\)\s*;\s*\}", code):
    fail("UnitTypeClass::As_Reference isn't *Pointers[type]")

# The constructor's parameters, so a reordered signature can't slip through.
PARAMS = ["UnitType type", "int name", "char const *ininame", "AnimType exp", "unsigned char level",
          "long pre", "bool is_goodie", "bool is_leader", "bool is_eight", "bool is_nominal",
          "bool is_transporter", "bool is_crushable", "bool is_crusher", "bool is_harvest",
          "bool is_stealthy", "bool is_selectable", "bool is_legal_target", "bool is_insignificant",
          "bool is_immune", "bool is_turret_equipped", "bool is_twoshooter", "bool is_repairable",
          "bool is_buildable", "bool is_crew", "bool is_radar_equipped", "bool is_fire_anim",
          "bool is_lock_turret", "bool is_tracked", "bool is_gigundo", "bool is_chunky",
          "bool is_cloakable", "bool is_animating", "int ammo", "unsigned short strength",
          "int sightrange", "int cost", "int scenario", "int risk", "int reward", "int ownable",
          "WeaponType primary", "WeaponType secondary", "ArmorType armor", "SpeedType speed",
          "MPHType maxSpeed", "unsigned rot", "int toffset", "MissionType order"]
ANIMS, anim_none = enum_values(defines, "AnimType", "ANIM", "char")
if anim_none != -1:
    fail(f"ANIM_NONE is {anim_none}, expected -1")


def anim(var, v):
    if v == "ANIM_NONE":
        return -1
    if v not in ANIMS:
        fail(f"{var}: unknown animation {v}")
    return ANIMS.index(v)


if constructor_params(code, "UnitTypeClass") != PARAMS:
    fail("UnitTypeClass constructor signature changed")

# What the constructor hands TechnoTypeClass (TECHNO.CPP) for the fields in the table.
ctor = re.search(r"\bUnitTypeClass::UnitTypeClass\s*\(", code)
after = code[ctor.end() - 1:]
base = re.search(r"\)\s*:\s*TechnoTypeClass\s*\(", after)
passed = dict(zip(constructor_params(techno, "TechnoTypeClass"), call_args(after, base.end() - 1)))
for param, arg in [("int risk", "risk"), ("int reward", "reward"), ("bool is_legal_target", "is_legal_target"),
                   ("bool is_twoshooter", "is_twoshooter"), ("bool is_turret_equipped", "is_turret_equipped"), ("int ammo", "ammo"),
                   ("unsigned short strength", "strength"), ("ArmorType armor", "armor"),
                   ("int sightrange", "sightrange"), ("MPHType maxspeed", "maxSpeed"),
                   ("bool is_crushable", "is_crushable"), ("bool is_crew", "is_crew"),
                   ("bool is_transporter", "is_transporter"), ("bool is_immune", "is_immune"),
                   ("bool is_buildable", "is_buildable"), ("int cost", "cost"),
                   ("int scenario", "scenario"), ("int ownable", "ownable"), ("long pre", "pre")]:
    if passed.get(param) != arg:
        fail(f"UnitTypeClass passes {passed.get(param)} as TechnoTypeClass's {param}, expected {arg}")
techno_sets(techno, "Pre", "pre")
body = after[base.end():]
for member, arg in [("IsPieceOfEight", "is_eight"), ("IsCloakable", "is_cloakable"),
                    ("IsChunkyShape", "is_chunky"), ("IsCrusher", "is_crusher"),
                    ("IsRadarEquipped", "is_radar_equipped"), ("IsToHarvest", "is_harvest"),
                    ("IsTracked", "is_tracked"), ("IsAnimating", "is_animating"),
                    ("TurretOffset", "toffset"), ("IsLockTurret", "is_lock_turret"),
                    ("ROT", "rot"), ("Speed", "speed"), ("Explosion", "exp"),
                    ("IsFireAnim", "is_fire_anim"), ("IsGigundo", "is_gigundo")]:
    if not re.search(rf"\b{member}\s*=\s*{arg}\s*;", body):
        fail(f"the constructor no longer sets {member} = {arg}")

# Speed types (SpeedType) and speeds (MPHType).
speed_enum = re.search(r"typedef enum SpeedType\s*:\s*char\s*\{(.*?)\}\s*SpeedType;", defines, re.S)
if not speed_enum:
    fail("no SpeedType enum in DEFINES.H")
SPEEDS = re.findall(r"SPEED_(\w+)", speed_enum.group(1))
if SPEEDS != ["NONE", "FOOT", "TRACK", "HARVESTER", "WHEEL", "WINGED", "HOVER", "FLOAT", "COUNT", "FIRST", "FOOT"] \
        or not re.search(r"SPEED_NONE\s*=\s*-1\s*,\s*SPEED_FOOT\s*=\s*0\s*,\s*SPEED_TRACK\s*,", speed_enum.group(1)):
    fail("SpeedType changed; update SpeedType in td-data's lib.rs")
mph_enum = re.search(r"typedef enum MPHType\s*:\s*unsigned char\s*\{(.*?)\}\s*MPHType;", defines, re.S)
if not mph_enum:
    fail("no MPHType enum in DEFINES.H")
MPH = {name: int(value) for name, value in re.findall(r"(MPH_\w+)\s*=\s*(\d+)", mph_enum.group(1))}
if len(MPH) != len(re.findall(r"MPH_\w+", mph_enum.group(1))):
    fail("an MPHType value has no explicit number")


def speed_type(var, v):
    name = v.removeprefix("SPEED_")
    if not v.startswith("SPEED_") or name not in SPEEDS[1:8]:
        fail(f"{var}: unknown speed type {v}")
    return "SpeedType::" + name.capitalize()


def mph(var, v):
    if v not in MPH:
        fail(f"{var}: unknown speed {v}")
    return MPH[v]


objs = objects(code, "UnitTypeClass")
if set(objs) != set(pointer_vars):
    fail(f"objects and Pointers[] differ: {sorted(set(objs) ^ set(pointer_vars))}")
if len(pointer_vars) != len(enum):
    fail(f"Pointers[] has {len(pointer_vars)} entries for {len(enum)} UnitType values")

rows = []
for index, (var, enum_name) in enumerate(zip(pointer_vars, enum)):
    args = objs[var]
    if len(args) != len(PARAMS):
        fail(f"{var} has {len(args)} arguments, expected {len(PARAMS)}")
    a = dict(zip([p.split()[-1].lstrip("*") for p in PARAMS], args))
    if a["type"] != enum_name:
        fail(f"{var} says {a['type']} but sits at {enum_name}")
    rows.append(
        f"    UnitType {{ id: {index}, name: {ini_name(var, a['ininame'])}, "
        f"full_name: {text_id(var, a['name'])}, strength: {integer(var, a['strength'], 0, 0xFFFF)}, "
        f"armor: {armor(var, a['armor'])}, ammo: {integer(var, a['ammo'], -1, 0x7FFF)}, "
        f"sight_range: {integer(var, a['sightrange'], 0, 255)}, "
        f"is_selectable: {boolean(var, a['is_selectable'])}, "
        f"is_legal_target: {boolean(var, a['is_legal_target'])}, "
        f"is_two_shooter: {boolean(var, a['is_twoshooter'])}, "
        f"risk: {integer(var, a['risk'], 0, 0x7FFF)}, reward: {integer(var, a['reward'], 0, 0x7FFF)}, "
        f"primary: {weapon(var, a['primary'], defines)}, secondary: {weapon(var, a['secondary'], defines)}, "
        f"is_piece_of_eight: {boolean(var, a['is_eight'])}, "
        f"is_turret_equipped: {boolean(var, a['is_turret_equipped'])}, "
        f"is_radar_equipped: {boolean(var, a['is_radar_equipped'])}, "
        f"is_chunky: {boolean(var, a['is_chunky'])}, is_gigundo: {boolean(var, a['is_gigundo'])}, is_cloakable: {boolean(var, a['is_cloakable'])}, "
        f"is_animating: {boolean(var, a['is_animating'])}, is_harvester: {boolean(var, a['is_harvest'])}, "
        f"is_crusher: {boolean(var, a['is_crusher'])}, is_tracked: {boolean(var, a['is_tracked'])}, "
        f"turret_offset: {integer(var, a['toffset'], -0x8000, 0x7FFF)}, "
        f"is_lock_turret: {boolean(var, a['is_lock_turret'])}, speed: {speed_type(var, a['speed'])}, "
        f"max_speed: {mph(var, a['maxSpeed'])}, rot: {integer(var, a['rot'], 0, 255)}, "
        f"is_crushable: {boolean(var, a['is_crushable'])}, explosion: {anim(var, a['exp'])}, "
        f"is_crew: {boolean(var, a['is_crew'])}, is_transporter: {boolean(var, a['is_transporter'])}, "
        f"is_fire_anim: {boolean(var, a['is_fire_anim'])}, is_immune: {boolean(var, a['is_immune'])}, "
        f"is_buildable: {boolean(var, a['is_buildable'])}, cost: {integer(var, a['cost'], 0, 0x7FFF)}, "
        f"scenario: {integer(var, a['scenario'], 0, 255)}, ownable: {ownable(var, a['ownable'], defines)}, "
        f"pre: {prerequisites(var, a['pre'], defines)} }}, "
        f"// {enum_name} ({var})"
    )

print(f"""// @generated by tools/gen_units.py from EA's UDATA.CPP and DEFINES.H. Do not edit.
//
// port: UDATA.CPP UnitTypeClass objects and UnitTypeClass::Pointers[]

use crate::{{ArmorType, SpeedType, UnitType}};

/// Every vehicle type, indexed by its number (the UnitType enum).
pub static UNITS: [UnitType; {len(rows)}] = [
{chr(10).join(rows)}
];""")
