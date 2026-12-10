"""design.py: write the base_head cage (crates/meshkernel/src/templates/head_cage.json).

The cage is the +X half of the head template's control points, in metres: +Y up, +Z
forward, X = 0 the midline, the neck ring at Y = 0. Every number below comes from a
surface target in assets/source/head/MEASUREMENTS.md (adult male, ANSUR II and Farkas
norms, and the primary photographs of assets/source/head/CREDITS.md). Cage points on a
convex form sit a little outside their surface target, because the subdivision pulls
them in; `face_measure` (crates/meshkernel/examples/face_measure.rs) reads the surface
and says which targets still miss.

Surface targets (metres), the head's midline profile:
  vertex   y 0.250            tragion  y 0.118, z -0.013  (vertex - tragion 132 mm)
  g        y 0.155, z 0.104   n        y 0.139, z 0.096   (sellion 8 mm behind g)
  prn      y 0.097, z 0.113   sn       y 0.086, z 0.093   (tip protrusion 20 mm)
  ls       y 0.073, z 0.098   sto      y 0.064, z 0.092   li y 0.056, z 0.097
  sm       y 0.043, z 0.088   pg       y 0.030, z 0.092   gn y 0.018, z 0.084
  (n - gn 122 mm, n - sto 75 mm, n - sn 53 mm, sn - sto 22 mm)
The eye: eyeball centre (0.032, 0.134, 0.072), radius 12 mm, cornea apex z 0.084
(13 mm behind the sellion, 20 mm behind the glabella); en x 0.0175, ex x 0.0455.

Usage: python3 -I design.py OUT.json
"""
import json
import math
import sys

# ---- the grid: rows r = 1..14, columns c = 0..7 ---------------------------------
# c: 0 front midline, 1 beside the nose, 2 mid eye, 3 lateral orbit, 4 temple,
#    5 side (ear front), 6 back side, 7 back midline.
# Rows run like lines of latitude: low on the face, high at the back.
NECK_R1 = [
    [0.0, 0.003, 0.047],        # under the chin, above the cervical point
    [0.025, 0.004, 0.041],
    [0.043, 0.009, 0.022],
    [0.052, 0.013, -0.003],
    [0.053, 0.017, -0.025],
    [0.045, 0.020, -0.046],
    [0.026, 0.022, -0.064],
    [0.0, 0.024, -0.070],
]
GRID = {
    # r = 2: under the jaw (submental and submandibular), the nape
    2: [[0.0, 0.006, 0.060], [0.021, 0.008, 0.056], [0.040, 0.015, 0.036], [0.050, 0.026, 0.008],
        [0.054, 0.037, -0.016], [0.050, 0.046, -0.036], [0.034, 0.050, -0.060], [0.0, 0.052, -0.071]],
    # r = 3: the jaw's lower border (mandible), menton at the front, gonion at c4
    3: [[0.0, 0.010, 0.081], [0.021, 0.014, 0.077], [0.039, 0.023, 0.060], [0.054, 0.037, 0.026],
        [0.061, 0.051, -0.002], [0.060, 0.068, -0.019], [0.048, 0.072, -0.058], [0.0, 0.074, -0.077]],
    # r = 4: the chin front (pogonion) and the masseter over the ramus
    4: [[0.0, 0.034, 0.100], [0.021, 0.028, 0.090], [0.035, 0.035, 0.077], [0.057, 0.052, 0.035],
        [0.064, 0.065, 0.011], [0.067, 0.082, -0.012], [0.056, 0.089, -0.063], [0.0, 0.092, -0.086]],
    # r = 5: the mentolabial sulcus (bottom of the mouth window), the buccal cheek
    5: [[0.0, 0.047, 0.0915], [0.020, 0.044, 0.084], [0.036, 0.050, 0.074], [0.059, 0.068, 0.037],
        [0.067, 0.079, 0.016], [0.070, 0.094, -0.010], [0.062, 0.105, -0.065], [0.0, 0.111, -0.095]],
    # r = 6: the mouth line (c0, c1 are inside the mouth window), the cheek, the ear lobe
    6: [[0.0, 0.064, 0.090], [0.016, 0.064, 0.086], [0.040, 0.066, 0.075], [0.061, 0.084, 0.045],
        [0.070, 0.093, 0.021], [0.073, 0.100, -0.004], [0.068, 0.118, -0.059], [0.0, 0.132, -0.103]],
    # r = 7: the nose base (subnasale), the alar-facial groove (c1), the nasolabial top
    7: [[0.0, 0.0845, 0.0980], [0.0195, 0.089, 0.085], [0.040, 0.088, 0.085], [0.063, 0.100, 0.061],
        [0.0670, 0.107, 0.027], [0.075, 0.118, -0.003], [0.071, 0.136, -0.059], [0.0, 0.153, -0.106]],
    # r = 8: the nose tip, the supra-alar crease, the malar prominence, the zygomatic arch
    8: [[0.0, 0.096, 0.124], [0.017, 0.101, 0.092], [0.041, 0.106, 0.088], [0.062, 0.113, 0.071],
        [0.0670, 0.121, 0.032], [0.076, 0.139, 0.001], [0.072, 0.158, -0.058], [0.0, 0.174, -0.104]],
    # r = 9: the dorsum, the infraorbital rim (bottom of the eye window), the temple's lower edge
    9: [[0.0, 0.120, 0.1085], [0.011, 0.121, 0.098], [0.032, 0.120, 0.084], [0.058, 0.125, 0.069],
        [0.067, 0.136, 0.036], [0.0760, 0.151, 0.008], [0.072, 0.179, -0.055], [0.0, 0.194, -0.098]],
    # r = 10: the sellion, the nose's side wall at the medial canthus, the lateral orbital rim, the temple hollow
    10: [[0.0, 0.139, 0.0925], [0.012, 0.137, 0.088], [0.032, 0.134, 0.090], [0.0585, 0.137, 0.068],
         [0.054, 0.149, 0.044], [0.0770, 0.164, 0.014], [0.071, 0.198, -0.050], [0.0, 0.213, -0.088]],
    # r = 11: the glabella and the brow ridge (top of the eye window)
    11: [[0.0, 0.155, 0.1085], [0.016, 0.155, 0.106], [0.034, 0.154, 0.101], [0.057, 0.152, 0.080],
         [0.059, 0.165, 0.050], [0.0770, 0.180, 0.020], [0.068, 0.215, -0.044], [0.0, 0.228, -0.076]],
    # r = 12: the forehead and the frontal eminences
    12: [[0.0, 0.183, 0.102], [0.022, 0.183, 0.100], [0.046, 0.184, 0.091], [0.067, 0.187, 0.063],
         [0.0730, 0.195, 0.039], [0.0735, 0.204, 0.014], [0.062, 0.229, -0.039], [0.0, 0.240, -0.062]],
    # r = 13: the hairline and the parietal dome
    13: [[0.0, 0.210, 0.089], [0.024, 0.210, 0.086], [0.048, 0.212, 0.073], [0.065, 0.216, 0.045],
         [0.070, 0.2205, 0.024], [0.068, 0.225, 0.004], [0.052, 0.238, -0.034], [0.0, 0.247, -0.049]],
    # r = 14: the crown's ring
    14: [[0.0, 0.234, 0.062], [0.024, 0.234, 0.058], [0.043, 0.237, 0.041], [0.053, 0.242, 0.014],
         [0.0542, 0.244, -0.0017], [0.050, 0.246, -0.016], [0.034, 0.248, -0.034], [0.0, 0.250, -0.034]],
}
CROWN = [[0.0, 0.246, 0.037], [0.0, 0.253, 0.014], [0.0, 0.255, -0.006], [0.0, 0.254, -0.022]]

