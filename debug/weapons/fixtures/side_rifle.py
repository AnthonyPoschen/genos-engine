#!/usr/bin/env python3
"""Write the side-handle rifle test fixture (weapons phase 3).

Usage (from the repository root):
  python3 -I debug/weapons/fixtures/side_rifle.py [--out DIR]

--out DIR  where the two files go (default: the repository's assets/test/);
           it writes DIR/meshes/test_side_rifle.json and
           DIR/weapons/test_side_rifle.weapon

The fixture is the test rifle (assets/test/meshes/test_rifle.json) with a
charging handle on its LEFT side, 10 cm forward of the M4's (a side handle,
as on a SCAR or an MP5), on its own `charging_handle` bone; a `bolt_catch`
bone with a button; and the magazine socket on a `magazine` bone. Its
`charging_handle_grab` socket is turned so its +Y points out of the left
side: the human clip `rack_handle`, authored on the M4's top handle, holds
the wrist at its offset in the grip socket's frame, so the same clip fits.
The proof of reuse (`held_weapon_gates.rs`) racks it and the M4.
"""

import argparse
import json
import os

KEY_MESH = "51de0a11e5f1c4e7"
KEY_WEAPON = "a7c3e9015b2d4f68"


def box(lo, hi):
    """Eight corners and six quads (outward), corner order as the test rifle's."""
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    v = [(x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0), (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)]
    f = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (2, 3, 7, 6), (1, 2, 6, 5), (0, 4, 7, 3)]
    return v, f


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", default="assets/test")
    args = ap.parse_args()
    doc = json.load(open("assets/test/meshes/test_rifle.json"))
    doc["key"] = KEY_MESH
    m = doc["mesh"]
    nv, nf = m["next_vertex"], m["next_face"]
    weights = list(m.get("weights") or [])
    parts = m["parts"]
    material = parts[0].get("material")

    def add_part(name, lo, hi, bone):
        nonlocal nv, nf
        verts, faces = box(lo, hi)
        ids = []
        for p in verts:
            m["vertices"].append([nv, round(p[0], 5), round(p[1], 5), round(p[2], 5)])
            weights.append([nv, [[bone, 1]]])
            ids.append(nv)
            nv += 1
        for q in faces:
            m["faces"].append([nf, [ids[i] for i in q]])
            nf += 1
        parts.append({"name": name, "parent": None, "vertices": ids, "relation": {"kind": "unique"}, "color": [0.15, 0.15, 0.16], "material": material})

    # The side handle: a stem out of the receiver's left wall and a knob, at rest forward.
    add_part("side_handle_stem", (0.022, 0.036, 0.11), (0.040, 0.046, 0.12), "charging_handle")
    add_part("side_handle_knob", (0.040, 0.032, 0.105), (0.052, 0.050, 0.125), "charging_handle")
    add_part("bolt_catch", (0.016, 0.004, 0.044), (0.020, 0.016, 0.056), "bolt_catch")
    m["next_vertex"], m["next_face"] = nv, nf
    m["weights"] = weights
    m["bones"] = [
        {"name": "weapon", "parent": None, "position": [0, -0.03, -0.03], "tail": [0, -0.03, 0.1], "dqs_blend": 1},
        {"name": "charging_handle", "parent": "weapon", "position": [0.031, 0.041, 0.115], "tail": [0.031, 0.041, 0.085], "dqs_blend": 1},
        {"name": "bolt_carrier", "parent": "weapon", "position": [0, 0.044, 0.06], "tail": [0, 0.044, 0.03], "dqs_blend": 1},
        {"name": "magazine", "parent": "weapon", "position": [0, 0.0129, 0.09], "tail": [0, -0.0171, 0.09], "dqs_blend": 1},
        {"name": "bolt_catch", "parent": "weapon", "position": [0.017, 0.0255, 0.0519], "tail": [0.047, 0.0255, 0.0519], "dqs_blend": 1},
    ]
    socks = [s for s in doc["sockets"] if s["name"] != "magazine"]
    socks += [
        {"name": "magazine", "bone": "magazine", "position": [0, 0.0129, 0.09]},
        {"name": "ejection_port", "bone": "weapon", "position": [-0.0141, 0.049, 0.095]},
        # The knob's middle; +Y out of the left side (the M4's top handle's +Y is up).
        {"name": "charging_handle_grab", "bone": "charging_handle", "position": [0.046, 0.041, 0.115], "rotation": [0, 0, -90]},
        {"name": "bolt_catch_button", "bone": "bolt_catch", "position": [0.0175, 0.009, 0.05]},
    ]
    doc["sockets"] = socks
    os.makedirs(os.path.join(args.out, "meshes"), exist_ok=True)
    os.makedirs(os.path.join(args.out, "weapons"), exist_ok=True)
    mesh_path = os.path.join(args.out, "meshes", "test_side_rifle.json")
    with open(mesh_path, "w") as fh:
        json.dump(doc, fh, separators=(",", ":"))
    weapon = {
        "format": "genos-weapon", "version": 1, "key": KEY_WEAPON, "name": "test side-handle rifle",
        "mesh": {"path": "assets/test/meshes/test_side_rifle.json", "key": KEY_MESH},
        "tick_hz": 240, "park": [0, 0, -0.1], "capacity": 30, "cycles": "bolt_carrier", "pulls": "charging_handle", "lock_value": 0.064,
        "roles": [
            {"role": "charging_handle", "parts": ["side_handle_stem", "side_handle_knob"], "motion": "slide", "axis": [0, 0, -1], "pivot": [0.031, 0.041, 0.115], "travel": [0, 0.08]},
            {"role": "bolt_carrier", "parts": [], "motion": "slide", "axis": [0, 0, -1], "pivot": [0, 0.044, 0.06], "travel": [0, 0.08],
             "follows": {"role": "charging_handle", "map": [[0, 0], [0.08, 0.08]]}},
            {"role": "magazine", "parts": [], "motion": "slide", "axis": [0, -1, 0], "pivot": [0, 0.0129, 0.09], "travel": [0, 0.15]},
            {"role": "bolt_catch", "parts": ["bolt_catch"], "motion": "turn", "axis": [1, 0, 0], "pivot": [0.017, 0.0255, 0.0519], "travel": [-8, 0], "rest": 0},
        ],
        "detents": [{"name": "safe", "value": 0, "safe": True}, {"name": "semi", "value": 90}],
        "cycle": {"seconds": 0.065, "rate_rpm": 800, "back": 0.4, "dwell": 0.48, "eject_at": 0.3},
        "durations": {"rack": 0.45, "mag_out": 0.35, "mag_in": 0.3, "release": 0.12},
        "ejection": {"socket": "ejection_port", "direction": [-0.9, 0.3, -0.3], "spread_deg": 10, "speed": [3.0, 5.0], "spin": [30, 80], "restitution": 0.35, "lifetime": 2.0, "length": 0.045, "radius": 0.0048},
        "sockets": {"muzzle": "muzzle", "ejection_port": "ejection_port", "mag_well": "magazine", "charging_handle_grab": "charging_handle_grab", "bolt_catch_button": "bolt_catch_button"},
        "actions": ["fire", "mag_out", "mag_in", "rack", "bolt_catch_release"],
        "hands": {
            "clips": {"rack": "rack_handle", "release": "bolt_catch_press", "mag_tactical": "mag_change_tactical", "mag_empty": "mag_change_empty"},
            "grips": {"handle": "charging_handle_grab", "release": "bolt_catch_button", "magazine": "magazine"},
        },
    }
    weapon_path = os.path.join(args.out, "weapons", "test_side_rifle.weapon")
    with open(weapon_path, "w") as fh:
        json.dump(weapon, fh, indent=1)
        fh.write("\n")
    print("wrote", mesh_path, weapon_path)


if __name__ == "__main__":
    main()
