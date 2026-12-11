#!/usr/bin/env python3
"""Generates crates/td-data/src/aircraft.rs from EA's C++ (AADATA.CPP, DEFINES.H, TYPE.H, TECHNO.CPP).

Aircraft are the AircraftTypeClass objects: the transport and attack helicopters, the Orca,
the A-10 and the cargo plane. The script cross-checks the AircraftType enum order in
DEFINES.H, the AircraftTypeClass::Pointers[] order in AADATA.CPP (which As_Reference
indexes), and each object's own AIRCRAFT_* argument.

Usage: gen_aircraft.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/aircraft.rs
"""
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # no tools/__pycache__ from importing cpp_source
from cpp_source import (armor, boolean, call_args, check_macros, constructor_params,
                        enum_values, fail, weapon, ini_name, integer, objects, ownable, pointers,
                        prerequisites, read_source, strip_comments, techno_sets, text_id)

src = Path(sys.argv[1])
check_macros(src)
defines = strip_comments((src / "DEFINES.H").read_text(encoding="latin-1"))
code = read_source(src, "AADATA.CPP")
techno = strip_comments((src / "TECHNO.CPP").read_text(encoding="latin-1"))

enum, none = enum_values(defines, "AircraftType", "AIRCRAFT", "char")
if none != -1:
    fail(f"AIRCRAFT_NONE is {none}; lib.rs says -1")
pointer_vars = pointers(code, "AircraftTypeClass", "AIRCRAFT_COUNT")
type_h = strip_comments((src / "TYPE.H").read_text(encoding="latin-1"))
if not re.search(r"static AircraftTypeClass const &\s*As_Reference\(AircraftType a\)\s*"
                 r"\{\s*return\s*\*Pointers\[a\]\s*;\s*\}", type_h):
    fail("AircraftTypeClass::As_Reference (TYPE.H) isn't *Pointers[a]")

PARAMS = ["AircraftType airtype", "int name", "char const *ininame", "unsigned char level", "long pre",
          "bool is_leader", "bool is_twoshooter", "bool is_transporter", "bool is_fixedwing",
          "bool is_rotorequipped", "bool is_rotorcustom", "bool is_landable", "bool is_crushable",
          "bool is_stealthy", "bool is_selectable", "bool is_legal_target", "bool is_insignificant",
          "bool is_immune", "bool is_theater", "bool is_repairable", "bool is_buildable", "bool is_crew",
          "int ammo", "unsigned short strength", "int sightrange", "int cost", "int scenario", "int risk",
          "int reward", "int ownable", "WeaponType primary", "WeaponType secondary", "ArmorType armor",
          "MPHType maxspeed", "int rot", "MissionType deforder"]
if constructor_params(code, "AircraftTypeClass") != PARAMS:
    fail("AircraftTypeClass constructor signature changed")

ctor = re.search(r"\bAircraftTypeClass::AircraftTypeClass\s*\(", code)
after = code[ctor.end() - 1:]
base = re.search(r"\)\s*:\s*TechnoTypeClass\s*\(", after)
passed = dict(zip(constructor_params(techno, "TechnoTypeClass"), call_args(after, base.end() - 1)))
for param, arg in [("int risk", "risk"), ("int reward", "reward"), ("bool is_legal_target", "is_legal_target"),
                   ("bool is_twoshooter", "is_twoshooter"), ("bool is_transporter", "is_transporter"), ("int ammo", "ammo"),
                   ("unsigned short strength", "strength"), ("int sightrange", "sightrange"),
                   ("ArmorType armor", "armor"), ("bool is_buildable", "is_buildable"), ("int cost", "cost"),
                   ("int scenario", "scenario"), ("int ownable", "ownable"), ("long pre", "pre")]:
    if passed.get(param) != arg:
        fail(f"AircraftTypeClass passes {passed.get(param)} as TechnoTypeClass's {param}, expected {arg}")