# ---- the eye ---------------------------------------------------------------------
BALL_C = [0.032, 0.134, 0.0715]
BALL_R = 0.012
# The lid margin (the opening) in the window's order: 0 bottom-inner, 1 bottom-mid,
# 2 bottom-outer, 3 lateral canthus, 4 top-outer, 5 top-mid, 6 top-inner, 7 medial canthus.
MARGIN_XY = [[0.0235, 0.1300], [0.0335, 0.1286], [0.0412, 0.1305], [0.0458, 0.1356],
             [0.0405, 0.1386], [0.0305, 0.1392], [0.0220, 0.1372], [0.0155, 0.1326]]


def on_ball(x, y, lift):
    """z of the eyeball's front at (x, y), plus `lift`; past the ball's edge, its rim."""
    dx, dy = x - BALL_C[0], y - BALL_C[1]
    h = BALL_R * BALL_R - dx * dx - dy * dy
    return BALL_C[2] + math.sqrt(max(h, 0.0)) + lift


def eye_rings():
    cx = sum(p[0] for p in MARGIN_XY) / 8
    cy = sum(p[1] for p in MARGIN_XY) / 8
    margin = []
    for k, (x, y) in enumerate(MARGIN_XY):
        z = on_ball(x, y, 0.0013)
        if k == 3:
            z = 0.0705   # the lateral canthus sits back at the ball's edge
        if k == 7:
            z = 0.0775   # the medial canthus, by the caruncle
        margin.append([x, y, z])

    def out(p, d_xy, lift, drop=0.004):
        # away from the opening's centre in x-y by d_xy, and lifted off the ball; at
        # most `drop` behind the margin (past the ball's edge it falls to the rim)
        dx, dy = p[0] - cx, p[1] - cy
        n = math.hypot(dx, dy) or 1.0
        x, y = p[0] + d_xy * dx / n, p[1] + d_xy * dy / n
        return [x, y, max(on_ball(x, y, lift), p[2] - drop)]

    front = [out(p, 0.0008, 0.0027 if k in (3, 4, 5, 6, 7) else 0.0024) for k, p in enumerate(margin)]
    # the lid fold: the upper lid over the ball (4 mm above the margin), the lower lid (3 mm below)
    fold = []
    for k, p in enumerate(margin):
        up = k in (4, 5, 6)
        down = k in (0, 1, 2)
        d = 0.0042 if up else (0.0032 if down else 0.0030)
        # the lower lid keeps off the ball at its inner corner too (a 4 mm drop there
        # took the subdivided lid 0.8 mm into the eyeball)
        fold.append(out(p, d, 0.0036 if up else 0.0024, 0.004 if not down else 0.0015))
    # the canthi: the lid front sits just in front of the margin there too
    front[3][2] = margin[3][2] + 0.0008
    front[7] = [0.0148, 0.1326, margin[7][2] + 0.0008]
    fold[3][2] = 0.0715
    fold[7] = [0.0142, 0.1328, 0.0790]
    # the crease ring: the upper lid crease 8 mm above the margin, in the sulcus under the
    # brow; the lower lid's cheek edge 5 mm below
    crease = []
    for k, p in enumerate(margin):
        up = k in (4, 5, 6)
        d = 0.0078 if up else 0.0055
        q = out(p, d, 0.0)
        z = q[2] + (0.0020 if up else 0.0028)
        crease.append([q[0], q[1], z])
    crease[3] = [0.0520, 0.1362, 0.0680]
    crease[7] = [0.0135, 0.1330, 0.0800]
    crease[5][2] = 0.0845
    crease[4][2] = 0.0815
    crease[6][2] = 0.0835
    # the tuck: 4 mm behind the margin and 2.5 mm in toward the opening's centre, inside the ball
    tuck = []
    for p in margin:
        x, y = p[0] + 0.25 * (cx - p[0]), p[1] + 0.25 * (cy - p[1])
        tuck.append([x, y, p[2] - 0.0045])
    cap = [cx, cy, BALL_C[2] - 0.004]
    return crease, fold, front, margin, tuck, cap


