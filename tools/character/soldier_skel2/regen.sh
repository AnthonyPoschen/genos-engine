#!/bin/sh
# Soldier skeleton round 2: regenerate every humanoid clip set in order on
# the split skeleton, at low priority, and print each step's FAIL lines.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do`):
#   sh tools/character/soldier_skel2/regen.sh [--skin BOUND.gmesh] [--out DIR] [--write]
#
# --skin   the bound body for the shoulder gate (default ./genos-debug/soldier/skel2/w/out/bound.gmesh)
# --out    logs and the scratch clips (default ./genos-debug/soldier/skel2/regen)
# --write  write assets/anims (without it the upper-body sets go to --out only)
#
# The generators key one spine and one neck bone (tools/character/soldier_a1/rig.py,
# VIRTUAL): clipsets.py merges the sets first and splits them after (skel3: the split
# solves each chain by its share rule inside the limits, rig.py solve_chain).
set -e
SKIN=genos-debug/soldier/skel2/w/out/bound.gmesh
OUT=genos-debug/soldier/skel2/regen
W=
while [ $# -gt 0 ]; do
	case "$1" in
	--skin) SKIN="$2"; shift 2 ;;
	--out) OUT="$2"; shift 2 ;;
	--write) W=--write; shift ;;
	-h|--help) sed -n '2,14p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
mkdir -p "$OUT"
N="nice -n 19 ionice -c 3 python3 -I"
T=tools/character
$N $T/soldier_skel2/clipsets.py merge > "$OUT/merge.log"
set +e
$N $T/soldier_a1/locomotion.py --write > "$OUT/loco.log" 2>&1 || echo "loco exit $?"
for w in carrier coat body; do
	$N $T/soldier_a3/upper.py $W --wear $w --skin "$SKIN" --out "$OUT/clips" > "$OUT/upper_$w.log" 2>&1 || echo "upper $w exit $?"
done
if [ -n "$W" ]; then
	$N $T/soldier_a3/actions.py --write --wear all > "$OUT/actions.log" 2>&1 || echo "actions exit $?"
	$N $T/soldier_a2/animator.py > "$OUT/animator.log" 2>&1 || echo "animator exit $?"
fi
set -e
$N $T/soldier_skel2/clipsets.py split > "$OUT/split.log"
for f in "$OUT"/*.log; do printf '%s: %s FAIL\n' "$(basename "$f")" "$(grep -c FAIL "$f" || true)"; done
