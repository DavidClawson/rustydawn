#!/usr/bin/env python3
"""Generates crates/td-data/src/weapons.rs from EA's C++ (CONST.CPP, BBDATA.CPP, TYPE.H, DEFINES.H).

Three tables: the weapons (CONST.CPP Weapons[], WeaponTypeClass), the warheads (CONST.CPP
Warheads[], WarheadTypeClass) and the projectiles (BBDATA.CPP's BulletTypeClass objects, in
BulletTypeClass::Pointers[] order, which As_Reference indexes). Weapons[] and Warheads[] are
aggregate initializers, so the script checks the class members they fill are in the order it
reads them, and each row's trailing `// WEAPON_*` / `// WARHEAD_*` comment against the enum.
Pointers[] rows carry `// BULLET_*` comments, checked the same way. Each bullet's own first
argument (its Type) is kept as written: ClassSniper says BULLET_BULLET.

Usage: gen_weapons.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/weapons.rs
"""
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # no tools/__pycache__ from importing cpp_source
from cpp_source import (boolean, call_args, check_macros, constructor_params, enum_values, fail,
                        integer, objects, pointers, preprocess, read_source, strip_comments)

src = Path(sys.argv[1])
check_macros(src)
defines = strip_comments((src / "DEFINES.H").read_text(encoding="latin-1"))
typeh = strip_comments((src / "TYPE.H").read_text(encoding="latin-1"))
const_raw = preprocess((src / "CONST.CPP").read_text(encoding="latin-1"), "CONST.CPP (with comments)")
bb_raw = preprocess((src / "BBDATA.CPP").read_text(encoding="latin-1"), "BBDATA.CPP (with comments)")
bb = read_source(src, "BBDATA.CPP")

ANIMS, anim_none = enum_values(defines, "AnimType", "ANIM", "char")
WEAPONS, weapon_none = enum_values(defines, "WeaponType", "WEAPON", "char")
BULLETS, bullet_none = enum_values(defines, "BulletType", "BULLET", "char")
WARHEADS, warhead_none = enum_values(defines, "WarheadType", "WARHEAD", "char")
for name, none in [("ANIM", anim_none), ("WEAPON", weapon_none), ("BULLET", bullet_none),
                   ("WARHEAD", warhead_none)]:
    if none != -1:
        fail(f"{name}_NONE is {none}, expected -1")
voc = re.search(r"typedef enum VocType\s*:\s*char\s*\{(.*?)\}\s*VocType;", defines, re.S)
if not voc:
    fail("no VocType enum")
VOCS = set(re.findall(r"\b(VOC_\w+)", voc.group(1)))
armors = re.search(r"typedef enum ArmorType\s*:\s*[\w ]+?\s*\{(.*?)\}\s*ArmorType;", defines, re.S)
if not armors or re.findall(r"\b(ARMOR_\w+)", armors.group(1)) != [
        "ARMOR_NONE", "ARMOR_WOOD", "ARMOR_ALUMINUM", "ARMOR_STEEL", "ARMOR_CONCRETE", "ARMOR_COUNT"]:
    fail("ArmorType changed")
mph_enum = re.search(r"typedef enum MPHType\s*:\s*unsigned char\s*\{(.*?)\}\s*MPHType;", defines, re.S)
if not mph_enum:
    fail("no MPHType enum")
MPH = {name: int(value) for name, value in re.findall(r"(MPH_\w+)\s*=\s*(\d+)", mph_enum.group(1))}


def members(cls):
    """The data members of `class cls` in TYPE.H, as (type, name) pairs, in order."""
    m = re.search(rf"\bclass {cls}\b[^{{]*\{{(.*?)\n\}};", typeh, re.S)
    if not m:
        fail(f"no class {cls} in TYPE.H")
    out = []
    for line in m.group(1).splitlines():
        d = re.fullmatch(r"\s*([\w ]+?)\s+(\w+)(\[\w+\])?\s*(?::\s*1\s*)?;\s*", line)
        if d and d.group(1) not in ("public", "private", "protected", "return"):
            out.append((d.group(1), d.group(2) + (d.group(3) or "")))
    return out


def table(raw, ctype, name, count):
    """The rows of `ctype const name[count] = {...};` as (fields, trailing comment)."""
    m = re.search(rf"{ctype} const {name}\[{count}\]\s*=\s*\{{(.*?)\n\}};", raw, re.S)
    if not m:
        fail(f"no {name}[] in CONST.CPP")
    rows = []
    for line in m.group(1).splitlines():
        r = re.fullmatch(r"\s*\{(.*)\}\s*,?\s*//\s*(\w+).*", line)
        if r:
            body = r.group(1)
            arrays = re.findall(r"\{([^{}]*)\}", body)
            body = re.sub(r"\{[^{}]*\}", "@", body)
            fields = [f.strip() for f in body.split(",")]
            fields = [[a.strip() for a in arrays.pop(0).split(",")] if f == "@" else f for f in fields]
            rows.append((fields, r.group(2)))
        elif line.strip():
            fail(f"can't parse {name}[] line: {line.strip()}")
    return rows


