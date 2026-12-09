#!/usr/bin/env bash
# Builds the oracle driver, a 32-bit Windows program that runs the Remastered
# TiberianDawn.dll (see README.md). Needs the MinGW cross compiler:
#   sudo apt install gcc-mingw-w64-i686
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="${ORACLE_BUILD_DIR:-$here/../../target/oracle}"
mkdir -p "$out"
i686-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Wno-cast-function-type \
    -static -Wl,--stack,67108864 \
    -o "$out/oracle.exe" "$here/driver.c"
echo "$out/oracle.exe"
