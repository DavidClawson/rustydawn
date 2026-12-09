#!/usr/bin/env bash
# Compares rustydawn's scenario loading with the real game: for each campaign
# scenario (or the ones named), diffs `td-headless map objects` against the
# oracle's objects at tick 0.
#
#   tools/oracle/compare_tick0.sh            # every campaign scenario
#   tools/oracle/compare_tick0.sh SCG01EA    # just these
#
# Exits non-zero if any scenario differs. Needs RUSTYDAWN_TD_DATA (see run.sh).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$here/../.."
: "${RUSTYDAWN_TD_DATA:?set RUSTYDAWN_TD_DATA to .../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN}"

cargo build -q --release -p td-headless --manifest-path "$repo/Cargo.toml"
headless="$repo/target/release/td-headless"

if (($#)); then
    scenarios=("$@")
else
    mapfile -t scenarios < <("$headless" map list --campaign)
fi

out="$repo/target/oracle/tick0"
mkdir -p "$out"
same=0
failed=()
for name in "${scenarios[@]}"; do
    "$headless" map objects "$name" > "$out/$name.ours"
    "$here/run.sh" "$name" 0 --objects | grep '^  ' > "$out/$name.oracle" || true
    if cmp -s "$out/$name.oracle" "$out/$name.ours"; then
        same=$((same + 1))
    else
        failed+=("$name")
        echo "== $name: oracle $(wc -l < "$out/$name.oracle") objects, ours $(wc -l < "$out/$name.ours")"
        diff "$out/$name.oracle" "$out/$name.ours" | grep '^[<>]' | head -8 || true
    fi
done
echo "tick 0 identical in $same of ${#scenarios[@]} scenarios (listings in $out)"
((${#failed[@]} == 0))
