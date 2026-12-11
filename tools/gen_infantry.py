#!/usr/bin/env python3
"""Generates crates/td-data/src/infantry.rs from EA's C++ (IDATA.CPP, DEFINES.H, TECHNO.CPP).

Infantry are the InfantryTypeClass objects: soldiers, civilians and special characters.
The C++ is preprocessed first (see cpp_source.MACROS). In particular the constructor's
per-sequence DoControls overrides (DO_STAND_READY from `dostandready` and so on) sit in
`#ifdef cuts`, which is never defined, so every DoControls entry comes from the object's
`*Dos[DO_COUNT][3]` table. The script cross-checks the InfantryType enum order in DEFINES.H
against InfantryTypeClass::Pointers[] in IDATA.CPP (which As_Reference indexes) through
each object's own INFANTRY_* argument (Pointers[] has no comments), and the rows of every
`*Dos` table against the DoType enum through their `// DO_*` comments. Every object must
appear in Pointers[] exactly once.

Usage: gen_infantry.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/infantry.rs
"""
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # no tools/__pycache__ from importing cpp_source
from cpp_source import (boolean, call_args, check_macros, constructor_params, enum_values, fail,
                        ini_name, integer, lib_consts, objects, ownable, pointers, preprocess,
                        prerequisites, read_source, strip_comments, techno_sets, text_id,
                        weapon)

src = Path(sys.argv[1])
check_macros(src)
defines = strip_comments((src / "DEFINES.H").read_text(encoding="latin-1"))
code = read_source(src, "IDATA.CPP")
raw = preprocess((src / "IDATA.CPP").read_text(encoding="latin-1"), "IDATA.CPP (with comments)")
typeh = strip_comments((src / "TYPE.H").read_text(encoding="latin-1"))
techno = strip_comments((src / "TECHNO.CPP").read_text(encoding="latin-1"))

# InfantryType enum order: the numbers InfantryTypeClass::Pointers[] is indexed by.
enum, none = enum_values(defines, "InfantryType", "INFANTRY", "char")
if none != -1:
    fail(f"INFANTRY_NONE is {none}; lib.rs says -1")
dos, nothing = enum_values(defines, "DoType", "DO", "char")
if nothing != -1:
    fail(f"DO_NOTHING is {nothing}")
lib_dos = lib_consts("DO")
if lib_dos != [(d, i) for i, d in enumerate(dos)] + [("DO_COUNT", len(dos))]:
    fail("lib.rs DO_* consts don't match the DoType enum")
if not re.search(r"typedef struct\s*\{\s*int\s+Frame;\s*unsigned char\s+Count;\s*unsigned char\s+Jump;\s*\}"
                 r"\s*DoInfoStruct;", defines):
    fail("DoInfoStruct changed")

pointer_vars = pointers(code, "InfantryTypeClass", "INFANTRY_COUNT")
if not re.search(r"static InfantryTypeClass const &\s*As_Reference\(InfantryType type\)\s*"
                 r"\{return \*Pointers\[type\];\};", typeh):
    fail("InfantryTypeClass::As_Reference isn't *Pointers[type]")

# The constructor's parameters, so a reordered signature can't slip through.
PARAMS = ["InfantryType type", "int name", "char const *ininame", "unsigned char level", "long pre",
          "bool is_female", "bool is_leader", "bool is_crawling", "bool is_civilian",
          "bool is_nominal", "bool is_fraidycat", "bool is_capture", "bool is_theater", "int ammo",
          "int *do_table", "int firelaunch", "int pronelaunch", "unsigned short strength",
          "int sightrange", "int cost", "int scenario", "int risk", "int reward", "int ownable",
          "WeaponType primary", "WeaponType secondary", "MPHType maxspeed"]
if constructor_params(code, "InfantryTypeClass") != PARAMS:
    fail("InfantryTypeClass constructor signature changed")

