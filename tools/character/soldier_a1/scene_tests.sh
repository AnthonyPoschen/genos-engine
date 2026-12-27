#!/bin/sh
# Run the engine's mannequin animator, IK and held-weapon tests
# (genos-scene-program: mesh_snapshot, held, rig_bridge) with the A1
# locomotion clip sets in place of the test ones, on a test mannequin built on
# assets/rigs/humanoid.skeleton. The test locomotion and directional clip
# sets are swapped for the run (the locomotion one keeps the test aim_idle
# when the A1 set has none) and put back after it, also on an interrupt.
# The test animator's directional samples take each clip's own speed (the
# length of its velocity), so a slower side-step blends at its speed.
# When the clips folder has the A3 upper-body sets (humanoid_aim, _combat,
# _hands, _m4, _pistol, and the worn layers' _coat and _carrier), they replace
# the test aim, combat, hands, rifle, pistol, coat and carrier sets for the
# run too (each when it is in the folder).
#
# Usage (from the repository root):
#   tools/character/soldier_a1/scene_tests.sh [--out DIR] [--clips DIR] [--anim PATH] [--weapon-socket x,y,z,rx,ry,rz] [-- TEST FILTERS]
#
# --out DIR          work folder (default ./genos-debug/soldier/a1/mannequin)
# --clips DIR        folder of humanoid_locomotion.clips and
#                    humanoid_directional.clips (default assets/anims)
# --anim PATH        the animator to test in place of the test one, such as
#                    assets/anims/humanoid.anim (its samples keep their speeds;
#                    default: the test animator with the clips' speeds)
# --weapon-socket    the weapon socket on the new rig (default: the one
#                    fit-skeleton printed for the committed skeleton)
# TEST FILTERS       cargo test filters (default: mesh_snapshot held rig_bridge)
set -e
OUT=genos-debug/soldier/a1/mannequin
CLIPS=assets/anims
ANIM=
SOCKET=" -0.609728,0.940439,0.131846,27.458,31.422,-3.877"
while [ $# -gt 0 ]; do
	case "$1" in
	--out) OUT="$2"; shift 2 ;;
	--clips) CLIPS="$2"; shift 2 ;;
	--anim) ANIM="$2"; shift 2 ;;
	--weapon-socket) SOCKET=" $2"; shift 2 ;;
	--) shift; break ;;
	-h|--help) sed -n '2,24p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
[ $# -gt 0 ] || set -- mesh_snapshot held rig_bridge
FIX=assets/test
mkdir -p "$OUT"
cargo build --release -p genos-meshkernel --example test_fixtures
SETS="aim:aim combat:combat hands:hands m4:rifle pistol:pistol coat:coat carrier:carrier"
for f in meshes/test_mannequin.json anims/test_humanoid_locomotion.clips anims/test_humanoid_directional.clips anims/test_humanoid.anim \
	anims/test_humanoid_aim.clips anims/test_humanoid_combat.clips anims/test_humanoid_hands.clips anims/test_humanoid_rifle.clips anims/test_humanoid_pistol.clips \
	anims/test_humanoid_coat.clips anims/test_humanoid_carrier.clips; do
	cp "$FIX/$f" "$OUT/backup_$(basename "$f")"
done
restore() {
	cp "$OUT/backup_test_mannequin.json" "$FIX/meshes/test_mannequin.json"
	cp "$OUT/backup_test_humanoid_locomotion.clips" "$FIX/anims/test_humanoid_locomotion.clips"
	cp "$OUT/backup_test_humanoid_directional.clips" "$FIX/anims/test_humanoid_directional.clips"
	cp "$OUT/backup_test_humanoid.anim" "$FIX/anims/test_humanoid.anim"
	for s in $SETS; do cp "$OUT/backup_test_humanoid_${s#*:}.clips" "$FIX/anims/test_humanoid_${s#*:}.clips"; done
	# The work files hold document keys, which genos-assets check reports.
	rm -rf "$OUT"
}
trap restore EXIT INT TERM
if [ -f "$CLIPS/humanoid_aim.clips" ]; then
	for s in $SETS; do if [ -f "$CLIPS/humanoid_${s%%:*}.clips" ]; then cp "$CLIPS/humanoid_${s%%:*}.clips" "$FIX/anims/test_humanoid_${s#*:}.clips"; fi; done
fi
cargo run -q --release -p genos-character-animation -- scene-fixtures "$CLIPS" "$FIX/anims" "$ANIM"
target/release/examples/test_fixtures --out "$OUT" --skeleton assets/rigs/humanoid.skeleton --weapon-socket "$SOCKET"
cp "$OUT/test_mannequin.json" "$FIX/meshes/test_mannequin.json"
cargo test --release -p genos-scene-program --features mesh -- "$@"
