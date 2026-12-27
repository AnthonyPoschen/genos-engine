#!/bin/sh
# Soldier skeleton round 2: split a bound document's neck and spine weights
# (soldier-skel2-reweight) through a JSON copy.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do`):
#   sh tools/character/soldier_skel2/reweight.sh FROM.gmesh OUT_DIR [soldier-skel2-reweight options]
#
# FROM.gmesh  a document bound to the one-neck, one-spine skeleton
# OUT_DIR     writes OUT_DIR/<name>.gmesh (the document's own name)
set -e
FROM=$1; OUT=$2; shift 2
NAME=$(basename "$FROM" .gmesh)
MESH_DO=target/release/examples/mesh_do
mkdir -p "$OUT"
$MESH_DO "$FROM" "{\"command\":\"save\",\"path\":\"$PWD/$OUT/$NAME.json\"}" --no-save > /dev/null
cargo run -q --release -p genos-character --bin soldier-skel2-reweight -- "$OUT/$NAME.json" "$@"
$MESH_DO "$OUT/$NAME.json" "{\"command\":\"save\",\"path\":\"$PWD/$OUT/$NAME.gmesh\"}" --no-save > /dev/null
# The JSON copy holds the document's key; genos-assets check reports duplicated keys.
rm -f "$OUT/$NAME.json" "$OUT/$NAME.json.history.json"
echo "split: $OUT/$NAME.gmesh"
