#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/anatomy.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
src=assets/source/dunlin-b12
old=assets/built/dunlin-b11
base=assets/built/dunlin-b10/head.json
probe=target/release/examples/mesh_do
for n in 1 2 3 4; do
    case $n in
        1) set -- "$old/head.json" --forehead-from "$base";;
        2) set -- "$old/second.json";;
        *)
            python tools/mesh/fit-face.py "$base" "$src/fit$n.json" --amount 0.48 --key "bb12ac01ab22000$n" --out "$tmp/fit$n"
            set -- "$tmp/fit$n/head.json";;
    esac
    for jaw in 0 0.5 1; do
        python tools/mesh/build-face.py "$@" --jaw "$jaw" --key "bb12ac01ab22100$n" --out "$tmp/$n-$jaw" >"$tmp/log"
        if [[ $jaw == 0 ]]; then
            cat "$tmp/log"
            result=$tmp/$n-0/head.json
            if [[ $n == 1 ]]; then
                jq -e '.before.recess_mm>0.8 and .after.recess_mm<0 and .after.rise_mm<0' "$tmp/log"
                cmp "$result" assets/built/dunlin-b12/head.json
            elif [[ $n == 2 ]]; then
                cmp "$result" assets/built/dunlin-b12/second.json
            fi
            "$probe" "$result" '{"command":"check","triangle_budget":150000}' --no-save --full | jq -e .ok
            "$probe" "$result" '{"command":"junk_report","all":true}' --no-save --full | jq -e '.slivers==0 and .folds<=25'
            tools/mesh/aperture.sh "$result" assets/source/dunlin-b3/samples.json --mesh-do "$probe" | jq -e '.ok'
        fi
    done
done
blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-mouth.py -- "$tmp"
if python tools/mesh/build-face.py "$tmp/1-0/head.json" --key bb12ac01ab221100 --out "$tmp/repeat" >"$tmp/error" 2>&1; then exit 1; fi
grep -q 'expected an unmodified B11 cage' "$tmp/error"
