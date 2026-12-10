"""The eyewear shape gate: does the eyewear read as ballistic glasses, not a goggle slab?

Measures, on a dressed document (or the eyewear document):
- lens thickness: from each outer-face vertex of eyewear_lens along its inward
  normal to the lens's other face (median and 95th percentile);
- wrap: in plan view (x, z) the angle of the lens's middle row at its ends
  from the frontal plane, and how far the ends reach back from the centre;
- lens height: the largest y extent of a lens column;
- temple arm height: the y extent of each arm's cross-section (median over
  its length) and its thickness;
- nose pads: present (a part named nose_pads).

Pass bands (generic wrap ballistic eyewear): thickness 2 to 3 mm (p95 under
3.5 mm), wrap at the ends 55 degrees or more and the ends 40 mm or more behind
the centre, lens height 35 to 52 mm, arm height 3 to 5 mm, arm thickness 1.5
to 3 mm, nose pads present. Exit code 1 when a check fails.

On the round 4 eyewear (the slab the user called weird) it fails: no nose
pads, arms 6.9 mm tall, wrap 54 degrees at the ends.
"""
import argparse
import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import layer_gaps as L  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed or eyewear document (JSON)")
    a = ap.parse_args()
    ids, pos, index, faces, parts = L.load(a.document)
    rows = []

    def check(name, value, lo, hi, unit):
        ok = lo <= value <= hi
        rows.append(ok)
        print(f"{name:28s} {'ok  ' if ok else 'FAIL'} {value:7.1f} {unit}  (band {lo:g} to {hi:g})")

    cs, vs = L.part_faces(index, faces, parts, "eyewear_lens")
    lt = pos[L.tris(cs)]
    sel, n = L.vertex_normals(pos, cs, vs)
    p = pos[sel]
    c = np.array([0.0, p[:, 1].mean(), p[:, 2].min() - 0.05])
    outer = np.einsum("ij,ij->i", n, p - c) > 0  # the faces that look away from the head
    nn = np.where(outer[:, None], n, -n)
    h, _ = L.ray_hits(p + nn * -1e-5, -nn, lt, 0.02)
    t = h[outer & np.isfinite(h)] * 1000
    check("lens thickness median", float(np.median(t)), 2.0, 3.0, "mm")
    check("lens thickness p95", float(np.percentile(t, 95)), 0.0, 3.5, "mm")
    # plan view: the lens's outer vertices near its middle height
    q = p[outer]
    ym = 0.5 * (q[:, 1].min() + q[:, 1].max())
    band = q[np.abs(q[:, 1] - ym) < 0.006]
    band = band[np.argsort(band[:, 0])]
    end = band[-max(3, len(band) // 12):]
    if len(end) >= 2:
        d = end[-1] - end[0]
        wrap = float(np.degrees(np.arctan2(abs(d[2]), abs(d[0]))))
    else:
        wrap = 0.0
    check("wrap at the lens end", wrap, 55.0, 90.0, "deg")
    centre = band[np.argmin(np.abs(band[:, 0]))]
    check("lens end behind the centre", float((centre[2] - band[-1][2]) * 1000), 40.0, 200.0, "mm")
    # the tallest column
    xs = np.round(q[:, 0] / 0.004)
    hmax = max(float(np.ptp(q[xs == k][:, 1])) for k in np.unique(xs) if (xs == k).sum() > 1)
    check("lens height", hmax * 1000, 35.0, 52.0, "mm")
    for arm in ("temple_l", "temple_r"):
        if arm not in parts:
            rows.append(False)
            print(f"{arm:28s} FAIL missing")
            continue
        ap_ = pos[sorted({index[v] for v in L.tree(parts, arm)})]
        zs = np.round(ap_[:, 2] / 0.006)
        hs, ws = [], []
        for k in np.unique(zs):
            s = ap_[zs == k]
            if len(s) >= 4 and k * 0.006 > -0.005:
                hs.append(np.ptp(s[:, 1]))
                ws.append(np.ptp(s[:, 0]))
        check(f"{arm} height", float(np.median(hs)) * 1000, 3.0, 5.0, "mm")
        check(f"{arm} thickness", float(np.median(ws)) * 1000, 1.5, 3.0, "mm")
    has = "nose_pads" in parts
    rows.append(has)
    print(f"{'nose pads':28s} {'ok  ' if has else 'FAIL'} {'present' if has else 'missing'}")
    print(f"eyewear gate: {sum(rows)} of {len(rows)} checks pass")
    sys.exit(0 if all(rows) else 1)


if __name__ == "__main__":
    main()