# What the constructor hands TechnoTypeClass (TECHNO.CPP), and what its body (after
# preprocessing) does with the rest.
ctor = re.search(r"\bInfantryTypeClass::InfantryTypeClass\s*\(", code)
after = code[ctor.end() - 1:]
base = re.search(r"\)\s*:\s*TechnoTypeClass\s*\(", after)
passed = dict(zip(constructor_params(techno, "TechnoTypeClass"), call_args(after, base.end() - 1)))
for param, arg in [("bool is_theater", "is_theater"), ("int ammo", "ammo"),
                   ("unsigned short strength", "strength"), ("int sightrange", "sightrange"),
                   ("WeaponType primary", "primary"), ("WeaponType secondary", "secondary"),
                   ("MPHType maxspeed", "maxspeed"), ("int risk", "risk"), ("int reward", "reward"),
                   ("bool is_legal_target", "true"), ("bool is_twoshooter", "false"),
                   ("bool is_buildable", "true"), ("int cost", "cost"), ("int scenario", "scenario"),
                   ("int ownable", "ownable"), ("long pre", "pre")]:
    if passed.get(param) != arg:
        fail(f"InfantryTypeClass passes {passed.get(param)} as TechnoTypeClass's {param}, expected {arg}")
techno_sets(techno, "Pre", "pre")
body_start = after.index("{", base.end())
depth = 0
for i in range(body_start, len(after)):
    depth += {"{": 1, "}": -1}.get(after[i], 0)
    if depth == 0:
        body = after[body_start:i]
        break
for member, arg in [("IsFemale", "is_female"), ("IsCrawling", "is_crawling"),
                    ("IsCivilian", "is_civilian"), ("IsFraidyCat", "is_fraidycat"),
                    ("IsCapture", "is_capture"), ("IsAvoidingTiberium", "false"),
                    ("FireLaunch", "firelaunch"), ("ProneLaunch", "pronelaunch")]:
    if not re.search(rf"\b{member}\s*=\s*{arg}\s*;", body):
        fail(f"the constructor no longer sets {member} = {arg}")
loop = re.compile(r"for\s*\(\s*int i\s*=\s*0\s*;\s*i\s*<\s*DO_COUNT\s*;\s*i\+\+\s*\)\s*\{\s*"
                  r"DoControls\[i\]\.Frame\s*=\s*\*do_table\+\+;\s*"
                  r"DoControls\[i\]\.Count\s*=\s*\*do_table\+\+;\s*"
                  r"DoControls\[i\]\.Jump\s*=\s*\*do_table\+\+;\s*\}")
if not loop.search(body) or body.count("DoControls") != 3:
    fail("the constructor no longer just copies DoControls from do_table")

# The *Dos[DO_COUNT][3] tables: one {frame, count, jump} row per DoType, in order.
tables = {}
for name, values in re.findall(r"^int\s+(\w+)\s*\[DO_COUNT\]\[3\]\s*=\s*\{([^}]*)\};", code, re.M):
    nums = [v.strip() for v in values.split(",")]
    if nums[-1] == "":
        nums.pop()  # a trailing comma (CivilianDos4)
    if len(nums) != 3 * len(dos):
        fail(f"{name} has {len(nums)} values, expected {3 * len(dos)}")
    rows = []
    for i in range(len(dos)):
        frame, count, jump = nums[3 * i:3 * i + 3]
        rows.append((integer(name, frame, -0x8000, 0x7FFF), integer(name, count, 0, 255),
                     integer(name, jump, 0, 255)))
    m = re.search(rf"^int\s+{name}\s*\[DO_COUNT\]\[3\]\s*=\s*\{{(.*?)\}};", raw, re.M | re.S)
    labels = re.findall(r"//\s*(DO_\w+)", m.group(1))
    if labels != dos:
        fail(f"{name}'s row comments don't match the DoType enum")
    tables[name] = rows
if len(tables) != len(re.findall(r"\[DO_COUNT\]\[3\]", code)):
    fail("some *Dos tables didn't parse")

