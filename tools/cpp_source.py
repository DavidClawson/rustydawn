"""Helpers shared by gen_buildings.py, gen_units.py, gen_infantry.py and gen_aircraft.py for
reading EA's C++.

The older generators (gen_terrains.py, gen_overlays.py, ...) carry their own copies of
strip_comments/call_args/enum_values; these are the same ideas plus a small preprocessor,
because BDATA.CPP, UDATA.CPP, IDATA.CPP and the DEFINES.H enums contain #ifdef blocks.
"""
import ast
import re
import sys
from pathlib import Path

PROG = Path(sys.argv[0]).stem


def fail(msg):
    sys.exit(f"{PROG}: {msg}")


# Every macro an #ifdef/#ifndef in the parsed text may test, and whether it is defined in
# the shipped build. Anything else makes the preprocessor fail, so a new conditional can't
# silently pick a branch. check_macros() re-verifies each decision against the source tree.
MACROS = {
    # DEFINES.H: "//#define ADVANCED" (advanced balancing, commented out).
    "ADVANCED": False,
    # DEFINES.H: "#define PATCH // Super patch (1.17?)".
    "PATCH": True,
    # DEFINES.H: "//#define PETROGLYPH_EXAMPLE_MOD" (the example nuke tank mod).
    "PETROGLYPH_EXAMPLE_MOD": False,
    # DEFINES.H: "#define CHEAT_KEYS" (debug dumps and cheat keys; DRIVE.CPP's Debug_Dump).
    "CHEAT_KEYS": True,
    # DEFINES.H: "//#define SCENARIO_EDITOR".
    "SCENARIO_EDITOR": False,
    # Never #defined anywhere (dead code markers).
    "OBSOLETE": False,
    "NEVER": False,
    "cuts": False,
}


def check_macros(src):
    """Re-checks the MACROS decisions: each defined one has an active #define in DEFINES.H;
    no undefined one is #defined in any header or source file or in the project's
    PreprocessorDefinitions."""
    sources = [p for p in src.iterdir() if p.suffix.upper() in (".H", ".CPP")]
    texts = {p.name: strip_comments(p.read_text(encoding="latin-1")) for p in sources}
    defines = texts.get("DEFINES.H")
    if defines is None:
        fail("no DEFINES.H")
    project = "".join(re.findall(r"<PreprocessorDefinitions>(.*?)</PreprocessorDefinitions>",
                                 (src / "TiberianDawn.vcxproj").read_text(encoding="latin-1")))
    for name, defined in MACROS.items():
        pattern = re.compile(rf"^\s*#\s*define\s+{name}\b", re.M)
        where = sorted(n for n, t in texts.items() if pattern.search(t))
        if defined:
            if where != ["DEFINES.H"]:
                fail(f"expected {name} to be #defined in DEFINES.H only, found it in {where}")
        elif where or re.search(rf"\b{name}\b", project):
            fail(f"{name} is assumed undefined but is #defined in {where or 'the vcxproj'}")


def strip_comments(text):
    """Blanks out // and /* */ comments (keeping their newlines), leaving string literals alone."""
    token = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"', re.S)

    def blank(m):
        s = m.group(0)
        return s if s.startswith('"') else " " + "\n" * s.count("\n")
    return token.sub(blank, text)


def preprocess(text, where):
    """Resolves #ifdef/#ifndef/#else/#endif using MACROS; inactive lines become blank (so line
    structure survives). Expects comment-stripped text. Fails on #if/#elif or an unknown macro."""
    out, stack = [], []  # stack of (this branch active, parent active)
    for line in text.split("\n"):
        d = re.match(r"\s*#\s*(\w+)\s*(.*)$", line)
        active = all(a for a, _ in stack)
        if d and d.group(1) in ("ifdef", "ifndef"):
            name = d.group(2).split()[0] if d.group(2).split() else ""
            if name not in MACROS:
                fail(f"{where}: no decision for macro '{name}' (#{d.group(1)})")
            taken = MACROS[name] if d.group(1) == "ifdef" else not MACROS[name]
            stack.append((taken, active))
            out.append("")
        elif d and d.group(1) in ("if", "elif"):
            fail(f"{where}: can't evaluate #{d.group(1)} {d.group(2)}")
        elif d and d.group(1) == "else":
            if not stack:
                fail(f"{where}: #else without #if")
            taken, parent = stack.pop()
            stack.append((not taken, parent))
            out.append("")
        elif d and d.group(1) == "endif":
            # The C++ has "#endif PETROGLYPH_EXAMPLE_MOD": trailing tokens are ignored.
            if not stack:
                fail(f"{where}: #endif without #if")
            stack.pop()
            out.append("")
        else:
            out.append(line if active else "")
    if stack:
        fail(f"{where}: unterminated #ifdef")
    return "\n".join(out)


def read_source(src, name):
    """A source file, comment-stripped and preprocessed."""
    return preprocess(strip_comments((src / name).read_text(encoding="latin-1")), name)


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


