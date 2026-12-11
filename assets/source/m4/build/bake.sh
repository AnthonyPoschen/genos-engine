#!/usr/bin/env bash
# bake.sh NAME HI_CMDS LO_CMDS SIZE LEVELS OUT [MEM_GB] [EXTRA_BUILD_ARGS]
# Build the high master (subdivided LEVELS times with creases over 30
# degrees) and the low game mesh, then genos-mesh-build at SIZE into OUT.
# Holds the shared heavy-run lock for the subdivide and the bake.
set -euo pipefail
name="$1"; hi="$2"; lo="$3"; size="$4"; levels="$5"; out="$6"; mem="${7:-12}"; extra="${8:-}"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../../.." && pwd)"
# The shared heavy-run lock lives in the main checkout (worktrees share it).
lock="$(cd "$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)/genos-debug/agents/heavy.lock"
mkdir -p "$(dirname "$lock")"
src="$out/src"
mkdir -p "$src"
bash "$here/build.sh" "$src/master.json" "$hi" "$mem" | tail -2
bash "$here/build.sh" "$src/cage.json" "$lo" "$mem" | tail -1
t0=$(date +%s)
flock "$lock" systemd-run --user --wait -q -P -p MemoryMax="${mem}G" -p Nice=19 -p IOSchedulingClass=idle --working-directory="$PWD" -- \
  "$root/target/release/examples/mesh_do" "$src/master.json" "[{\"command\":\"subdivide\",\"levels\":$levels,\"crease_angle\":30}]" >"$src/subdivide.log" 2>&1 || { tail -c 600 "$src/subdivide.log"; exit 1; }
t1=$(date +%s)
flock "$lock" systemd-run --user --wait -q -P -p MemoryMax="${mem}G" -p Nice=19 -p IOSchedulingClass=idle --working-directory="$PWD" -- \
  "$root/target/release/genos-mesh-build" --size "$size" --format json --name "$name" --materials "$root/assets/materials" --source "$src" --out "$out" $extra >"$out/build.log" 2>&1 || { tail -c 600 "$out/build.log"; exit 1; }
t2=$(date +%s)
python3 -c '
import json, sys
r = json.load(open(sys.argv[1])); b = r["bake"]
print("high_faces", r["high_faces"], "low_faces", r["low_faces"], "misses", b["ray_misses"], "ray_ms", b["elapsed_ms"], "material_ms", b["material_elapsed_ms"], "total_ms", r["total_elapsed_ms"])
print([(m["name"], m["texels"]) for m in r["materials"]])
' "$out/build_report.json"
echo "subdivide $((t1 - t0)) s, bake $((t2 - t1)) s (with lock wait)"
