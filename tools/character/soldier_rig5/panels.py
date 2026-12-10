#!/usr/bin/env python3
"""The carrier's plate bags move with their plates (soldier rig round 5).

The front and back panels of the carrier (`carrier_front`, `carrier_back`:
the plate bag cloth round each plate) had up to 0.5 `spine` from bone heat
beside the plate on `chest` alone. In the production aim (chest 56 degrees
about the spine) the panel cloth beside the plate tore by 80 to 106 mm. A
plate bag is stiff: its vertices take the plate's weights (`chest` 1).

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_rig5/panels.py DOC.json [--parts carrier_front,carrier_back]
"""
import argparse
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, load, save  # noqa: E402

PLATE = {"carrier_front": "plate_front", "carrier_back": "plate_back"}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--parts", default="carrier_front,carrier_back")
    a = ap.parse_args()
    doc = load(a.doc)
    d = Doc(doc)
    for name in a.parts.split(","):
        plate = sorted(d.under(PLATE[name]))
        w = d.weights[plate[0]]
        n = 0
        for v in d.under(name):
            if d.weights.get(v) != w:
                d.weights[v] = [list(x) for x in w]
                n += 1
        print(f"{name}: {n} vertices take {PLATE[name]}'s weights {w}")
    doc["mesh"]["weights"] = [[v, d.weights[v]] for v in sorted(d.weights)]
    save(doc, a.doc)


if __name__ == "__main__":
    main()
