#!/usr/bin/env python3
"""Write the trouser seat corrective spec for hand_fix.py (soldier rig round 6).

In hip flexion and the crouch the back of the trousers stretches between the
pelvis rows and the thigh rows (2.5 times over 2 cm rows at 90 degrees). A
weight field cannot spread that: the outside of the bend is longer by about
the hip's radius times the angle. Trousers slide up over the seat instead.
This shape, driven by the thigh's flexion (about -x, full at TRIGGER),
moves the lower seat rows (the thigh-weighted ones under the buttock) up
towards the waist by LIFT (12 mm; 20 mm bared 36 more hidden faces in the
crouch), with a smooth falloff of RADIUS round them, so the stretch spreads
over the rows above. The right side is mirrored. Not in the asset: at 12 mm
the gate's worst pose got 12 more tear patches and 4 more exposed faces
(`run.sh --seat` adds it).

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_rig6/seat_spec.py DOC.json OUT_SPEC.json [--lift 0.012] [--radius 0.07]
then: python3 -I tools/character/soldier_s3b/hand_fix.py --clips POSE_CLIPS apply DOC.gmesh OUT_SPEC.json
"""
import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, load  # noqa: E402

TRIGGER = 90.0
FALLOFF = 60.0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("out")
    ap.add_argument("--lift", type=float, default=0.012)
    ap.add_argument("--back", type=float, default=0.0, help="also move the rows back (-z) by this much")
    ap.add_argument("--radius", type=float, default=0.07)
    ap.add_argument("--box", default="0.02,0.17,0.80,0.875,-0.2,-0.06", help="x0,x1,y0,y1,z0,z1 of the lower seat rows")
    a = ap.parse_args()
    d = Doc(load(a.doc))
    x0, x1, y0, y1, z0, z1 = (float(v) for v in a.box.split(","))
    own = d.parts["trousers"]
    ids = sorted(v for v in own if x0 <= d.pos[v][0] <= x1 and y0 <= d.pos[v][1] <= y1 and z0 <= d.pos[v][2] <= z1)
    spec = [{
        "name": "seat_flexion_l",
        "pose": "pose_hip_flexion_90",
        "mirror": True,
        "driver": {"bone": "thigh_l", "axis": [-1, 0, 0], "trigger_deg": TRIGGER, "falloff_deg": FALLOFF},
        "strokes": [{"select": [{"command": "select", "by": "ids", "vertices": ids}],
                     "delta": [0.0, a.lift, -a.back], "radius": a.radius, "falloff": "smooth"}],
    }]
    json.dump(spec, open(a.out, "w"), indent=1)
    print(f"seat spec: {len(ids)} trouser vertices, lift {a.lift * 1000:.0f} mm, radius {a.radius * 100:.0f} cm -> {a.out}")


if __name__ == "__main__":
    main()
