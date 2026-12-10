#!/usr/bin/env python3
"""The failing layer pairs of one slot combination at rest (layer_check),
with the depth and where the poking vertices are.

Usage (from the repository root):
  python3 -I tools/character/soldier_tops/layers.py DOC.gmesh [slot=option ...] [--contact GEAR:UNDER,...]

armour=none also takes the vest's pouches and the hydration carrier off.
"""
import json
import subprocess
import sys

MESH_DO = "target/release/examples/mesh_do"
ON_VEST = ["pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "back"]


def main():
    doc = sys.argv[1]
    wear, contact = {}, []
    args = sys.argv[2:]
    i = 0
    while i < len(args):
        if args[i] == "--contact":
            g, u = args[i + 1].split(":")
            contact.append((g.split(","), u.split(",")))
            i += 2
            continue
        s, o = args[i].split("=")
        wear[s] = o
        if s == "armour" and o == "none":
            wear.update({p: "none" for p in ON_VEST})
        i += 1
    cmds = [{"command": "set_active", "slot": s, "option": o} for s, o in wear.items()]
    cmds.append({"command": "layer_check", "reach": 0.05, "poses": "rest"})
    for g, u in contact:
        cmds.append({"command": "contact_check", "parts": g, "under": u, "reach": 0.05})
    cmds.append({"command": "save", "path": "x"})
    cmds.pop()
    r = subprocess.run([MESH_DO, doc, json.dumps(cmds), "--no-save", "--full"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(r.stderr)
    reps = json.JSONDecoder().raw_decode(r.stdout)[0]["replies"]
    lc = reps[len(wear)]
    pos = {}
    bad = [p for p in lc["pairs"] if p["rest"]["vertices"] > 0]
    ids = sorted({v for p in bad for v in p["rest"]["sample"][:3]})
    if ids:
        q = subprocess.run([MESH_DO, doc, json.dumps([{"command": "probe", "vertices": ids}]), "--no-save", "--full"], capture_output=True, text=True)
        try:
            for v in json.JSONDecoder().raw_decode(q.stdout)[0]["replies"][0].get("vertices", []):
                pos[v["id"]] = [round(x, 3) for x in v["position"]]
        except (ValueError, KeyError, IndexError):
            pass
    print(f"failing {lc['failing']}/{lc['checked']}")
    for p in sorted(bad, key=lambda p: -p["rest"]["max_depth"]):
        s = p["rest"]["sample"][:3]
        print(f"  {p['inner']} under {p['outer']}: {p['rest']['vertices']} v, {1000 * p['rest']['max_depth']:.1f} mm  {[pos.get(v, v) for v in s]}")
    for rep in reps[len(wear) + 1:]:
        print("contact", json.dumps(rep)[:600])


if __name__ == "__main__":
    main()