def anim(var, v):
    if v == "ANIM_NONE":
        return -1
    if v not in ANIMS:
        fail(f"{var}: unknown animation {v}")
    return ANIMS.index(v)


# Weapons[].
if members("WeaponTypeClass") != [("BulletType", "Fires"), ("unsigned char", "Attack"),
                                  ("unsigned char", "ROF"), ("int", "Range"),
                                  ("VocType", "Sound"), ("AnimType", "Anim")]:
    fail(f"WeaponTypeClass members changed: {members('WeaponTypeClass')}")
weapons = table(const_raw, "WeaponTypeClass", "Weapons", "WEAPON_COUNT")
if [c for _, c in weapons] != WEAPONS:
    fail("Weapons[] rows don't follow the WeaponType enum")
weapon_rows = []
for (fires, attack, rof, rng, sound, anim_), wname in weapons:
    if fires not in BULLETS:
        fail(f"{wname}: unknown bullet {fires}")
    if sound not in VOCS:
        fail(f"{wname}: unknown sound {sound}")
    if not re.fullmatch(r"0x[0-9A-Fa-f]+", rng):
        fail(f"{wname}: range {rng} isn't hex")
    weapon_rows.append((wname, BULLETS.index(fires), integer(wname, attack, 0, 255),
                        integer(wname, rof, 0, 255), int(rng, 16), sound, anim(wname, anim_)))

# Warheads[].
if members("WarheadTypeClass") != [("int", "SpreadFactor"), ("bool", "IsWallDestroyer"),
                                   ("bool", "IsWoodDestroyer"), ("bool", "IsTiberiumDestroyer"),
                                   ("unsigned", "Modifier[ARMOR_COUNT]")]:
    fail(f"WarheadTypeClass members changed: {members('WarheadTypeClass')}")
warheads = table(const_raw, "WarheadTypeClass", "Warheads", "WARHEAD_COUNT")
if [c for _, c in warheads] != WARHEADS:
    fail("Warheads[] rows don't follow the WarheadType enum")
warhead_rows = []
for fields, hname in warheads:
    if len(fields) != 5 or not isinstance(fields[4], list) or len(fields[4]) != 5:
        fail(f"{hname}: expected 4 values and a 5-armor table")
    spread, wall, wood, tib, mods = fields
    for m in mods:
        if not re.fullmatch(r"0x[0-9A-Fa-f]+", m):
            fail(f"{hname}: modifier {m} isn't hex")
    warhead_rows.append((hname, integer(hname, spread, 0, 255), boolean(hname, wall),
                         boolean(hname, wood), boolean(hname, tib), [int(m, 16) for m in mods]))

# Bullets.
PARAMS = ["BulletType type", "char const *ininame", "bool is_high", "bool is_homing",
          "bool is_arcing", "bool is_dropping", "bool is_invisible", "bool is_proximity_armed",
          "bool is_flame_equipped", "bool is_fueled", "bool is_faceless", "bool is_inaccurate",
          "bool is_translucent", "bool is_antiaircraft", "int arming", "int range",
          "MPHType maxspeed", "unsigned rot", "WarheadType warhead", "AnimType explosion"]
if constructor_params(bb, "BulletTypeClass") != PARAMS:
    fail("BulletTypeClass constructor signature changed")
ctor = re.search(r"\bBulletTypeClass::BulletTypeClass\s*\(", bb)
after = bb[ctor.end() - 1:]
base = re.search(r"\)\s*:\s*ObjectTypeClass\s*\(", after)
if call_args(after, base.end() - 1) != ["true", "false", "false", "true", "false", "false", "true",
                                        "true", "TXT_NONE", "ininame", "ARMOR_NONE", "0"]:
    fail("BulletTypeClass passes something new to ObjectTypeClass")
body = after[after.index("{", base.end()):after.index("}", base.end()) + 1]
for member, param in [("Explosion", "explosion"), ("IsHigh", "is_high"),
                      ("IsAntiAircraft", "is_antiaircraft"), ("IsTranslucent", "is_translucent"),
                      ("IsArcing", "is_arcing"), ("IsHoming", "is_homing"),
                      ("IsDropping", "is_dropping"), ("IsInvisible", "is_invisible"),
                      ("IsProximityArmed", "is_proximity_armed"),
                      ("IsFlameEquipped", "is_flame_equipped"), ("IsFueled", "is_fueled"),
                      ("IsFaceless", "is_faceless"), ("IsInaccurate", "is_inaccurate"),
                      ("Type", "type"), ("Warhead", "warhead"), ("MaxSpeed", "maxspeed"),
                      ("ROT", "rot"), ("Arming", "arming"), ("Range", "range")]:
    if not re.search(rf"\b{member}\s*=\s*{param}\s*;", body):
        fail(f"BulletTypeClass doesn't set {member} = {param}")
