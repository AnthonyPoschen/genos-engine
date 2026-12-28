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
