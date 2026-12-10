#!/usr/bin/env python3
"""Failing layer pairs of one slot combination in chosen pose clips only
(soldier rig round 5).

`layer_check {poses: clips}` also judges every key of the worn options'
clip sets (the carrier's), so one pose took minutes. This probe clears the
option clip sets on a copy, adds the chosen pose clips, and prints each
failing pair with its worst pose and depth.

Usage (from the repository root):
  python3 -I tools/character/soldier_rig5/layer_probe.py DOC.gmesh [--wear slot=option ...]
      [--only POSE,POSE | --sets normal,production] [--clips pose_clips.json] [--out DIR]
"""
import argparse
import json
import os
import subprocess
import sys

ON_VEST = ["pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "back"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--wear", nargs="*", default=[])
    ap.add_argument("--only", default="")
    ap.add_argument("--sets", default="normal,production")
    ap.add_argument("--clips", default="genos-debug/soldier/rig5/clips/pose_clips.json")
    ap.add_argument("--out", default="genos-debug/soldier/rig5/layer_probe")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    wear = {}
    for kv in a.wear:
        s, o = kv.split("=")
        wear[s] = o
        if s == "armour" and o == "none":
            wear.update({p: "none" for p in ON_VEST})
    table = json.load(open(a.clips))
    only = set(a.only.split(",")) - {""}
    clips = [c for g in a.sets.split(",") for c in table.get(g, []) if not only or c["name"] in only]
    js = os.path.join(a.out, os.path.splitext(os.path.basename(a.doc))[0] + ".json")
    subprocess.run([a.mesh_do, a.doc, json.dumps({"command": "save", "path": os.path.abspath(js)}), "--no-save"], check=True, capture_output=True)
    doc = json.load(open(js))
    doc["clip_sets"] = []
    for slot in doc["mesh"]["slots"]:
        for o in slot["options"]:
            o["clip_sets"] = []
    doc["mesh"]["clips"] = []
    json.dump(doc, open(js, "w"))
    cmds = [{"command": "set_active", "slot": s, "option": o} for s, o in wear.items()] + clips
    cmds.append({"command": "layer_check", "reach": 0.05, "poses": "clips", "summary": True})
    cf = js + ".cmds.json"
    json.dump(cmds, open(cf, "w"))
    r = subprocess.run([a.mesh_do, js, cf, "--no-save", "--full"], capture_output=True, text=True)
    for p in (js, js + ".history.json", cf):
        if os.path.exists(p):
            os.remove(p)
    if r.returncode:
        sys.exit(r.stderr[-2000:])
    lc = json.JSONDecoder().raw_decode(r.stdout)[0]["replies"][-1]
    print(f"failing {lc['failing']}/{lc['checked']} over {len(clips)} poses")
    for line in lc.get("pairs", lc.get("lines", [])):
        print("  ", json.dumps(line)[:200])


if __name__ == "__main__":
    main()