techno_sets(techno, "Pre", "pre")
body = after[base.end():]
for member, arg in [("IsRotorEquipped", "is_rotorequipped"), ("IsLandable", "is_landable"),
                    ("IsFixedWing", "is_fixedwing")]:
    if not re.search(rf"\b{member}\s*=\s*{arg}\s*;", body):
        fail(f"the constructor no longer sets {member} = {arg}")

objs = objects(code, "AircraftTypeClass")
if set(objs) != set(pointer_vars):
    fail(f"objects and Pointers[] differ: {sorted(set(objs) ^ set(pointer_vars))}")
if len(pointer_vars) != len(enum):
    fail(f"Pointers[] has {len(pointer_vars)} entries for {len(enum)} AircraftType values")

mph_enum = re.search(r"typedef enum MPHType\s*:\s*unsigned char\s*\{(.*?)\}\s*MPHType;", defines, re.S)
if not mph_enum:
    fail("no MPHType enum in DEFINES.H")
MPH = {name: int(value) for name, value in re.findall(r"(MPH_\w+)\s*=\s*(\d+)", mph_enum.group(1))}
if len(MPH) != len(re.findall(r"MPH_\w+", mph_enum.group(1))):
    fail("an MPHType value has no explicit number")


def mph(var, v):
    if v not in MPH:
        fail(f"{var}: unknown speed {v}")
    return MPH[v]


rows = []
for index, (var, enum_name) in enumerate(zip(pointer_vars, enum)):
    args = objs[var]
    if len(args) != len(PARAMS):
        fail(f"{var} has {len(args)} arguments, expected {len(PARAMS)}")
    a = dict(zip([p.split()[-1].lstrip("*") for p in PARAMS], args))
    if a["airtype"] != enum_name:
        fail(f"{var} says {a['airtype']} but sits at {enum_name}")
    rows.append(
        f"    AircraftType {{ id: {index}, name: {ini_name(var, a['ininame'])}, "
        f"full_name: {text_id(var, a['name'])}, strength: {integer(var, a['strength'], 0, 0xFFFF)}, "
        f"armor: {armor(var, a['armor'])}, ammo: {integer(var, a['ammo'], -1, 0x7FFF)}, "
        f"sight_range: {integer(var, a['sightrange'], 0, 255)}, "
        f"is_selectable: {boolean(var, a['is_selectable'])}, "
        f"is_legal_target: {boolean(var, a['is_legal_target'])}, "
        f"is_two_shooter: {boolean(var, a['is_twoshooter'])}, "
        f"risk: {integer(var, a['risk'], 0, 0x7FFF)}, reward: {integer(var, a['reward'], 0, 0x7FFF)}, "
        f"primary: {weapon(var, a['primary'], defines)}, secondary: {weapon(var, a['secondary'], defines)}, "
        f"is_transporter: {boolean(var, a['is_transporter'])}, "
        f"is_fixed_wing: {boolean(var, a['is_fixedwing'])}, "
        f"is_rotor_equipped: {boolean(var, a['is_rotorequipped'])}, "
        f"is_landable: {boolean(var, a['is_landable'])}, "
        f"max_speed: {mph(var, a['maxspeed'])}, rot: {integer(var, a['rot'], 0, 255)}, "
        f"is_buildable: {boolean(var, a['is_buildable'])}, cost: {integer(var, a['cost'], 0, 0x7FFF)}, "
        f"scenario: {integer(var, a['scenario'], 0, 255)}, ownable: {ownable(var, a['ownable'], defines)}, "
        f"pre: {prerequisites(var, a['pre'], defines)} }}, // {enum_name} ({var})"
    )

print(f"""// @generated by tools/gen_aircraft.py from EA's AADATA.CPP, DEFINES.H and TYPE.H. Do not edit.
//
// port: AADATA.CPP AircraftTypeClass objects and AircraftTypeClass::Pointers[]

use crate::{{AircraftType, ArmorType}};

/// Every aircraft type, indexed by its number (the AircraftType enum).
pub static AIRCRAFT: [AircraftType; {len(rows)}] = [
{chr(10).join(rows)}
];""")
