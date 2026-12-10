#!/usr/bin/env python3
"""The rifle's shoulder pocket stands off the tight tops (soldier rig round 5).

The pocket socket on the body (top none), the T-shirt and the combat shirt
was 2 mm over the surface at rest. The animator skins a surface socket
linearly and the mesh skin is dual quaternion, so in some production poses
it went 0.4 mm inside the drawn surface (combat shirt, no vest). The pocket
now stands POCKET_OFFSET off those surfaces; the carrier's and the blouse's
pockets stay at 2 mm.

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_rig5/pockets.py DOC.json
"""
import json
import sys

POCKET_OFFSET = 0.0045
TIGHT = {"tshirt", "combat_shirt"}


def main():
    path = sys.argv[1]
    doc = json.load(open(path))
    changed = []
    for s in doc["sockets"]:
        if s["name"] == "shoulder_pocket_r" and s.get("surface"):
            s["surface"]["offset"][2] = POCKET_OFFSET
            changed.append("body")
    for slot in doc["mesh"]["slots"]:
        if slot["name"] != "top":
            continue
        for o in slot["options"]:
            for s in o.get("sockets") or []:
                if s["name"] == "shoulder_pocket_r" and o["name"] in TIGHT and s.get("surface"):
                    s["surface"]["offset"][2] = POCKET_OFFSET
                    changed.append(o["name"])
    json.dump(doc, open(path, "w"))
    print(f"shoulder pocket offset {POCKET_OFFSET * 1000:.1f} mm on {', '.join(changed)}")


if __name__ == "__main__":
    main()
