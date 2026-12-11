"""rig.py WEAPON DOC [--print]: give the mesh document DOC the weapon rig that
the mechanism file WEAPON (assets/weapons/<name>.weapon) describes: a bone per
role under `weapon` (head on the role's pivot, tail along its axis), each
role's parts bound rigidly to its bone (`lock_part_bone`), and the sockets of
the mechanism on their bones. Runs mesh_do on DOC (or prints the commands).

The sockets' places are measured on the game mesh (parts.py bounds) and
listed here per weapon; a socket that moves with a part sits on its bone.
"""
import json
import os
import subprocess
import sys

SOCKETS = {
    "m4_rifle": [
        # name, bone, position
        ("magazine", "magazine", None),  # keep the seat; ride on the magazine bone
        ("ejection_port", "weapon", [-0.0141, 0.049, 0.095]),
        ("charging_handle_grab", "charging_handle", [0.012, 0.0676, -0.073]),
        ("bolt_catch_button", "bolt_catch", [0.0175, 0.009, 0.05]),
        ("mag_release_button", "mag_release", [-0.0187, 0.0092, 0.0503]),
    ],
    # The AK: the charging handle is on the carrier's right (its grab turned
    # so +Y points out of the right side), the magazine catch under the receiver.
    "ak_rifle": [
        ("magazine", "magazine", None),
        ("ejection_port", "weapon", [-0.0155, 0.00275, 0.197]),
        ("charging_handle_grab", "bolt_carrier", [-0.03, 0.0175, 0.231], [0, 0, 90]),
        ("mag_release_button", "mag_release", [0, -0.066, 0.134]),
    ],
    "pistol": [
        ("magazine", "magazine", [0, -0.03, -0.045]),
        ("ejection_port", "weapon", [-0.008, 0.0185, 0.004]),
        ("slide_grab", "slide", [0, 0.004, -0.07]),
        ("bolt_catch_button", "bolt_catch", [0.0175, -0.0115, 0.016]),
        ("mag_release_button", "mag_release", [0.0183, -0.035, -0.022]),
    ],
}


def commands(weapon_path, doc_path):
    mech = json.load(open(weapon_path))
    doc = json.load(open(doc_path))
    name = os.path.splitext(os.path.basename(weapon_path))[0]
    bones = {b["name"] for b in doc["mesh"]["bones"]}
    parts = {p["name"] for p in doc["mesh"]["parts"]}
    cmds = []
    if "weapon" not in bones:
        cmds.append({"command": "add_bone", "name": "weapon", "position": [0, 0, 0], "tail": [0, 0, 0.1]})
    for r in mech["roles"]:
        bone = r.get("bone", r["role"])
        pivot = r.get("pivot", [0, 0, 0])
        ax = r["axis"]
        tail = [pivot[k] + 0.03 * ax[k] for k in range(3)]
        if bone in bones:
            cmds.append({"command": "move_bone", "name": bone, "position": pivot, "tail": tail})
        else:
            cmds.append({"command": "add_bone", "name": bone, "parent": "weapon", "position": pivot, "tail": tail})
        for p in r.get("parts", []):
            if p not in parts:
                raise SystemExit("%s: part %s is not in %s" % (r["role"], p, doc_path))
            cmds.append({"command": "lock_part_bone", "part": p, "bone": bone, "descendants": True})
    old = {s["name"]: s for s in doc.get("sockets", [])}
    for sock, bone, pos, *turn in SOCKETS[name]:
        if pos is None:
            pos = old[sock]["position"]
        c = {"command": "set_socket", "name": sock, "bone": bone, "position": pos}
        if turn:
            c["rotation"] = turn[0]
        elif sock in old and "rotation" in old[sock]:
            c["rotation"] = old[sock]["rotation"]
        cmds.append(c)
    # Sockets that had no bone (the pistol) ride on the weapon bone.
    for s in doc.get("sockets", []):
        if s["name"] not in {x[0] for x in SOCKETS[name]} and not s.get("bone"):
            c = {"command": "set_socket", "name": s["name"], "bone": "weapon", "position": s["position"]}
            if "rotation" in s:
                c["rotation"] = s["rotation"]
            cmds.append(c)
    return cmds


if __name__ == "__main__":
    weapon_path, doc_path = sys.argv[1], sys.argv[2]
    cmds = commands(weapon_path, doc_path)
    if "--print" in sys.argv:
        print(json.dumps(cmds, indent=1))
        sys.exit(0)
    here = os.path.dirname(os.path.abspath(__file__))
    mesh_do = os.path.join(here, "../../../../target/release/examples/mesh_do")
    key = json.load(open(doc_path)).get("key")
    subprocess.run([mesh_do, doc_path, json.dumps(cmds)], check=True, stdout=subprocess.DEVNULL)
    assert json.load(open(doc_path)).get("key") == key, "the save changed the key"
    print("rigged", doc_path, len(cmds), "commands")