objs = objects(code, "InfantryTypeClass")
if set(objs) != set(pointer_vars):
    fail(f"objects and Pointers[] differ: {sorted(set(objs) ^ set(pointer_vars))}")
if len(pointer_vars) != len(enum):
    fail(f"Pointers[] has {len(pointer_vars)} entries for {len(enum)} InfantryType values")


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


def rust_name(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).upper()


rows, used = [], []
for index, (var, enum_name) in enumerate(zip(pointer_vars, enum)):
    args = objs[var]
    if len(args) != len(PARAMS):
        fail(f"{var} has {len(args)} arguments, expected {len(PARAMS)}")
    a = dict(zip([p.split()[-1].lstrip("*") for p in PARAMS], args))
    if a["type"] != enum_name:
        fail(f"{var} says {a['type']} but sits at {enum_name}")
    m = re.fullmatch(r"&(\w+)\[0\]\[0\]", a["do_table"])
    if not m or m.group(1) not in tables:
        fail(f"{var}: unknown do_table {a['do_table']}")
    if m.group(1) not in used:
        used.append(m.group(1))
    rows.append(
        f"    InfantryType {{ id: {index}, name: {ini_name(var, a['ininame'])}, "
        f"full_name: {text_id(var, a['name'])}, strength: {integer(var, a['strength'], 0, 0xFFFF)}, "
        f"ammo: {integer(var, a['ammo'], -1, 0x7FFF)}, "
        f"sight_range: {integer(var, a['sightrange'], 0, 255)}, "
        f"is_female: {boolean(var, a['is_female'])}, is_crawling: {boolean(var, a['is_crawling'])}, "
        f"is_civilian: {boolean(var, a['is_civilian'])}, is_theater: {boolean(var, a['is_theater'])}, "
        f"is_fraidy_cat: {boolean(var, a['is_fraidycat'])}, is_capture: {boolean(var, a['is_capture'])}, "
        f"fire_launch: {integer(var, a['firelaunch'], 0, 127)}, "
        f"prone_launch: {integer(var, a['pronelaunch'], 0, 127)}, "
        f"risk: {integer(var, a['risk'], 0, 0x7FFF)}, reward: {integer(var, a['reward'], 0, 0x7FFF)}, "
        f"primary: {weapon(var, a['primary'], defines)}, secondary: {weapon(var, a['secondary'], defines)}, "
        f"max_speed: {mph(var, a['maxspeed'])}, cost: {integer(var, a['cost'], 0, 0x7FFF)}, "
        f"scenario: {integer(var, a['scenario'], 0, 255)}, ownable: {ownable(var, a['ownable'], defines)}, "
        f"pre: {prerequisites(var, a['pre'], defines)}, do_controls: &{rust_name(m.group(1))} }}, // {enum_name} ({var})"
    )
if set(used) != set(tables):
    fail(f"unused *Dos tables: {sorted(set(tables) - set(used))}")

statics = []
for name in used:
    lines = [f"    DoInfo {{ frame: {f}, count: {c}, jump: {j} }}, // {d}"
             for (f, c, j), d in zip(tables[name], dos)]
    statics.append(f"/// IDATA.CPP {name}.\nstatic {rust_name(name)}: [DoInfo; DO_COUNT] = [\n"
                   + "\n".join(lines) + "\n];\n")

print(f"""// @generated by tools/gen_infantry.py from EA's IDATA.CPP and DEFINES.H. Do not edit.
//
// port: IDATA.CPP *Dos tables, InfantryTypeClass objects and InfantryTypeClass::Pointers[]

use crate::{{DoInfo, InfantryType, DO_COUNT}};

/// Every infantry type, indexed by its number (the InfantryType enum).
pub static INFANTRY: [InfantryType; {len(rows)}] = [
{chr(10).join(rows)}
];

{chr(10).join(statics)}""", end="")