# ---- the mouth -------------------------------------------------------------------
# 7-point chains: 0 midline below, 1 lower side, 2 lower corner, 3 the corner, 4 upper
# corner, 5 upper side (philtral column), 6 midline above (philtral groove).
MOUTH = [
    # r1: the skin round the lips: under the lower lip, the modiolus, the philtrum
    [[0.0, 0.0495, 0.0920], [0.0125, 0.0500, 0.0890], [0.0260, 0.0565, 0.0805], [0.0320, 0.0640, 0.0778],
     [0.0265, 0.0740, 0.0830], [0.0045, 0.0790, 0.1050], [0.0, 0.0790, 0.0985]],
    # r2: the vermilion border: lower border, the corner (ch), the cupid's bow peak at idx 5
    [[0.0, 0.0535, 0.0975], [0.0120, 0.0540, 0.0945], [0.0215, 0.0595, 0.0860], [0.0268, 0.0640, 0.0790],
     [0.0205, 0.0690, 0.0870], [0.0058, 0.0738, 0.1015], [0.0, 0.0728, 0.1008]],
    # r3: the lips' roll
    [[0.0, 0.0570, 0.0990], [0.0110, 0.0575, 0.0955], [0.0195, 0.0615, 0.0870], [0.0248, 0.0640, 0.0795],
     [0.0185, 0.0668, 0.0880], [0.0085, 0.0690, 0.0965], [0.0, 0.0692, 0.0980]],
    # r4: the parting line
    [[0.0, 0.0628, 0.0965], [0.0100, 0.0630, 0.0935], [0.0172, 0.0636, 0.0858], [0.0232, 0.0640, 0.0790],
     [0.0172, 0.0644, 0.0860], [0.0100, 0.0650, 0.0950], [0.0, 0.0652, 0.0980]],
]
MOUTH_M = [[0.0, 0.0640, 0.0945], [0.0120, 0.0640, 0.0905]]

# ---- the nose base: the nostril (rim round the opening, cavity inside it), facing down
NOSE_RIM = [[0.0030, 0.0840, 0.1095], [0.0145, 0.0895, 0.0915], [0.0158, 0.0930, 0.1010], [0.0040, 0.0885, 0.1175]]
NOSE_CAV = [[0.0060, 0.0925, 0.1060], [0.0112, 0.0940, 0.0945], [0.0118, 0.0958, 0.1005], [0.0062, 0.0962, 0.1050]]

# ---- the ear ---------------------------------------------------------------------
# The ear is built from the traced side view of a real ear (assets/source/head/
# ear_lateral.csv: the outline, the concha rim, the antihelix and crura crest lines, the
# helix crus, and Gray's fig. 904 landmarks), scaled to the ANSUR II ear length and leaned
# back. It is laid out in the ear's own upright frame (U forward, V up, millimetres; lift =
# millimetres off the skull's side) and then placed on the head.
#
# Topology (the cage; one subdivision makes the template): 24 spokes run from the cavum
# out to the outline. Loops cross them: on the back of the ear the attachment (12, on the
# skull behind the concha), the back of the concha wall (B1), the back of the scapha (B2)
# and the back of the helix (H0); round the rim the helix edge (H1), crest (H2) and inner
# lip (H3); on the front five loops over the scapha, antihelix and fossa (O1-O5), the
# concha rim (C0), three loops down the concha wall (C1-C3), the floor (12) and its centre.
# The outer loops follow the helix, the middle ones the antihelix, the inner ones the
# concha. The relief (helix crus, crura, tragus, antitragus) is set per vertex.
EAR_LENGTH = 65.5          # mm, ANSUR II 64.4 +-4.5
EAR_LEAN = 15.0            # degrees, the top behind the bottom
EAR_WIDEN = 1.07           # the traced ear is narrow (breadth 0.50 of its length); ANSUR II 0.56
TRAGUS_AT = (0.1165, -0.0150)   # (y, z) of the tragus crest, in front of the tragion
SKULL = (0.0745, 0.08, -0.03)   # the skull's side under the ear: x = a + b (z - c)
N_SPOKES = 24
EDGE_LIFT = 0.5            # the attached front edge (mm off the skull line): level with the cheek, no groove round the root
# the front seam (the cheek runs into the tragus, the incisura and the crus root as one surface)
SEAM_FREE = 1.0            # a spoke with free weight w takes (1 - w / SEAM_FREE) of the seam layout
SEAM_BLUR = 2.0            # mm (gaussian sigma): the cheek and the front relief blur together over this
SEAM_GRADE = 0.75          # the edge loops' spacing across the band: (i / 6) ** SEAM_GRADE (below 1: wide at the cheek)
SEAM_OUT = 3.0             # mm: the attachment loop lies this far out on the cheek (its 12-to-24 pentagons
                           # and the 3-valent vertices after them stay out of the curved seam)
SEAM_SKIN = (5.0, 2.0)     # mm from the attachment toward the hole: the two skin rows in front of the ear
CRUS_ROOT = (1.0, 4.0)     # mm: the crus rises from the edge's height over [1] mm, from [0] mm in front of its traced root
SEAM_ATTACH = 0.45         # the attachment (and its skin rows) keeps its free place where the free weight is this or
                           # more, and fades to the seam place below it (linear, it lay inside the ring B1 at the
                           # helix root and folded the faces there 174 deg, issue #567)
SKIN_TURN_MAX = 75.0       # degrees: the skin rows leave the attachment at most this far off the ring's outward normal
HOLE_PULL = 0.3            # how far each attachment spoke turns toward its head-grid hole vertex
# the rim's height off the skull (mm) and its strength (1: a rolled helix; 0: none),
# by the outline point's direction round the ear centre (0 forward, 90 up, 180 back)
RIM = [(0, 1.0, 0.0), (35, 2.0, 0.0), (60, 6.5, 0.5), (85, 12.5, 1.0), (130, 16.5, 1.0),
       (175, 20.5, 1.0), (215, 19.5, 1.0), (240, 13.5, 0.4), (262, 10.0, 0.0), (285, 6.0, 0.0),
       (315, 1.5, 0.0), (360, 1.0, 0.0)]