def enum_values(defines, name, prefix, base):
    """The members of `typedef enum name : base {...} name;` in order, and the _NONE value.
    `defines` must be comment-stripped; the enum body is preprocessed here. Only _NONE, _FIRST (= 0) and a leading `= 0` may carry
    explicit values, so the list index is the enum value."""
    m = re.search(rf"typedef enum {name}\s*:\s*([\w ]+?)\s*\{{(.*?)\}}\s*{name};", defines, re.S)
    if not m:
        fail(f"no {name} enum in DEFINES.H")
    if m.group(1) != base:
        fail(f"{name} is based on '{m.group(1)}', expected '{base}'")
    values, none = [], None
    for line in preprocess(m.group(2), f"DEFINES.H {name}").splitlines():
        e = re.match(rf"\s*({prefix}_\w+)\s*(?:=\s*([^,]+?))?\s*,?\s*$", line)
        if not e:
            if line.strip():
                fail(f"can't parse {name} line: {line.strip()}")
            continue
        ident, value = e.groups()
        if ident == f"{prefix}_NONE" or ident == f"{prefix}_NOTHING":
            none = int(value)
        elif ident == f"{prefix}_FIRST":
            if value.strip() != "0":
                fail(f"{prefix}_FIRST is {value}")
        elif ident == f"{prefix}_COUNT":
            if value:
                fail(f"{prefix}_COUNT has an explicit value")
        elif value and not (value == "0" and not values):
            fail(f"{ident} has an explicit value")
        else:
            values.append(ident)
    return values, none


def define(text, name, where):
    m = re.search(rf"^\s*#define\s+{name}\s+(.+?)\s*$", text, re.M)
    if not m:
        fail(f"no #define {name} in {where}")
    return m.group(1)


def constructor_params(code, cls):
    """The parameter list of cls::cls(...) as normalized strings."""
    ctor = re.search(rf"\b{cls}::{cls}\s*\(", code)
    if not ctor:
        fail(f"no {cls} constructor")
    return call_args(code, ctor.end() - 1)


def objects(code, cls):
    """Each `[static] cls const var(args...)` object, as {var: [args]} in source order."""
    decl = re.compile(rf"\b(?:(?:static|volatile)\s+)*{cls}\s+const\s+(\w+)\s*\(")
    found = {}
    for d in decl.finditer(code):
        if d.group(1) in found:
            fail(f"{cls} {d.group(1)} defined twice")
        found[d.group(1)] = call_args(code, d.end() - 1)
    return found


def pointers(code, cls, count):
    """The variables listed in cls::Pointers[count], in order."""
    m = re.search(rf"{cls} const \* const {cls}::Pointers\[{count}\]\s*=\s*\{{(.*?)\}};", code, re.S)
    if not m:
        fail(f"no {cls}::Pointers[]")
    body = m.group(1)
    names = re.findall(r"&\s*(\w+)", body)
    if re.sub(r"&\s*\w+|[\s,]", "", body):
        fail(f"{cls}::Pointers[] has entries that aren't &object")
    if len(set(names)) != len(names):
        fail(f"an object appears twice in {cls}::Pointers[]")
    return names


def evaluate(expr, names):
    """Evaluates an integer constant expression (+ - * / parentheses, named constants).
    Division truncates toward zero, as C's does."""
    def ev(node):
        if isinstance(node, ast.Expression):
            return ev(node.body)
        if isinstance(node, ast.Constant) and isinstance(node.value, int):
            return node.value
        if isinstance(node, ast.Name) and node.id in names:
            return names[node.id]
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, (ast.USub, ast.UAdd)):
            v = ev(node.operand)
            return -v if isinstance(node.op, ast.USub) else v
        if isinstance(node, ast.BinOp) and isinstance(node.op, ast.Div):
            a, b = ev(node.left), ev(node.right)
            if b == 0:
                fail(f"division by zero in {expr!r}")
            q = abs(a) // abs(b)
            return q if (a < 0) == (b < 0) else -q
        if isinstance(node, ast.BinOp) and isinstance(node.op, (ast.Add, ast.Sub, ast.Mult)):
            a, b = ev(node.left), ev(node.right)
            return a + b if isinstance(node.op, ast.Add) else a - b if isinstance(node.op, ast.Sub) else a * b
        fail(f"can't evaluate {expr!r}")
    try:
        return ev(ast.parse(expr, mode="eval"))
    except SyntaxError:
        fail(f"can't parse {expr!r}")


def boolean(var, v):
    if v not in ("true", "false"):
        fail(f"{var}: expected true/false, got {v}")
    return v


def integer(var, v, lo, hi):
    if not re.fullmatch(r"-?\d+", v) or not lo <= int(v) <= hi:
        fail(f"{var}: expected an integer {lo}..{hi}, got {v}")
    return int(v)


def ini_name(var, v):
    if not re.fullmatch(r'"\w+"', v):
        fail(f"{var}: bad INI name {v}")
    return v


def text_id(var, v):
    if not re.fullmatch(r"TXT_\w+", v):
        fail(f"{var}: bad full name {v}")
    return f'"{v}"'


ARMOR = {"ARMOR_NONE": "None", "ARMOR_WOOD": "Wood", "ARMOR_ALUMINUM": "Aluminum",
         "ARMOR_STEEL": "Steel", "ARMOR_CONCRETE": "Concrete"}


