#!/usr/bin/env bash
# build.sh DOC CMDS [MEM_GB]: run a command list into a fresh document under a
# memory cap (in chunks of 1000: mesh_do takes at most 1024 a call), then
# print the time and the describe reply.
set -euo pipefail
doc="$1"; cmds="$2"; mem="${3:-8}"
here="$(cd "$(dirname "$0")" && pwd)"
bin="$here/../../../../target/release/examples/mesh_do"
mkdir -p "$(dirname "$doc")"
rm -f "$doc" "$doc".chunk*
python3 -c '
import json, sys
cmds = json.load(open(sys.argv[1]))
for i in range(0, len(cmds), 1000):
    json.dump(cmds[i:i + 1000], open("%s.chunk%03d" % (sys.argv[2], i // 1000), "w"))
' "$cmds" "$doc"
t0=$(date +%s)
for chunk in "$doc".chunk*; do
  systemd-run --user --wait -q -P -p MemoryMax="${mem}G" -p Nice=19 -p IOSchedulingClass=idle --working-directory="$PWD" -- "$bin" "$doc" "$chunk" >"$doc.log" 2>&1 || { tail -c 800 "$doc.log"; exit 1; }
done
rm -f "$doc".chunk*
t1=$(date +%s)
echo "built $doc in $((t1 - t0)) s"
"$bin" "$doc" '{"command":"describe"}' --no-save | head -c 300
echo
