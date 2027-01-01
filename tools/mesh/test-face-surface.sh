#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/test-face.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
src=assets/source/dunlin-b11
old=assets/built/dunlin-b10
probe=target/release/examples/mesh_do
for name in head second; do
    if [[ $name == head ]]; then
        options=(--profile assets/source/humanoid-h1/profile.json --amount 0.55 --key bb11ac01ab220001)
    else
        options=(--key bb11ac01ab220002)
    fi
    python tools/mesh/fit-face.py "$old/$name.json" "$src/fit.json" "${options[@]}" --out "$tmp/$name"
    result=$tmp/$name/head.json
    cmp "$result" "assets/built/dunlin-b11/$name.json"
    "$probe" "$result" '{"command":"check","triangle_budget":150000}' --no-save --full | jq -e '.ok'
    "$probe" "$result" '{"command":"junk_report","all":true}' --no-save --full |
        jq -e '.slivers==0 and .folds<=31'
    tools/mesh/aperture.sh "$result" assets/source/dunlin-b3/samples.json --mesh-do "$probe" | jq -e '.ok'
done
verify=(blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-face-views.py --)
for name in head second; do
    "${verify[@]}" "$old/$name.json" "$tmp/$name/head.json" "$src/scan-test.npz"
done
if "${verify[@]}" "$old/head.json" "$old/head.json" "$src/scan-test.npz" >"$tmp/control" 2>&1; then exit 1; fi
grep -q 'expected lower capped error' "$tmp/control"
# A globally improved fit can still pull the lash line, eyeballs or ears.
python - "$old" "$tmp" <<'PY'
import json
import sys
from pathlib import Path
import numpy as np

old, new = map(Path, sys.argv[1:])
for name in ("head", "second"):
    a = json.loads((old / (name + ".json")).read_text())["mesh"]
    b = json.loads((new / name / "head.json").read_text())["mesh"]
    assert a["faces"] == b["faces"] and a["parts"] == b["parts"]
    p = np.array(a["vertices"])[:, 1:] * 1000
    q = np.array(b["vertices"])[:, 1:] * 1000
    x, y, z = p.T
    fixed = (np.hypot((abs(x)-31.5)/16, (y-1684)/10) <= 1.14) & (z>70)
    for part in a["parts"]:
        if part["name"] != "face":
            fixed[np.array(part["vertices"]) - 1] = True
    assert fixed.any() and np.array_equal(p[fixed],q[fixed])
PY
tools/mesh/profile-error.sh "$tmp/head/head.json" assets/source/humanoid-h1/profile.json --part face | jq -e '.mae_mm<0.83'