if len(re.findall(r"=", body)) != 19:
    fail("BulletTypeClass's constructor body sets something new")

objs = objects(bb, "BulletTypeClass")
names = pointers(bb, "BulletTypeClass", "BULLET_COUNT")
comments = re.findall(r"&\s*\w+\s*,?\s*//\s*(\w+)",
                      re.search(r"BulletTypeClass::Pointers\[BULLET_COUNT\]\s*=\s*\{(.*?)\};",
                                bb_raw, re.S).group(1))
if comments != BULLETS:
    fail("BulletTypeClass::Pointers[] rows don't follow the BulletType enum")
if sorted(names) != sorted(objs):
    fail("BulletTypeClass objects and Pointers[] differ")
FLAGS = ["is_high", "is_homing", "is_arcing", "is_dropping", "is_invisible", "is_proximity_armed",
         "is_flame_equipped", "is_fueled", "is_faceless", "is_inaccurate", "is_translucent",
         "is_antiaircraft"]
bullet_rows = []
for enum_name, var in zip(BULLETS, names):
    a = dict(zip([p.split()[-1].lstrip("*") for p in PARAMS], objs[var]))
    if a["type"] not in BULLETS:
        fail(f"{var}: unknown type {a['type']}")
    if not re.fullmatch(r'"[\w-]+"', a["ininame"]):
        fail(f"{var}: bad INI name {a['ininame']}")
    if a["maxspeed"] not in MPH:
        fail(f"{var}: unknown speed {a['maxspeed']}")
    if a["warhead"] not in WARHEADS:
        fail(f"{var}: unknown warhead {a['warhead']}")
    bullet_rows.append((enum_name, var, BULLETS.index(a["type"]), a["ininame"],
                        [boolean(var, a[f]) for f in FLAGS], integer(var, a["arming"], 0, 255),
                        integer(var, a["range"], 0, 0xFFFF), MPH[a["maxspeed"]],
                        integer(var, a["rot"], 0, 255), WARHEADS.index(a["warhead"]),
                        anim(var, a["explosion"])))


def rust_name(name, prefix):
    return name.removeprefix(prefix)


print(f"""// @generated by tools/gen_weapons.py from EA's CONST.CPP, BBDATA.CPP, TYPE.H and DEFINES.H.
// Do not edit.
//
// port: CONST.CPP Weapons[] and Warheads[], BBDATA.CPP BulletTypeClass objects and
// BulletTypeClass::Pointers[]

use crate::{{BulletType, WarheadType, WeaponType}};

/// Every weapon, indexed by its number (the WeaponType enum).
pub static WEAPONS: [WeaponType; {len(weapon_rows)}] = [""")
for wname, fires, attack, rof, rng, sound, an in weapon_rows:
    print(f'    WeaponType {{ name: "{rust_name(wname, "WEAPON_")}", fires: {fires}, attack: {attack}, '
          f'rof: {rof}, range: 0x{rng:04X}, sound: "{rust_name(sound, "VOC_")}", anim: {an} }},')
print(f"""];

/// Every warhead, indexed by its number (the WarheadType enum). Modifiers are against
/// none, wood, aluminum, steel and concrete armor, out of 256.
pub static WARHEADS: [WarheadType; {len(warhead_rows)}] = [""")
for hname, spread, wall, wood, tib, mods in warhead_rows:
    m = ", ".join(f"0x{v:X}" for v in mods)
    print(f'    WarheadType {{ name: "{rust_name(hname, "WARHEAD_")}", spread_factor: {spread}, '
          f'is_wall_destroyer: {wall}, is_wood_destroyer: {wood}, is_tiberium_destroyer: {tib}, '
          f'modifier: [{m}] }},')
print(f"""];

/// Every projectile, indexed by its number (the BulletType enum).
pub static BULLETS: [BulletType; {len(bullet_rows)}] = [""")
for enum_name, var, typ, ini, flags, arming, rng, speed, rot, warhead, expl in bullet_rows:
    f = ", ".join(f"{n}: {v}" for n, v in zip(FLAGS, flags))
    print(f'    BulletType {{ name: "{rust_name(enum_name, "BULLET_")}", type_: {typ}, ini_name: {ini}, '
          f'{f}, arming: {arming}, range: {rng}, max_speed: {speed}, rot: {rot}, '
          f'warhead: {warhead}, explosion: {expl} }}, // {var}')
print("];")
