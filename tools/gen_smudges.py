#!/usr/bin/env python3
"""Generates crates/td-data/src/smudges.rs from EA's C++ (SDATA.CPP, DEFINES.H).

Smudges are craters, scorch marks and building bibs: transparent marks drawn over the
terrain. The script cross-checks three things: the SmudgeType enum order in DEFINES.H,
the SmudgeTypeClass::Pointers[] order in SDATA.CPP (which As_Reference indexes), and
each object's own SMUDGE_* argument. Every object must appear in Pointers[] exactly once.

Usage: gen_smudges.py TIBERIANDAWN_SOURCE_DIR > crates/td-data/src/smudges.rs
"""
import re
import sys
from pathlib import Path

src = Path(sys.argv[1])
defines = (src / "DEFINES.H").read_text(encoding="latin-1")
sdata = (src / "SDATA.CPP").read_text(encoding="latin-1")


def fail(msg):
    sys.exit(f"gen_smudges: {msg}")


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


# SmudgeType enum order: the numbers SmudgeTypeClass::Pointers[] is indexed by.
enum, none = enum_values("SmudgeType", "SMUDGE", "char")
if none != -1:
    fail(f"SMUDGE_NONE is {none}; lib.rs says -1")

# Pointers[]: the object for each enum value, in order. The last entry, Bibx3, is cast
# (it's declared volatile to dodge a Watcom optimiser bug) and has no trailing comma.
m = re.search(r"SmudgeTypeClass const \* const SmudgeTypeClass::Pointers\[SMUDGE_COUNT\]\s*=\s*\{(.*?)\};",
              sdata, re.S)
if not m:
    fail("no SmudgeTypeClass::Pointers[] in SDATA.CPP")
ptrs = m.group(1)
pointers = re.findall(r"(?:\(SmudgeTypeClass const \* const\)\s*)?&(\w+)\s*,?\s*//\s*(SMUDGE_\w+)", ptrs)
if len(pointers) != ptrs.count("&"):
    fail("some Pointers[] entries didn't parse")
if [e for _, e in pointers] != enum:
    fail("Pointers[] comments don't match the SmudgeType enum order")
if len({v for v, _ in pointers}) != len(pointers):
    fail("an object appears twice in Pointers[]")

# Check As_Reference really is *Pointers[type].
typeh = (src / "TYPE.H").read_text(encoding="latin-1")
if not re.search(r"static SmudgeTypeClass const &\s*As_Reference\(SmudgeType type\)\s*"
                 r"\{return \*Pointers\[type\];\};", typeh):
    fail("SmudgeTypeClass::As_Reference isn't *Pointers[type]")

# The constructor's parameters, so a reordered signature can't slip through.
code = strip_comments(sdata)
ctor = re.search(r"SmudgeTypeClass::SmudgeTypeClass\s*\(", code)
PARAMS = ["SmudgeType smudge", "char const *ininame", "int fullname", "int width", "int height",
          "bool isbib", "bool iscrater"]
if not ctor or call_args(code, ctor.end() - 1) != PARAMS:
    fail("SmudgeTypeClass constructor signature changed")

# Each SmudgeTypeClass object (comments stripped, so commented-out ones don't count).
decl = re.compile(r"\b(?:(?:static|volatile)\s+)*SmudgeTypeClass\s+const\s+(\w+)\s*\(")
objects = {}
for d in decl.finditer(code):
    args = call_args(code, d.end() - 1)
    if len(args) != len(PARAMS):
        fail(f"{d.group(1)} has {len(args)} arguments, expected {len(PARAMS)}")
    objects[d.group(1)] = args
if set(objects) != {v for v, _ in pointers}:
    fail(f"objects and Pointers[] differ: {sorted(set(objects) ^ {v for v, _ in pointers})}")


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
    stype, ini, fullname, width, height, bib, crater = objects[var]
    if stype != enum_name:
        fail(f"{var} says {stype} but sits at {enum_name}")
    if not re.fullmatch(r'"\w+"', ini):
        fail(f"{var}: bad INI name {ini}")
    if not re.fullmatch(r"TXT_\w+", fullname):
        fail(f"{var}: bad full name {fullname}")
    # SmudgeTypeClass::Occupy_List fills a static short[4*4], terminator included.
    if integer(var, width, 255) * integer(var, height, 255) >= 4 * 4:
        fail(f"{var}: {width}x{height} overflows Occupy_List's buffer")
    rows.append(
        f"    SmudgeType {{ id: {index}, name: {ini}, full_name: \"{fullname}\", "
        f"width: {int(width)}, height: {int(height)}, "
        f"is_bib: {boolean(var, bib)}, is_crater: {boolean(var, crater)} }}, // {enum_name}"
    )

print(f"""// @generated by tools/gen_smudges.py from EA's SDATA.CPP and DEFINES.H. Do not edit.
//
// port: SDATA.CPP SmudgeTypeClass objects and SmudgeTypeClass::Pointers[]

use crate::SmudgeType;

/// Every smudge type, indexed by its number (the SmudgeType enum).
pub static SMUDGES: [SmudgeType; {len(rows)}] = [
{chr(10).join(rows)}
];""")
