#!/usr/bin/env python3
"""A copy of the dressed soldier for the combination gate, with the normal
range-of-motion poses and the production animator's sampled keys added as
static clips (so `genos-character-gate --poses clips` judges them), and the
document's own clip sets left out (their keys are the old test poses).

Usage (from the repository root, after
`python3 -I tools/character/soldier_s3b/posed_check.py DOC --clips-only --out DIR`):
  python3 -I tools/character/soldier_tops/gate_doc.py DOC.gmesh POSE_CLIPS.json OUT_DIR

Writes OUT_DIR/gate.gmesh. The option clip sets stay (the carrier's poses).
"""
import json
import os
import shutil
import subprocess
import sys

MESH_DO = "target/release/examples/mesh_do"


def main():
    doc, clips, out = sys.argv[1:4]
    os.makedirs(out, exist_ok=True)
    work = os.path.join(out, "gate.gmesh")
    shutil.copyfile(doc, work)
    table = json.load(open(clips))
    cmds = [{"command": "set_clip_sets", "clip_sets": []}] + table["normal"] + table.get("production", [])
    path = os.path.join(out, "gate_commands.json")
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([MESH_DO, work, path], capture_output=True, text=True)
    os.remove(path)
    hist = work + ".history.json"
    if os.path.exists(hist):
        os.remove(hist)
    if r.returncode != 0:
        sys.exit(r.stderr[-2000:])
    print(f"{len(cmds) - 1} pose clips -> {work}")


if __name__ == "__main__":
    main()