# how free the ear stands at that direction (0: the attached front edge; 1: free)
FREE = [(0, 0.0), (25, 0.0), (50, 0.5), (75, 1.0), (245, 1.0), (275, 0.5), (305, 0.0), (360, 0.0)]


def _table(tab, deg, col):
    deg %= 360.0
    for (a0, *r0), (a1, *r1) in zip(tab, tab[1:]):
        if a0 <= deg <= a1:
            t = (deg - a0) / (a1 - a0)
            return r0[col] + t * (r1[col] - r0[col])
    return tab[0][1 + col]


def _ear_reference():
    import csv
    import os
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "assets", "source", "head", "ear_lateral.csv")
    rows = [r for r in csv.reader(line for line in open(path) if not line.startswith("#"))][1:]
    pt = lambda r: (float(r[2]), -float(r[3]))   # photo x forward, y down -> (forward, up)
    out = {"outline": [], "concha": [], "marks": {}, "lines": {}}
    for r in rows:
        if r[0] in ("outline", "concha"):
            out[r[0]].append(pt(r))
        elif r[0] == "mark":
            out["marks"][r[1]] = pt(r)
        elif r[0] == "line":
            out["lines"].setdefault(r[1], []).append(pt(r))
    # the ear's frame: the outline's area centroid and long axis, its length scaled to EAR_LENGTH
    import numpy as np
    o = np.array(out["outline"])
    xs = np.linspace(o[:, 0].min(), o[:, 0].max(), 120)
    ys = np.linspace(o[:, 1].min(), o[:, 1].max(), 200)
    from matplotlib.path import Path
    g = np.stack(np.meshgrid(xs, ys), -1).reshape(-1, 2)
    fill = g[Path(o).contains_points(g)]
    c = fill.mean(0)
    w, v = np.linalg.eigh(np.cov((fill - c).T))
    up = v[:, np.argmax(w)]
    up = up if up[1] > 0 else -up
    fwd = np.array([up[1], -up[0]])
    fwd = fwd if fwd[0] > 0 else -fwd
    proj = lambda p: np.stack([(np.asarray(p) - c) @ fwd, (np.asarray(p) - c) @ up], -1)
    length = np.ptp(proj(o)[:, 1])
    k = EAR_LENGTH / length * np.array([EAR_WIDEN, 1.0])
    return {
        "outline": proj(o) * k,
        "concha": proj(out["concha"]) * k,
        "marks": {n: proj(p) * k for n, p in out["marks"].items()},
        "lines": {n: proj(p) * k for n, p in out["lines"].items()},
    }


def _seg_dist(p, line):
    import numpy as np
    best = 1e9
    for a, b in zip(line[:-1], line[1:]):
        d = b - a
        t = min(max(float(np.dot(p - a, d) / np.dot(d, d)), 0.0), 1.0)
        best = min(best, float(np.linalg.norm(a + t * d - p)))
    return best


def _ray_poly(p0, d, poly):
    """Smallest t > 0 with p0 + t d on the closed polygon."""
    import numpy as np
    best = None
    for a, b in zip(poly, np.roll(poly, -1, 0)):
        m = np.array([[d[0], a[0] - b[0]], [d[1], a[1] - b[1]]])
        if abs(np.linalg.det(m)) < 1e-12:
            continue
        t, s = np.linalg.solve(m, a - p0)
        if t > 1e-9 and -1e-9 <= s <= 1 + 1e-9 and (best is None or t < best):
            best = t
    return best


