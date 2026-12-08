#!/usr/bin/env python3
"""Builds a candidate filename list for naming MIX entries (MIX stores only hashes).

Sources, all from EA's GPL C++ (no game data is read):
  - literal filenames in the source, e.g. "CONQUER.ENG";
  - short quoted identifiers (INI names such as "E1", "HTNK", "TEMPERAT"), each tried
    with every extension the game uses, plus the cameo/build-up names composed from them;
  - campaign/multiplayer scenario names (SC[GBJM]nnE[A-Z] with .INI and .BIN).

Usage: gen_names.py SOURCE_DIR [SOURCE_DIR...] > tools/names.txt
"""
import re
import sys
from pathlib import Path

EXTS = """SHP TEM DES WIN ICN AUD V00 V01 V02 V03 JUV PAL CPS WSA VQA VQP INI BIN MIX
FNT ENG MRF PCX CPP LUT DAT""".split()

literal = re.compile(rb'"([A-Za-z0-9_\-]{1,8}\.[A-Za-z0-9]{1,3})"')
ident = re.compile(rb'"([A-Za-z0-9_\-]{1,8})"')

names = set()
stems = set()
for root in sys.argv[1:]:
    for path in Path(root).rglob("*"):
        if path.suffix.upper() not in (".CPP", ".H", ".ASM"):
            continue
        text = path.read_bytes()
        names.update(m.decode().upper() for m in literal.findall(text))
        stems.update(m.decode().upper() for m in ident.findall(text))

# Names the C++ composes at runtime: cameos ("%sICON", "%sICNH", also from the first
# four letters, e.g. IDATA.CPP "%.4sICNH") and build-up animations (BDATA.CPP "%sMAKE").
for stem in list(stems):
    for base in {stem, stem[:4]}:
        for suffix in ("ICON", "ICNH", "MAKE"):
            if len(base + suffix) <= 8:
                stems.add(base + suffix)

for stem in stems:
    for ext in EXTS:
        names.add(f"{stem}.{ext}")

for side in "GBJM":
    for n in range(100):
        for d in "EWX":
            for v in "ABCDEFGHIJKLMNOPQRSTUVWXYZ":
                for ext in ("INI", "BIN"):
                    names.add(f"SC{side}{n:02d}{d}{v}.{ext}")

print("\n".join(sorted(names)))
