#!/usr/bin/env python3
"""Place a weapon document where the character's weapon socket holds it (rest pose).

Usage: python3 -I tools/character/soldier_a2/place_rifle.py WEAPON OUT [--weapon-socket x,y,z,rx,ry,rz] [--attachment SLOT]

WEAPON        the weapon document (JSON) with a grip_r socket
OUT           the placed copy (JSON): every vertex p goes to socket + R G^T (p - grip_r)
              (G: the grip_r socket's own turn, as held.rs places it), its bones,
              slots and sockets dropped, ready for import_document on the
              character's `weapon` bone (the same frame as genos_scene::attach)
--attachment  place the default option of the weapon's slot SLOT (a foregrip)
              instead: its origin on the weapon's socket of that name
"""
import argparse
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
from rig import euler_matrix  # noqa: E402

SOCKET = "-0.609728,0.940439,0.131846,27.458,31.422,-3.877"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("rifle")
    ap.add_argument("out")
    ap.add_argument("--weapon-socket", default=SOCKET)
    ap.add_argument("--attachment", default="")
    args = ap.parse_args()
    doc = json.load(open(args.rifle))
    n = [float(x) for x in args.weapon_socket.split(",")]
    pos, rot = np.array(n[:3]), euler_matrix(n[3:])
    grip_socket = next(s for s in doc["sockets"] if s["name"] == "grip_r")
    grip = np.array(grip_socket["position"], float)
    rot = rot @ euler_matrix(grip_socket.get("rotation", [0.0, 0.0, 0.0])).T
    shift = np.zeros(3)
    if args.attachment:
        slot = next(s for s in doc["mesh"]["slots"] if s["name"] == args.attachment)
        option = next(o for o in slot["options"] if o["name"] == slot["default"])
        shift = np.array(next(s["position"] for s in doc["sockets"] if s["name"] == args.attachment), float)
        doc = json.load(open(option["mesh"]["path"]))
    m = doc["mesh"]
    m["vertices"] = [[v[0], *(pos + rot @ (np.array(v[1:4]) + shift - grip)).round(6).tolist()] for v in m["vertices"]]
    m["bones"], m["weights"], m["slots"] = [], [], []
    for key in ("sockets", "skeleton", "anim", "clip_sets", "actions"):
        doc.pop(key, None)
    with open(args.out, "w") as fh:
        json.dump(doc, fh, separators=(",", ":"))
    print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
