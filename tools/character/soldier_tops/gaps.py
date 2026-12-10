#!/usr/bin/env python3
"""Where gear stands off the layer under it: the inner-surface gap of the
gear's vertices by sub-part and height band (the contact check's p95, split).

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_tops/gaps.py DOC.json GEAR UNDER,UNDER,... [--wear slot=option ...] [--except P,...]

A vertex is judged when the under-surface is within 5 cm along its inward
normal. Prints p50/p95/max per child part and per 5 cm band, worst first.
"""
import argparse
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from exposed import shaped, worn  # noqa: E402
from geom import Doc, Surface, load  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("gear")
    ap.add_argument("under")
    ap.add_argument("--wear", nargs="*", default=[])
    ap.add_argument("--except", dest="exc", default="")
    a = ap.parse_args()
    d = Doc(load(a.doc))
    opts = worn(d, dict(w.split("=") for w in a.wear))
    d.pos = shaped(d, opts)
    hidden = set()
    gear_slots = {s for s, o in opts if a.gear in (o.get("parts") or [])}
    for s, o in opts:
        if s in gear_slots:
            continue
        for r in o.get("hides") or []:
            if r in d.parts:
                hidden |= set(d.part_faces(r))
    worn_parts = {p for _, o in opts for p in o.get("parts") or []}
    under = [u for u in a.under.split(",") if u in worn_parts or u == "body"]
    faces = [f for u in under for f in d.part_faces(u) if f not in hidden]
    S = Surface(d.tris(faces))
    skip = set()
    for p in a.exc.split(","):
        if p:
            skip |= d.under(p)
    gf = d.part_faces(a.gear)
    nrm = d.normals(gf)
    rows = []
    for v in sorted(d.under(a.gear) - skip):
        if v not in nrm:
            continue
        t = S.ray(d.pos[v], nrm[v], 0.05)  # an inner vertex faces the layer under it
        if t is None:
            continue
        owner = next((c for c in d.children.get(a.gear, []) if v in d.under(c)), a.gear)
        rows.append((owner, d.pos[v][1], t))
    by = {}
    for owner, y, t in rows:
        by.setdefault(owner, []).append(t)
        by.setdefault(f"y{round(y / 0.05) * 0.05:.2f}", []).append(t)
    allg = np.array([r[2] for r in rows])
    print(f"{a.gear} judged {len(rows)} p95 {1000 * np.percentile(allg, 95):.1f} mm")
    for k, ts in sorted(by.items(), key=lambda kv: -np.percentile(kv[1], 95)):
        ts = np.array(ts)
        print(f"  {k}: n {len(ts)} p50 {1000 * np.median(ts):.1f} p95 {1000 * np.percentile(ts, 95):.1f} max {1000 * ts.max():.1f}")


if __name__ == "__main__":
    main()
