"""torso_profile.py BODY.json [--json]: is the torso's outline smooth, seen from the side and the front?

The S1 soldier's side view (2026-12-09) showed a jagged front profile: a point on
the pectoral, a dent under it, a step at the rib edge and lumps down the belly.
Widths and depths at landmark heights passed on it. This gate reads the outline
itself, between the sternal notch and the groin (y 0.90 to 1.42 m on a 1.78 m body):

  side front / side back: the torso's front-most (back-most) z at each 5 mm height,
    from the skin's edge crossings (arms, hands and legs are left out). The kink is
    the turn of the outline at a point less the mean turn 1 cm above and below, in
    degrees; a bump is a local extreme that stands 1.5 mm off the chord 3 cm wide.
  front midline: the same along the X = 0 profile (vertices on the midline).
  row band: the face-normal second difference across rows on the chest and belly
    (|x| < 0.12 m, front half, y 0.95 to 1.37 m: under the clavicles and the
    sternal notch), as the face band probe does on the head.
Limits: kink 12 deg on the outlines, row band 20 deg, no more than 3 bumps on the
front (the chest, the rib-cage curve and the lower belly can each read as one).
Prints the numbers and PASS or FAIL; exit code 0 on PASS.
"""
import json
import math
import sys

d = json.load(open(sys.argv[1]))["mesh"]
V = {v[0]: v[1:4] for v in d["vertices"]}
F = [f[1] for f in d["faces"]]
P = {p["name"]: set(p["vertices"]) for p in d["parts"]}
limb = set()
for n in P:
    if n.startswith(("arm_", "hand_", "leg_")):
        limb |= P[n]
Y0, Y1, STEP = 0.90, 1.42, 0.005


def crossings(y):
    pts = []
    for c in F:
        if all(v in limb for v in c):
            continue
        for i in range(len(c)):
            a, b = V[c[i]], V[c[(i + 1) % len(c)]]
            if (a[1] - y) * (b[1] - y) < 0:
                t = (y - a[1]) / (b[1] - a[1])
                pts.append([a[k] + t * (b[k] - a[k]) for k in range(3)])
    return pts


def kinks(prof, span):
    """prof: [(y, z)] evenly spaced; turn per point vs turns span samples away."""
    def turn(i):
        (y0, z0), (y1, z1), (y2, z2) = prof[i - 1], prof[i], prof[i + 1]
        a = math.atan2(z1 - z0, y1 - y0)
        b = math.atan2(z2 - z1, y2 - y1)
        return math.degrees(b - a)
    t = {i: turn(i) for i in range(1, len(prof) - 1)}
    worst, at = 0.0, None
    for i in range(1 + span, len(prof) - 1 - span):
        k = abs(t[i] - 0.5 * (t[i - span] + t[i + span]))
        if k > worst:
            worst, at = k, prof[i][0]
    return worst, at


def bumps(prof, sign, half=6, h=0.0015):
    """local extremes (max of sign*z) that stand h off the chord between +-half samples"""
    out = []
    for i in range(half, len(prof) - half):
        z = sign * prof[i][1]
        if all(z >= sign * prof[j][1] for j in range(i - 2, i + 3)):
            chord = 0.5 * (sign * prof[i - half][1] + sign * prof[i + half][1])
            if z - chord > h:
                out.append(round(prof[i][0], 3))
    return out


ys = [Y0 + i * STEP for i in range(int((Y1 - Y0) / STEP) + 1)]
front, back = [], []
for y in ys:
    pts = [p for p in crossings(y) if abs(p[0]) < 0.2]
    if pts:
        front.append((y, max(p[2] for p in pts)))
        back.append((y, min(p[2] for p in pts)))
mid = sorted(((p[1], p[2]) for v, p in V.items() if abs(p[0]) < 1e-5 and p[2] > 0 and Y0 <= p[1] <= Y1 and v not in limb))
# resample the midline at 5 mm
mid_r = []
for y in ys:
    for (ya, za), (yb, zb) in zip(mid, mid[1:]):
        if ya <= y <= yb and yb > ya:
            mid_r.append((y, za + (y - ya) / (yb - ya) * (zb - za)))
            break

# the row band on the chest and belly
quads = {i: c for i, c in enumerate(F) if len(c) == 4 and not any(v in limb for v in c)}


def normal(c):
    n = [0.0, 0.0, 0.0]
    for i in range(4):
        a, b = V[c[i]], V[c[(i + 1) % 4]]
        n[0] += (a[1] - b[1]) * (a[2] + b[2])
        n[1] += (a[2] - b[2]) * (a[0] + b[0])
        n[2] += (a[0] - b[0]) * (a[1] + b[1])
    l = math.sqrt(sum(x * x for x in n)) or 1.0
    return [x / l for x in n]


edge = {}
for i, c in quads.items():
    for k in range(4):
        a, b = c[k], c[(k + 1) % 4]
        edge.setdefault((min(a, b), max(a, b)), []).append(i)
band, band_at = 0.0, None
for i, c in quads.items():
    cen = [sum(V[v][k] for v in c) / 4 for k in range(3)]
    if not (abs(cen[0]) < 0.12 and cen[2] > 0.0 and 0.95 < cen[1] < 1.37):
        continue
    n = normal(c)
    for k in range(2):
        def other(k2):
            a, b = c[k2], c[(k2 + 1) % 4]
            return next((j for j in edge[(min(a, b), max(a, b))] if j != i), None)
        p, q = other(k), other(k + 2)
        if p is None or q is None:
            continue
        na, nb = normal(quads[p]), normal(quads[q])
        dd = math.degrees(math.sqrt(sum((na[j] - 2 * n[j] + nb[j]) ** 2 for j in range(3))))
        if dd > band:
            band, band_at = dd, [round(x, 3) for x in cen]

res = {
    "side_front_kink": kinks(front, 2),
    "side_back_kink": kinks(back, 2),
    "front_midline_kink": kinks(mid_r, 2),
    "side_front_bumps": bumps(front, 1),
    "side_back_bumps": bumps(back, -1),
    "row_band": (band, band_at),
}
ok = (res["side_front_kink"][0] < 12 and res["side_back_kink"][0] < 12 and res["front_midline_kink"][0] < 12
      and len(res["side_front_bumps"]) <= 3 and band < 20)
if "--json" in sys.argv:
    print(json.dumps(res))
else:
    for k, v in res.items():
        print(k, v)
    print("PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