def armor(var, v):
    if v not in ARMOR:
        fail(f"{var}: unknown armor {v}")
    return f"ArmorType::{ARMOR[v]}"


def lib_consts(prefix):
    """`pub const {prefix}_X: usize = N;` declarations in td-data's lib.rs, as [(X, N)]."""
    lib = (Path(__file__).resolve().parent.parent / "crates/td-data/src/lib.rs").read_text()
    return [(n, int(v)) for n, v in re.findall(rf"^pub const ({prefix}_\w+): usize = (\d+);", lib, re.M)]


_WEAPONS = None


def weapon(var, v, defines):
    """A WeaponType argument as its number, -1 for WEAPON_NONE."""
    global _WEAPONS
    if _WEAPONS is None:
        _WEAPONS = enum_values(defines, "WeaponType", "WEAPON", "char")
    names, none = _WEAPONS
    if v == "WEAPON_NONE":
        return none
    if v not in names:
        fail(f"{var}: unknown weapon {v}")
    return names.index(v)


def ownable(var, v, defines):
    """An `ownable` argument: HOUSEF_* flags or'd together, each `1 << HOUSE_*` (DEFINES.H),
    as a house bit mask."""
    m = re.search(r"typedef enum HousesType\s*:\s*char\s*\{(.*?)\}\s*HousesType;", defines, re.S)
    if not m:
        fail("no HousesType enum in DEFINES.H")
    houses = re.findall(r"(HOUSE_\w+)\s*(?:=[^,]*)?,", m.group(1))
    if houses[0] != "HOUSE_NONE" or "HOUSE_COUNT" not in houses or \
            not re.search(r"HOUSE_NONE\s*=\s*-1\s*,", m.group(1)):
        fail("HousesType no longer starts HOUSE_NONE=-1")
    houses = houses[1:houses.index("HOUSE_COUNT")]
    if any("=" in line for line in re.findall(r"HOUSE_(?!NONE|FIRST)\w+\s*=", m.group(1))):
        fail("a HousesType member has an explicit value")
    mask = 0
    for flag in v.split("|"):
        flag = flag.strip()
        m = re.fullmatch(r"HOUSEF_(\w+)", flag)
        if not m or f"HOUSE_{m.group(1)}" not in houses:
            fail(f"{var}: unknown owner flag {flag!r} in {v!r}")
        if not re.search(rf"^#define\s+{flag}\s+\(1<<HOUSE_{m.group(1)}\)\s*$", defines, re.M):
            fail(f"{flag} isn't (1<<HOUSE_{m.group(1)})")
        mask |= 1 << houses.index(f"HOUSE_{m.group(1)}")
    return mask


_STRUCTS = None


def prerequisites(var, v, defines):
    """A `pre` argument: STRUCTF_NONE (0L) or STRUCTF_* flags or'd together, each
    `(1L << STRUCT_*)` (DEFINES.H), as a mask with one bit per StructType number."""
    global _STRUCTS
    if _STRUCTS is None:
        _STRUCTS, _ = enum_values(defines, "StructType", "STRUCT", "char")
    if v == "STRUCTF_NONE":
        if not re.search(r"^\s*#define\s+STRUCTF_NONE\s+0L\s*$", defines, re.M):
            fail("STRUCTF_NONE isn't 0L")
        return 0
    mask = 0
    for flag in v.split("|"):
        flag = flag.strip()
        m = re.fullmatch(r"STRUCTF_(\w+)", flag)
        if not m or f"STRUCT_{m.group(1)}" not in _STRUCTS:
            fail(f"{var}: unknown prerequisite flag {flag!r} in {v!r}")
        if not re.search(rf"^\s*#define\s+{flag}\s+\(1L << STRUCT_{m.group(1)}\)\s*$", defines, re.M):
            fail(f"{flag} isn't (1L << STRUCT_{m.group(1)})")
        bit = _STRUCTS.index(f"STRUCT_{m.group(1)}")
        if bit >= 31:
            fail(f"{flag} is bit {bit}, past a positive 32-bit long")
        if mask & (1 << bit):
            fail(f"{var}: {flag} appears twice in {v!r}")
        mask |= 1 << bit
    return mask


def techno_sets(techno, member, arg):
    """Fails unless the TechnoTypeClass constructor's body (TECHNO.CPP, comment-stripped)
    contains `member = arg;`."""
    ctor = re.search(r"\bTechnoTypeClass::TechnoTypeClass\s*\(", techno)
    if not ctor:
        fail("no TechnoTypeClass constructor in TECHNO.CPP")
    start = techno.index("{", ctor.end())
    depth = 0
    for i in range(start, len(techno)):
        depth += {"{": 1, "}": -1}.get(techno[i], 0)
        if depth == 0:
            body = techno[start:i]
            break
    else:
        fail("TechnoTypeClass constructor body is unterminated")
    if not re.search(rf"(?<![\w.>])\b{member}\s*=\s*{arg}\s*;", body):
        fail(f"the TechnoTypeClass constructor no longer sets {member} = {arg}")