def ear_cage():
    import numpy as np
    ref = _ear_reference()
    outline, concha, marks, lines = ref["outline"], ref["concha"], ref["marks"], ref["lines"]
    # the spokes' centre: between the middle of the concha and the canal's mouth (the pole
    # sits deep in the cavum, under the crus, not on it)
    p0 = 0.5 * (concha.mean(0) + marks["cavum"] + np.array([1.5, -1.0]))
    rimline = lines["antihelix"]

    # the spokes: 24 outline points, clockwise from the lobe front (the head grid's ear
    # hole runs lobe front, lobe back, back, top back, top front, tragus), closer together
    # round the top and the back where the crura and the scapha are
    dense = []
    for a, b in zip(outline, np.roll(outline, -1, 0)):
        for t in np.linspace(0, 1, 40, endpoint=False):
            dense.append(a + t * (b - a))
    dense = np.array(dense)
    ang = np.degrees(np.arctan2(dense[:, 1], dense[:, 0])) % 360
    seg = np.linalg.norm(np.roll(dense, -1, 0) - dense, axis=1)
    weight = np.array([1.35 if 55 <= x <= 215 else (0.8 if (x > 300 or x < 35) else 1.0) for x in ang])
    # the outline was traced anticlockwise in (forward, up) from the top: turn it clockwise
    dense, seg, weight, ang = dense[::-1], np.roll(seg[::-1], -1), weight[::-1], ang[::-1]
    start = int(np.argmin([abs(((x - 300.0) + 180) % 360 - 180) for x in ang]))   # the lobe front
    dense, seg, weight, ang = (np.roll(v, -start, 0) for v in (dense, seg, weight, ang))
    cum = np.concatenate([[0], np.cumsum(seg * weight)])[:-1]
    picks = [int(np.argmin(abs(cum - cum[-1] * k / N_SPOKES))) for k in range(N_SPOKES)]
    # place: lean back, the tragus crest at TRAGUS_AT, lift off the skull's side
    tl = math.radians(EAR_LEAN)
    rot = lambda p: (p[0] * math.cos(tl) - p[1] * math.sin(tl), p[0] * math.sin(tl) + p[1] * math.cos(tl))
    unrot = lambda q: np.array([q[0] * math.cos(tl) + q[1] * math.sin(tl), -q[0] * math.sin(tl) + q[1] * math.cos(tl)])
    tu, tv = rot(marks["tragus"])
    y0, z0 = TRAGUS_AT[0] - tv / 1000.0, TRAGUS_AT[1] - tu / 1000.0
    # Each even spoke (an attachment vertex) points about where its head-grid hole vertex
    # lies, so the skin rings between the hole and the ear do not twist: the direction is
    # the mean of the hole vertex's direction and the arc-length pick's, round p0.
    g = lambda r, c: GRID[r][c]
    root = [g(6, 5), g(6, 6), g(7, 6), g(8, 6), g(8, 5), g(7, 5)]
    hole = []
    for i in range(12):
        a_, b_ = root[i // 2], root[(i // 2 + 1) % 6]
        h = a_ if i % 2 == 0 else [0.5 * (a_[n] + b_[n]) for n in range(3)]
        hole.append(unrot(((h[2] - z0) * 1000.0, (h[1] - y0) * 1000.0)))
    hole_lift = []
    for i in range(12):
        a_, b_ = root[i // 2], root[(i // 2 + 1) % 6]
        h = a_ if i % 2 == 0 else [0.5 * (a_[n] + b_[n]) for n in range(3)]
        hole_lift.append((h[0] - (SKULL[0] + SKULL[1] * (h[2] - SKULL[2]))) * 1000.0)
    hole_dir = []
    for k in range(N_SPOKES):
        if k % 2 == 0:
            hole_dir.append((hole[k // 2], hole_lift[k // 2]))
        else:
            i, j = k // 2, (k // 2 + 1) % 12
            hole_dir.append((0.5 * (hole[i] + hole[j]), 0.5 * (hole_lift[i] + hole_lift[j])))
    circ = lambda a_, b_, t: a_ + t * ((b_ - a_ + math.pi) % (2 * math.pi) - math.pi)
    pick_ang = [math.atan2(*(dense[picks[2 * i]] - p0)[::-1]) for i in range(12)]
    hole_ang = [math.atan2(*(hole[i] - p0)[::-1]) for i in range(12)]
    even = [circ(pick_ang[i], hole_ang[i], HOLE_PULL) for i in range(12)]
    angles = []
    for i in range(12):
        angles += [even[i], circ(even[i], even[(i + 1) % 12], 0.5)]
    spokes = np.array([p0 + _ray_poly(p0, np.array([math.cos(t), math.sin(t)]), outline) * np.array([math.cos(t), math.sin(t)]) for t in angles])
    deg = np.degrees(np.arctan2(spokes[:, 1], spokes[:, 0])) % 360

    def outer_lift(p):
        """The front surface outside the concha: helix-level base, less the scapha, plus ridges."""
        a = math.degrees(math.atan2(p[1], p[0])) % 360
        rim, strength = _table(RIM, a, 0), _table(RIM, a, 1)
        h = rim - 3.5 * strength
        g = lambda d, s: math.exp(-0.5 * (d / s) ** 2)
        h += 3.0 * g(_seg_dist(p, rimline), 1.8)
        h += 1.0 * g(_seg_dist(p, rimline[-3:]), 1.6)   # the superior crus stands clear of the fossa
        h += 3.0 * g(_seg_dist(p, lines["inferior_crus"]), 1.6)
        h += 3.0 * g(np.linalg.norm(p - marks["antitragus"]), 2.6)
        h += 5.0 * g(np.linalg.norm(p - marks["tragus"]), 2.3)
        h -= 2.5 * g(np.linalg.norm(p - marks["incisura_anterior"]), 2.5)   # between tragus and crus root
        h -= 2.0 * g(np.linalg.norm(p - marks["intertragic_notch"]), 2.0)
        h -= 2.5 * g(np.linalg.norm(p - marks["fossa"]), 3.0)
        h += 2.5 * g(np.linalg.norm(p - marks["lobe"]), 6.0)   # the lobe: a soft pillow
        return h

    def floor_lift(p):
        """The concha floor: the cavum deep, the cymba (above the helix crus) shallower."""
        crus = lines["helix_crus"]
        v_crus = np.interp(p[0], crus[::-1, 0], crus[::-1, 1])
        t = 1.0 / (1.0 + math.exp(-(p[1] - v_crus) / 1.5))
        # deepest at the canal's mouth behind the tragus; shallower toward the incisura
        canal = marks["cavum"] + np.array([1.5, -2.8])
        deep = math.exp(-0.5 * (np.linalg.norm(p - canal) / 6.0) ** 2)
        mouth = math.exp(-0.5 * (np.linalg.norm(p - canal) / 2.2) ** 2)   # the canal's mouth
        return (1.5 - 4.0 * deep - 7.5 * mouth) * (1 - t) + 3.5 * t

    def crus_lift(p, h):
        d = _seg_dist(p, lines["helix_crus"])
        end = lines["helix_crus"][-1]
        fade = min(1.0, max(0.0, (p[0] - end[0]) / 3.0 + 0.6))
        g = math.exp(-0.5 * (d / 1.7) ** 2) * fade
        # the crus rises out of the cheek at the ear's front edge (its root is level with
        # the edge; a 3 mm cap there stood up as a knob on the front seam)
        root = lines["helix_crus"][0]
        r_ = min(1.0, max(0.0, (root[0] - p[0] + CRUS_ROOT[0]) / CRUS_ROOT[1]))
        crest = EDGE_LIFT + (3.0 - EDGE_LIFT) * r_ * r_ * (3.0 - 2.0 * r_) + 5.5 * min(1.0, max(0.0, (root[0] - p[0]) / 4.0))
        return h + (crest - h) * g if h < crest else h

    from matplotlib.path import Path
    concha_path = Path(concha)
    closed = np.vstack([concha, concha[:1]])

    def lift(p):
        """The front surface: the outer relief, sinking into the concha bowl inside its rim."""
        h = outer_lift(p)
        if concha_path.contains_point(p):
            dc = _seg_dist(p, closed)
            wall = math.exp(-0.5 * (dc / 1.8) ** 2)
            h = floor_lift(p) + (h - floor_lift(p)) * wall
        return crus_lift(p, h)

    # The front seam's height field over the ear's plane (mm off the skull line): inside
    # the outline the front relief (the concha, the tragus and the crus; elsewhere capped
    # by the cheek's slope carried on into the ear, so the edge is no crest), outside it
    # the cheek falling from the edge to the head grid's hole; blurred
    # (gaussian SEAM_BLUR mm) within 2 mm of the edge, fading to the plain relief 5 mm in.
    from scipy import ndimage
    G = 0.2
    gu = np.arange(outline[:, 0].min() - 8.0, outline[:, 0].max() + 8.0, G)
    gv = np.arange(outline[:, 1].min() - 8.0, outline[:, 1].max() + 8.0, G)
    GU, GV = np.meshgrid(gu, gv)
    gq = np.stack([GU.ravel(), GV.ravel()], 1)
    inside = Path(outline).contains_points(gq).reshape(GU.shape)
    d_out = ndimage.distance_transform_edt(~inside) * G
    d_in = ndimage.distance_transform_edt(inside) * G
    gg = lambda d_, s_: math.exp(-0.5 * (d_ / s_) ** 2)
    base = np.empty(GU.shape)
    # the cheek's fall from the edge to the head grid's hole, by direction round p0
    sp_ang = np.array([math.atan2(*(spokes[k] - p0)[::-1]) for k in range(N_SPOKES)])
    sp_fall = np.array([(EDGE_LIFT - hole_dir[k][1]) / np.linalg.norm(spokes[k] - hole_dir[k][0]) for k in range(N_SPOKES)])
    order_ = np.argsort(sp_ang)
    fall = np.interp(np.arctan2(GV - p0[1], GU - p0[0]), sp_ang[order_], sp_fall[order_], period=2 * math.pi)
    cheek_out = EDGE_LIFT - fall * d_out
    cheek_in = EDGE_LIFT + fall * d_in
    for (i, j), _ in np.ndenumerate(base):
        if not inside[i, j]:
            base[i, j] = cheek_out[i, j]
        elif d_in[i, j] > 8.0 or GU[i, j] < 0.0:
            base[i, j] = np.nan
        else:
            q = np.array([GU[i, j], GV[i, j]])
            cap = cheek_in[i, j] + 6.5 * gg(np.linalg.norm(q - marks["tragus"]), 2.3) + 6.0 * gg(_seg_dist(q, lines["helix_crus"]), 1.7)
            wq = _table(FREE, math.degrees(math.atan2(q[1], q[0])), 0)   # the free ear keeps its rim
            h_ = lift(q)
            base[i, j] = h_ + (1.0 - wq) * (min(h_, cap) - h_)
    ok_ = np.isfinite(base)
    sg = SEAM_BLUR / G
    blur = ndimage.gaussian_filter(np.where(ok_, base, 0.0), sg) / np.maximum(ndimage.gaussian_filter(ok_.astype(float), sg), 1e-9)
    t_ = np.clip((d_in - 2.0) / 3.0, 0.0, 1.0)
    fade = 1.0 - t_ * t_ * (3.0 - 2.0 * t_)
    field = np.where(ok_, base + (blur - base) * fade, np.nan)

    def seam_field(q):
        from scipy.ndimage import map_coordinates
        fi, fj = (q[1] - gv[0]) / G, (q[0] - gu[0]) / G
        v_ = map_coordinates(np.nan_to_num(field, nan=0.0), [[fi], [fj]], order=1)[0]
        return float(v_)

    seam_w = {}
    rings = {n: [] for n in ("attach", "B1", "B2", "H0", "H1", "H2", "H3", "O1", "O2", "O3", "O4", "O5", "C0", "C1", "C2", "C3", "F")}
    inner = ("O1", "O2", "O3", "O4", "O5", "C0", "C1", "C2", "C3")
    free = []
    seam_skin = {}
    for k in range(N_SPOKES):
        o = spokes[k]
        d = o - p0
        L = float(np.linalg.norm(d))
        u = d / L
        tc = _ray_poly(p0, u, concha) or 0.7 * L     # the concha rim on this spoke (mm from p0)
        tc = min(tc, L - 3.0)
        a = deg[k]
        w = _table(FREE, a, 0)
        free.append(w)
        rim, strength = _table(RIM, a, 0), _table(RIM, a, 1)
        at = lambda t: p0 + u * t
        P = lambda t, h: (float(at(t)[0]), float(at(t)[1]), float(h))
        mix = lambda f, a_, b_: a_ + (b_ - a_) * f
        h0 = mix(w, 0.7, rim - 1.2 * strength - 0.8 * (1 - strength) - (3.0 + 0.6 * (1 - strength)) + 0.6)
        # the rim: edge, crest and inner lip; then loops evenly spaced down to the floor
        h1 = max(rim - 1.2 * strength - 1.5 * (1 - strength), h0 + 0.4, EDGE_LIFT + 0.3)
        h2 = rim + 1.5 * strength - 0.6 * (1 - strength)
        h3 = rim - 0.8 * strength - 0.2 * (1 - strength)
        # on the attached front the ear's edge is a ramp of the back loops just inside
        # the outline (loops on the cheek in front of the ear folded the skin there)
        wp = w   # the back loops leave the edge only where the ear stands free
        ls = L - 1.8 * (1 - wp)
        t2 = ls - min(1.2, 0.08 * L)
        t3 = ls - min(2.4 + 0.3 * strength, 0.16 * L)
        edge = lambda f: (at(L - 1.4 * f), EDGE_LIFT + (h1 - EDGE_LIFT) * f)
        tf = 0.1 * L
        front = [(ls, h1), (t2, max(h2, lift(at(t2))) if strength < 0.5 else h2), (t3, max(h3, lift(at(t3))) if strength < 0.5 else h3)]
        for i in range(len(inner)):
            t = t3 + (tf - t3) * (i + 1) / (len(inner) + 1)
            front.append((t, lift(at(t))))
        if w < 0.6:
            # on the attached front no cliff off the cheek: each loop rises or falls at
            # most 1.4 times its distance from the last (a cliff there folded the faces)
            for j in range(1, len(front)):
                (ta_, ha_), (tb_, hb_) = front[j - 1], front[j]
                step = 1.4 * abs(ta_ - tb_)
                front[j] = (tb_, min(max(hb_, ha_ - step), ha_ + step))
        if w < 1.0:
            # on the attached front the concha opens to the cheek: no ridge along the
            # front edge (it read as a ring round the ear's root), only the tragus and
            # the crus root stand above the edge
            g_ = lambda d_, s_: math.exp(-0.5 * (d_ / s_) ** 2)
            capped = []
            for t, h in front:
                q = at(t)
                cap = h1 + 6.5 * g_(np.linalg.norm(q - marks["tragus"]), 2.3) + 6.0 * g_(_seg_dist(q, lines["helix_crus"]), 1.7)
                capped.append((t, mix(w, min(h, cap), h)))
            front = capped
        for n, (t, h) in zip(("H1", "H2", "H3") + inner, front):
            rings[n].append(P(t, h))
        c0 = outer_lift(at(tc))
        # the back: the concha's back wall (B1) rises near square off the skull, then the
        # scapha and helix (B2, H0) lean back; on the attached front they stack at the edge
        # every back loop keeps at least 2 mm under the front surface above it (the
        # cartilage sheet; a back loop over its front folded the helix root into a spike)
        front_at = lambda t: lift(at(t)) if t < t3 else max(h2, h3)
        under = lambda t, h, gap_: min(h, front_at(t) - gap_) if t < L else h
        def back(f_edge, t_free, h_free):
            q, hc = edge(f_edge)
            pf = at(t_free)
            x_, y_, h_ = q[0] + (pf[0] - q[0]) * wp, q[1] + (pf[1] - q[1]) * wp, hc + (h_free - hc) * wp
            t_ = float(np.dot(np.array([x_, y_]) - p0, u))
            if t_ < L - 0.3:   # under the ear: keep 1.2 mm under its front surface
                h_ -= wp * max(0.0, h_ - (front_at(t_) - 1.2))   # only where the ear stands free (on the attached edge it dug the ring round the root)
            return (float(x_), float(y_), float(h_))
        if k % 2 == 0:
            rings["F"].append(P(tf, lift(at(tf))))
            # the attachment: on the free ear, on the skull behind the concha wall; on the
            # front, at the outline (the ear's front edge meets the cheek)
            rings["attach"].append(back(0.0, tc - 1.5, 0.8))
        rings["B1"].append(back(1.0 / 3.0, tc + 1.5, max(under(tc + 1.5, c0 - 3.0, 2.0), 0.55)))
        rings["B2"].append(back(2.0 / 3.0, 0.5 * (tc + L), max(under(0.5 * (tc + L), outer_lift(at(0.5 * (tc + L))) - 2.5, 2.5), 0.6)))
        rings["H0"].append(back(1.0, L - 0.5, max(under(L - 0.5, h0, 2.0), 0.7)))
        if w < SEAM_FREE:
            # On the attached front the cheek runs into the tragus, the incisura and the
            # crus root as one surface: the two skin rows, the attachment and the loops to
            # the floor are one row. The edge loops spread over the band from the edge to
            # the third rim loop (graded: wide at the cheek); the inner loops keep their
            # places, in step with the free spokes next to these. Every height comes from
            # one smooth field (`seam_field`), so neighbouring loops and spokes agree.
            # Loops stacked at the edge, each with its own height, made a staircase of
            # creases: a band round the ear's front.
            names = ("B1", "B2", "H0", "H1", "H2", "H3") + inner
            band = L - t3
            ss = [-SEAM_OUT + (band + SEAM_OUT) * (i / 6.0) ** SEAM_GRADE for i in range(7)] + [L - t for t, _ in front[3:]]
            keep = w / SEAM_FREE
            seam_w[k] = 1.0 - keep
            blend = lambda old, new: tuple(o * keep + n * (1.0 - keep) for o, n in zip(old, new))
            on = lambda q: (float(q[0]), float(q[1]), seam_field(q))
            if k % 2 == 0:
                qa = at(L - ss[0])
                # The attachment stays at its free place until the ear is nearly attached:
                # where the helix root meets the temple, a linear fade put it inside ring
                # B1 on one spoke and outside on the next, and the faces folded flat.
                ka = min(1.0, keep / SEAM_ATTACH)
                ka = ka * ka * (3.0 - 2.0 * ka)
                rings["attach"][-1] = tuple(o * ka + n * (1.0 - ka) for o, n in zip(rings["attach"][-1], on(qa)))
                hole2 = hole_dir[k][0]
                D = float(np.linalg.norm(qa - hole2))
                seam_skin[k // 2] = (ka, [on(qa + (hole2 - qa) * (f_ / D)) for f_ in SEAM_SKIN])
            for n, x in zip(names, ss[1:]):
                new_q = on(at(L - x))
                if x > band:
                    # the inner loops take the field near the band, their own heights
                    # (the concha's floor as laid out above) from 3 mm further in
                    f_ = min(1.0, (x - band) / 3.0)
                    f_ = f_ * f_ * (3.0 - 2.0 * f_)
                    new_q = (new_q[0], new_q[1], new_q[2] + f_ * (rings[n][-1][2] - new_q[2]))
                rings[n][-1] = blend(rings[n][-1], new_q)

    # round the attached front, even out each loop's height between neighbouring spokes
    # (spoke-to-spoke jumps there folded the faces)
    for _ in range(4):
        for n in ("attach", "B1", "B2", "H0", "H1", "H2", "H3") + inner:
            ring = rings[n]
            m_ = len(ring)
            ws = [free[k * (N_SPOKES // m_)] for k in range(m_)]
            new_ = []
            for k, q in enumerate(ring):
                nb = 0.5 * (ring[k - 1][2] + ring[(k + 1) % m_][2])
                sw = seam_w.get(k * (N_SPOKES // m_), 0.0)
                new_.append((q[0], q[1], q[2] + 0.5 * (1 - ws[k]) * (1 - sw) * (nb - q[2])))
            rings[n] = new_

    def place(p):
        u, v = rot(p)
        z = z0 + u / 1000.0
        return [round(SKULL[0] + SKULL[1] * (z - SKULL[2]) + p[2] / 1000.0, 5), round(y0 + v / 1000.0, 5), round(z, 5)]

    # the skin between the head grid's ear hole and the attachment: a row 35% of the way
    # to the hole (behind the free ear 1 mm off the skull; the hole's corners otherwise
    # pull the skin into creases) and a fillet row 40% of the way from the attachment to
    # it (behind the ear the skin turns up into the ear over two rows). On the attached
    # front both rows lie on the seam field, SEAM_SKIN mm out from the attachment.
    head_x = lambda z: SKULL[0] + SKULL[1] * (z - SKULL[2])
    attach3 = [place(p) for p in rings["attach"]]
    mids, fillets = [], []
    for i in range(12):
        a_, b_ = root[i // 2], root[(i // 2 + 1) % 6]
        h = a_ if i % 2 == 0 else [0.5 * (a_[n] + b_[n]) for n in range(3)]
        pa, f = attach3[i], free[2 * i]
        y, z = 0.35 * h[1] + 0.65 * pa[1], 0.35 * h[2] + 0.65 * pa[2]
        pm = [f * (head_x(z) + 0.001) + (1 - f) * (0.35 * h[0] + 0.65 * pa[0]), y, z]
        y, z = 0.4 * pm[1] + 0.6 * pa[1], 0.4 * pm[2] + 0.6 * pa[2]
        pf = [f * (head_x(z) + 0.0011) + (1 - f) * (0.4 * pm[0] + 0.6 * pa[0]), y, z]
        if i in seam_skin:
            keep, (sm, sf) = seam_skin[i]
            pm = [keep * o + (1 - keep) * n for o, n in zip(pm, place(sm))]
            pf = [keep * o + (1 - keep) * n for o, n in zip(pf, place(sf))]
        # Where the hole vertex lies along the attachment ring (the top front, where the
        # helix root meets the temple: the hole's corner is in front of the ear's top),
        # the skin rows ran along the ring and folded the faces between it and the
        # fillet row. Turn them toward the ring's outward normal.
        ta = np.array(attach3[(i + 1) % 12]) - np.array(attach3[i - 1])
        nrm = np.array([0.0, -ta[2], ta[1]])
        nrm /= np.linalg.norm(nrm)
        if np.dot(nrm, np.array(pa) - np.mean(attach3, 0)) < 0:
            nrm = -nrm
        def turn(q):
            dy, dz = q[1] - pa[1], q[2] - pa[2]
            ang = math.atan2(nrm[1] * dz - nrm[2] * dy, nrm[1] * dy + nrm[2] * dz)
            lim = math.radians(SKIN_TURN_MAX)
            if abs(ang) <= lim:
                return q
            th, r = math.copysign(lim, ang), math.hypot(dy, dz)
            return [q[0], pa[1] + r * (nrm[1] * math.cos(th) - nrm[2] * math.sin(th)), pa[2] + r * (nrm[1] * math.sin(th) + nrm[2] * math.cos(th))]
        pm, pf = turn(pm), turn(pf)
        mids.append([round(c, 5) for c in pm])
        fillets.append([round(c, 5) for c in pf])

    order = ("B1", "B2", "H0", "H1", "H2", "H3", "O1", "O2", "O3", "O4", "O5", "C0", "C1", "C2", "C3")
    slit = min(range(0, N_SPOKES, 4), key=lambda k: abs(((deg[k] - 195.0) + 180) % 360 - 180))
    return {
        "ear_skin_mid": mids,
        "ear_skin_fillet": fillets,
        "ear_attach": attach3,
        "ear_rings": [[place(p) for p in rings[n]] for n in order],
        "ear_floor": [place(p) for p in rings["F"]],
        "ear_centre": [place((p0[0], p0[1], lift(p0) - 0.3))],
        "ear_free": [round(w, 3) for w in free],
        "ear_rim_ring": order.index("H1"),
        "ear_slit": slit,
    }


def main():
    crease, fold, front, margin, tuck, cap = eye_rings()
    r = lambda v: [round(c, 5) for c in v]
    cage = {
        "neck_r1": [r(p) for p in NECK_R1],
        "grid": [[r(p) for p in GRID[k]] for k in range(2, 15)],
        "eye_r1": [r(p) for p in crease],
        "eye_r2": [r(p) for p in fold],
        "eye_r3": [r(p) for p in front],
        "eye_r4": [r(p) for p in margin],
        "eye_r5": [r(p) for p in tuck],
        "eye_cap": [r(cap)],
        "eyeball": r(BALL_C) + [BALL_R],
        "mouth_r1": [r(p) for p in MOUTH[0]],
        "mouth_r2": [r(p) for p in MOUTH[1]],
        "mouth_r3": [r(p) for p in MOUTH[2]],
        "mouth_r4": [r(p) for p in MOUTH[3]],
        "mouth_m": [r(p) for p in MOUTH_M],
        "nose_rim": [r(p) for p in NOSE_RIM],
        "nose_cav": [r(p) for p in NOSE_CAV],
        "crown": [r(p) for p in CROWN],
        **ear_cage(),
    }
    with open(sys.argv[1], "w") as f:
        json.dump(cage, f, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main()
