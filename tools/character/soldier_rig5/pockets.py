#!/usr/bin/env python3
"""The rifle's shoulder pocket on the bare body and the tight tops (soldier
rig round 5).

The pocket socket on the body (top none), the T-shirt and the combat shirt
sat at x -0.150 m, at the front of the deltoid, 2 mm over the surface. With
no vest the carry and aim poses brought the arm's skin and sleeve over it, so
the gate found it 0.4 mm (and with a 4.5 mm offset 1.3 mm) inside a drawn
face. It now sits where the carrier's pocket sits (x -0.105 m, in the
hollow under the clavicle, where the butt goes), POCKET_OFFSET off the
surface. The carrier's and the blouse's pockets do not change.

Usage (from the repository root, after
`cargo build --release -p genos-meshkernel --example mesh_do`):
  python3 -I tools/character/soldier_rig5/pockets.py DOC.gmesh
"""
import json
import subprocess
import sys

MESH_DO = "target/release/examples/mesh_do"
POCKET_OFFSET = 0.003
AT = [-0.110, 1.432, 0.150]
TIGHT = {"tshirt": "tshirt", "combat_shirt": "combat_shirt"}


def main():
    doc = sys.argv[1]
    out = subprocess.run([MESH_DO, doc, '[{"command":"slots"}]', "--no-save", "--full"], capture_output=True, text=True, check=True).stdout
    slots = json.JSONDecoder().raw_decode(out)[0]["replies"][0]
    top = next(s for s in slots if s["name"] == "top")
    surface = {"near": AT, "offset": [0, 0, POCKET_OFFSET]}
    cmds = [{"command": "set_socket", "name": "shoulder_pocket_r", "bone": "clavicle_r", "surface": {**surface, "part": "body"}}]
    for o in top["options"]:
        if o["name"] in TIGHT:
            socks = [s for s in (o.get("sockets") or []) if s["name"] != "shoulder_pocket_r"]
            socks.append({"name": "shoulder_pocket_r", "bone": "clavicle_r", "surface": {**surface, "part": TIGHT[o["name"]]}})
            cmds.append({"command": "set_option_effects", "slot": "top", "option": o["name"], "sockets": socks})
    path = doc + ".pockets.json"
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([MESH_DO, doc, path], capture_output=True, text=True)
    hist = doc + ".history.json"
    for p in (path, hist):
        try:
            import os
            os.remove(p)
        except OSError:
            pass
    if r.returncode:
        sys.exit(r.stderr[-2000:])
    print(f"shoulder pocket at {AT}, {POCKET_OFFSET * 1000:.1f} mm off the body, {', '.join(TIGHT)}")


if __name__ == "__main__":
    main()
