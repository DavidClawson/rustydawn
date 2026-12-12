#!/usr/bin/env bash
# Puts a built td-game together with what goes with it, ready to download:
#
#   cargo build --profile dist -p td-game
#   tools/release/package.sh VERSION windows|linux [OUT]
#
# .github/workflows/release.yml runs it.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
version=${1:?the version, e.g. v0.1.0}
system=${2:?windows or linux}
out=${3:-target/release-files}
name="rustydawn-$version-$system"
dir="$out/$name"
mkdir -p "$out"
[[ ! -e "$dir" ]] || { echo "$dir is already there" >&2; exit 1; }
mkdir -p "$dir/missions"
cp missions/*.INI missions/*.BIN "$dir/missions/"
cp LICENSE LICENSE-EA-ADDITIONAL-TERMS.md "$dir/"
cp expansion/SOUNDS/CREDITS.md "$dir/SOUND-CREDITS.md"
echo "https://github.com/DavidClawson/rustydawn/tree/$(git rev-parse HEAD)" > "$dir/SOURCE.txt"
if [[ $system == windows ]]; then
    cp target/dist/td-game.exe "$dir/rustydawn.exe"
    sed 's/$/\r/' tools/release/README.txt > "$dir/README.txt"
    cp "tools/release/Play Night Watch.bat" "$dir/"
    (cd "$out" && 7z a -bso0 "$name.zip" "$name")
    echo "$out/$name.zip"
else
    cp target/dist/td-game "$dir/rustydawn"
    cp tools/release/README.txt "$dir/"
    cp tools/release/play-night-watch.sh "$dir/"
    chmod +x "$dir/rustydawn" "$dir/play-night-watch.sh"
    tar -C "$out" -czf "$out/$name.tar.gz" "$name"
    echo "$out/$name.tar.gz"
fi
