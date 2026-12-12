#!/usr/bin/env bash
# Puts a built td-game together with what goes with it, ready to download:
#
#   cargo build --profile dist -p td-game
#   tools/release/package.sh VERSION windows|macos|linux [OUT]
#
# .github/workflows/release.yml runs it.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
version=${1:?the version, e.g. v0.1.0}
system=${2:?windows, macos or linux}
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
elif [[ $system == macos ]]; then
    app="$dir/rustydawn.app/Contents"
    mkdir -p "$app/MacOS" "$app/Resources"
    cp target/dist/td-game "$app/MacOS/rustydawn"
    # A version there is numbers only.
    number=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
    sed "s/@VERSION@/$number/" tools/release/Info.plist > "$app/Info.plist"
    icons="$out/rustydawn.iconset"
    mkdir -p "$icons"
    for size in 16 32 128 256 512; do
        sips -z $size $size tools/release/icon.png --out "$icons/icon_${size}x$size.png" > /dev/null
        sips -z $((size * 2)) $((size * 2)) tools/release/icon.png --out "$icons/icon_${size}x$size@2x.png" > /dev/null
    done
    iconutil -c icns "$icons" -o "$app/Resources/rustydawn.icns"
    # Signed by nobody in particular, which Apple's chips ask for at least.
    codesign --force --sign - "$dir/rustydawn.app"
    codesign --verify --strict "$dir/rustydawn.app"
    cp tools/release/README.txt "$dir/"
    cp "tools/release/Play Night Watch.command" "$dir/"
    ditto -c -k --keepParent "$dir" "$out/$name.zip"
    echo "$out/$name.zip"
else
    cp target/dist/td-game "$dir/rustydawn"
    cp tools/release/README.txt "$dir/"
    cp tools/release/play-night-watch.sh "$dir/"
    chmod +x "$dir/rustydawn" "$dir/play-night-watch.sh"
    tar -C "$out" -czf "$out/$name.tar.gz" "$name"
    echo "$out/$name.tar.gz"
fi
