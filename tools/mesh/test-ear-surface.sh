#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/test-ear-surface.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
src=assets/source/dunlin-b10
base=assets/built/dunlin-b7/head.json
for fit in dunlin second; do
    if [[ $fit == dunlin ]]; then
        options=(--key bb10ac01ab220001 --height 1.025 --lobe 1)
        expected=head
    else
        options=(--key bb10ac01ab220002 --projection 3.2)
        expected=second
    fi
    python tools/mesh/build-ears.py "$base" "assets/source/dunlin-b9/$fit.json" "${options[@]}" --fit "$src/$fit.json" --out "$tmp/$fit"
    result=$tmp/$fit/head.json
    cmp "$result" "assets/built/dunlin-b10/$expected.json"
    target/release/examples/mesh_do "$result" '{"command":"junk_report","part":"ear_mass"}' --no-save --full |
        jq -e '.clean and .faces == 10528'
done
jq '.views=["side","side"]' "$src/dunlin.json" >"$tmp/invalid.json"
cp "$src/samples.npz" "$tmp/"
if python tools/mesh/build-ears.py "$base" assets/source/dunlin-b9/dunlin.json --fit "$tmp/invalid.json" --key bb10ac01ab220003 --out "$tmp" 2>"$tmp/error"; then
    exit 1
fi
grep -q 'distinct input views' "$tmp/error"
verify=(blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-ear-views.py --)
prior=assets/built/dunlin-b9/second.json
"${verify[@]}" "$prior" "$tmp/second/head.json" "$src/validation.npz"
if "${verify[@]}" "$prior" "$prior" "$src/validation.npz" >"$tmp/control" 2>&1; then exit 1; fi
grep -q 'expected lower capped error' "$tmp/control"
