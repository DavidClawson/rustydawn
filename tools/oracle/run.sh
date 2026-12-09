#!/usr/bin/env bash
# Runs the oracle driver under Wine against the user's Remastered install.
#
#   tools/oracle/run.sh SCG01EA 1500 [--objects] [--every N]
#
# RUSTYDAWN_TD_DATA must point at .../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN, as for
# the rest of rustydawn. The DLL and CONQUER.INI are taken from the install root
# three folders up. Wine is Steam's Proton if found, else `wine` on the PATH;
# override with WINE=/path/to/wine.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
: "${RUSTYDAWN_TD_DATA:?set RUSTYDAWN_TD_DATA to .../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN}"
data="$(cd "$RUSTYDAWN_TD_DATA" && pwd)"
root="$(cd "$data/../../.." && pwd)"
dll="${ORACLE_DLL:-$root/TiberianDawn.dll}"
[[ -f "$dll" ]] || { echo "no TiberianDawn.dll at $dll (set ORACLE_DLL)" >&2; exit 1; }

exe="${ORACLE_BUILD_DIR:-$here/../../target/oracle}/oracle.exe"
if [[ ! -f "$exe" || "$here/driver.c" -nt "$exe" ]]; then
    "$here/build.sh" > /dev/null
fi

if [[ -z "${WINE:-}" ]]; then
    for proton in "$root/../Proton - Experimental" "$root"/../Proton*; do
        if [[ -x "$proton/files/bin/wine" ]]; then
            WINE="$proton/files/bin/wine"
            break
        fi
    done
    WINE="${WINE:-wine}"
fi

# A private prefix and working folder: the DLL reads CONQUER.INI from the
# current directory, and nothing is written into the game install.
cache="${XDG_CACHE_HOME:-$HOME/.cache}/rustydawn/oracle"
# A scenario given as a path to an .INI file goes to Wine as a Z: path.
args=("$@")
if [[ ${#args[@]} -gt 0 && ${args[0],,} == *.ini ]]; then
    ini=$(realpath "${args[0]}")
    args[0]="Z:${ini//\//\\}"
fi
# So does a command log.
for i in "${!args[@]}"; do
    if [[ ${args[i]} == --commands && $((i + 1)) -lt ${#args[@]} ]]; then
        log=$(realpath "${args[i + 1]}")
        args[i + 1]="Z:${log//\//\\}"
    fi
done

mkdir -p "$cache/work"
cp -f "$root/CONQUER.INI" "$cache/work/CONQUER.INI"
export WINEPREFIX="$cache/wineprefix" WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="

cd "$cache/work"
# Wine's own startup chatter goes to stderr; keep only the driver's lines there.
set +e
{ "$WINE" "$exe" "Z:$dll" "Z:$data/CD1/" "${args[@]}" 2>&1 1>&3 3>&- |
    grep -v -e FreeType -e freetype.org -e '2\.0\.5' -e 'wineserver: using' >&2; } 3>&1
status=${PIPESTATUS[0]}
exit "$status"
