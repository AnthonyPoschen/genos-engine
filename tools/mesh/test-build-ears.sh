#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/test-ears.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
src=assets/source/dunlin-b8
base=assets/built/dunlin-b7/head.json
build=(python tools/mesh/build-ears.py "$base" "$src/design.json" --key bb08ac01ab220001 --lobe 1.8 --height 1.025)
"${build[@]}" --out "$tmp"
head=$tmp/head.json
cmp "$head" assets/built/dunlin-b8/head.json
probe=target/release/examples/mesh_do
"$probe" "$head" '{"command":"junk_report","all":true,"sliver_deg":10,"fold_deg":160}' --no-save --full |
    jq -e '.clean'
# Keep the stricter default visible. B8 has four sharp turns per rolled rim.
"$probe" "$head" '{"command":"junk_report","part":"ear_mass","top":12}' --no-save --full |
    jq -e '.faces > 0 and .slivers == 0 and .degenerate == 0 and .folds <= 8 and
        all(.worst[]; .kind == "fold" and .deg < 104 and
            (.at[0]|fabs) > 0.085 and (.at[1] > 1.645 and .at[1] < 1.650) and
            (.at[2] > -0.010 and .at[2] < -0.008))'
tools/mesh/portrait-regression.sh "$base" "$head" "$src/portrait.json" --ears "$src/ear.json" >"$tmp/report"
jq -e '.ok and (.ears|length)==14 and (.measurements|length)==92' "$tmp/report"
for side in left right; do
    tools/mesh/ear-relief.sh "$head" "$src/ear.json" --part ear_mass --side "$side" >/dev/null
done
"${build[@]}" --out "$tmp/variant" --projection 0.5 --width 1.02 --tilt 1
python - "$head" "$tmp/variant/head.json" <<'PY'
import json
import sys

def read(path):
    with open(path) as source:
        return json.load(source)["mesh"]

a, b = map(read, sys.argv[1:])
assert a["faces"] == b["faces"]
for part in a["parts"]:
    changes = sum(a["vertices"][i-1] != b["vertices"][i-1] for i in part["vertices"])
    if part["name"] == "ear_mass":
        assert changes > len(part["vertices"]) // 2
    if part["name"].startswith("eye_"):
        assert changes == 0
PY
if "${build[@]}" --out "$tmp" --part eye_l; then exit 1; fi
if "${build[@]}" --out "$tmp" --height 0; then exit 1; fi
if python tools/mesh/build-ears.py "$head" "$src/design.json" --key bb08ac01ab220002 --out "$tmp"; then exit 1; fi
cmp "$head" assets/built/dunlin-b8/head.json

# Different sitters use the same cut and independent design controls.
study=assets/source/dunlin-b9
for fit in dunlin second; do
    if [[ $fit == dunlin ]]; then
        options=(--key bb09ac01ab220001 --height 1.025 --lobe 1)
        expected=head
    else
        options=(--key bb09ac01ab220002 --projection 3.2)
        expected=second
    fi
    python tools/mesh/build-ears.py "$base" "$study/$fit.json" "${options[@]}" --out "$tmp/$fit"
    result=$tmp/$fit/head.json
    cmp "$result" "assets/built/dunlin-b9/$expected.json"
    "$probe" "$result" '{"command":"junk_report","part":"ear_mass"}' --no-save --full |
        jq -e '.clean and .faces == 10528'
done
python - "$head" "$tmp/dunlin/head.json" "$tmp/second/head.json" <<'PY'
import json
import sys
import numpy as np

def tip_span(path):
    with open(path) as stream:
        mesh = json.load(stream)["mesh"]
    ids = next(p["vertices"] for p in mesh["parts"] if p["name"] == "ear_mass")
    x, y, _ = np.array(mesh["vertices"])[np.array(ids)-1,1:].T * 1000
    for side in (1,-1):
        half = x * side > 0
        near = half & (abs(y - y[half].min() - 1) < .5)
        assert near.sum() > 20
        yield np.ptp(x[near])

old, dunlin, second = [list(tip_span(path)) for path in sys.argv[1:]]
print("Lower lobe spans (mm)", old, dunlin, second)
assert max(old) < 6 and min(dunlin + second) > 7
PY
