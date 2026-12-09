"""head_v2_swap.py BODY.json OUT.json: write the mesh_do list that swaps the S1 body's head for the
head template v2 (2026-12-09).

The old head (every face whose corners are all in part `head`), the body's old
eyeballs, and the top row of the neck bridge (the faces that touch the old neck
ring) are deleted. The new template goes in at the old placement offset, real
size (the old head was widened 1.06 in x; the v2 template is built to the ANSUR
II head breadth), and its 28-vertex neck ring is bridged to the neck's next ring.
"""
import json
import sys

d = json.load(open(sys.argv[1]))["mesh"]
parts = {p["name"]: set(p["vertices"]) for p in d["parts"]}
head = parts["head"]
ring = parts["neck_ring"]
faces = {f[0]: f[1] for f in d["faces"]}
old_head = [f for f, c in faces.items() if all(v in head for v in c)]
eyes = [f for f, c in faces.items() if all(v in parts["eyeball_l"] | parts["eyeball_r"] for v in c)]
bridge_top = [f for f, c in faces.items() if sum(v in ring for v in c) >= 2 and not all(v in head for v in c)]
assert len(bridge_top) == 28, len(bridge_top)
remove = sorted(set(old_head + eyes + bridge_top))
heads = list(dict.fromkeys([p["name"] for p in d["parts"] if p.get("parent") == "head"] + ["head", "eyeball_l", "eyeball_r"]))  # once each: the eyeballs may be children of the head
cmds = [
    {"command": "select", "mode": "face", "by": "ids", "faces": remove},
    {"command": "select_delete"},
]
cmds += [{"command": "remove_part", "name": n} for n in heads]
cmds += [
    {"command": "add_template", "kind": "head", "part": "head", "at": [0, 1.535, 0.0599]},
    {"command": "set_part_parent", "name": "head", "parent": "body"},
    {"command": "select", "mode": "edge", "by": "boundary"},
    {"command": "loop_bridge", "segments": 1},
    {"command": "describe"},
]
json.dump(cmds, open(sys.argv[2], "w"))
print(len(old_head), "head faces,", len(eyes), "eyeball faces,", len(bridge_top), "bridge faces; parts removed:", heads)
