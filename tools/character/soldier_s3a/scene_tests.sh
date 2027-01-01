#!/bin/sh
# Run the engine's mannequin animator, IK and held-weapon tests
# (genos-scene-program: mesh_snapshot, held, rig_bridge) against a test
# mannequin built on assets/rigs/humanoid.skeleton instead of the test
# skeleton. The fixture tests stay as they are; this swaps the mannequin file
# for the run and puts the fixture back after it, also on an interrupt.
#
# Usage (from the repository root):
#   tools/character/soldier_s3a/scene_tests.sh [--out DIR] [--weapon-socket x,y,z,rx,ry,rz]
#
# --out DIR          work folder (default ./genos-debug/soldier/s3a/mannequin)
# --weapon-socket    the weapon socket on the new rig (default: the one
#                    soldier-s3a-fit-skeleton printed for the committed skeleton)
set -e
OUT=genos-debug/soldier/s3a/mannequin
SOCKET=" -0.609728,0.940439,0.131846,27.458,31.422,-3.877"
while [ $# -gt 0 ]; do
	case "$1" in
	--out) OUT="$2"; shift 2 ;;
	--weapon-socket) SOCKET=" $2"; shift 2 ;;
	-h|--help) sed -n '2,13p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
FIXTURE=assets/test/meshes/test_mannequin.json
mkdir -p "$OUT"
cargo build --release -p genos-meshkernel --example test_fixtures
target/release/examples/test_fixtures --out "$OUT" --skeleton assets/rigs/humanoid.skeleton --weapon-socket "$SOCKET"
cp "$FIXTURE" "$OUT/fixture_backup.json"
# Put the fixture back, then remove the work files: they hold document keys
# and clip sets for the test skeleton, which genos-assets check reports.
trap 'cp "$OUT/fixture_backup.json" "$FIXTURE" && rm -rf "$OUT"' EXIT INT TERM
cp "$OUT/test_mannequin.json" "$FIXTURE"
cargo test --release -p genos-scene-program --features mesh -- mesh_snapshot held rig_bridge
