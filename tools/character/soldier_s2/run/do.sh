#!/bin/sh
# do.sh STEP.json: snapshot dressed.json, then run the step on it once.
# Run from genos-debug/s2. Snapshots go to snaps/<n>_<step>.json (before the step).
# Prints the last ${TAIL:-600} characters of the reply.
set -e
mkdir -p snaps
n=$(ls snaps | wc -l)
if [ -f dressed.json ]; then cp dressed.json "snaps/$(printf %03d "$n")_$(basename "$1" .json).snap"; fi
../../target/release/examples/mesh_do dressed.json "$@" --full > last_reply.json
tail -c "${TAIL:-600}" last_reply.json
echo
