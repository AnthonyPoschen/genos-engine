#!/usr/bin/env python3
"""Which hidden regions are exposed at rest, per slot option (the gate's
`exposed` column, split by region; crates/meshkernel/src/wear_checks.rs).

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_tops/exposed.py DOC.json [--wear slot=option ...] [--list N]

A hidden face is exposed when a ray from its centre along its normal meets
none of its option's drawn faces within 5 cm. Slot shapes of the worn
options are applied. Prints one line per region with exposed faces.
"""
import argparse
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from geom import Doc, Surface, load  # noqa: E402

REACH = 0.05


def worn(d, wear):
    out = []
    for s in d.m["slots"]:
        name = wear.get(s["name"], s.get("active") or s.get("default"))
        if name in (None, "none"):
            if name is None and not s.get("optional"):
                name = s["options"][0]["name"]
            else:
                if s.get("none"):
                    out.append((s["name"], dict(s["none"], name="none", parts=[])))
                continue
        o = next((o for o in s["options"] if o["name"] == name), None)
        if o:
            out.append((s["name"], o))
    return out


def shaped(d, opts):
    w = {}
    for _, o in opts:
        for k, v in (o.get("shapes") or {}).items():
            w[k] = min(1.0, w.get(k, 0) + v)
    pos = dict(d.pos)
    for c in d.m["correctives"]:
        if c.get("driver") == "slots" and w.get(c["name"], 0) > 0:
            for vid, dx, dy, dz in c["deltas"]:
                pos[vid] = pos[vid] + w[c["name"]] * np.array([dx, dy, dz])
    return pos


def report(d, wear, list_n=0):
    opts = worn(d, wear)
    d.pos = shaped(d, opts)
    hidden = set()
    for _, o in opts:
        for r in o.get("hides") or []:
            if r in d.parts:
                hidden |= set(d.part_faces(r))
    worn_faces = {f for _, o in opts for p in o.get("parts") or [] if p in d.parts for f in d.part_faces(p)}
    rows = []
    for slot, o in opts:
        if not o.get("hides") or not o.get("parts"):
            continue
        cover = [f for p in o["parts"] if p in d.parts for f in d.part_faces(p)]
        if not cover:
            continue
        S = Surface(d.tris(cover))
        for r in o["hides"]:
            if r not in d.parts:
                continue
            bad = []
            for f in d.part_faces(r):
                if f not in worn_faces:
                    continue
                P = np.array([d.pos[v] for v in d.faces[f]])
                n = np.zeros(3)
                for i in range(len(P)):
                    a, b = P[i], P[(i + 1) % len(P)]
                    n += np.array([(a[1] - b[1]) * (a[2] + b[2]), (a[2] - b[2]) * (a[0] + b[0]), (a[0] - b[0]) * (a[1] + b[1])])
                ln = np.linalg.norm(n)
                if ln == 0:
                    continue
                c = P.mean(0)
                if S.ray(c, n / ln, REACH) is None:
                    bad.append((f, c))
            if bad:
                rows.append((slot, o["name"], r, len(bad), [np.round(c, 3).tolist() for _, c in bad[:list_n]]))
    return rows


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--wear", nargs="*", default=[])
    ap.add_argument("--list", type=int, default=0)
    a = ap.parse_args()
    d = Doc(load(a.doc))
    wear = dict(w.split("=") for w in a.wear)
    rows = report(d, wear, a.list)
    total = 0
    for slot, opt, region, n, ex in rows:
        total += n
        print(f"{slot}={opt} {region}: {n}" + (f" e.g. {ex}" if ex else ""))
    print(f"exposed {total}")


if __name__ == "__main__":
    main()
