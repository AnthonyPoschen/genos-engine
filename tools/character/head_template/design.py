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

    def out(p, d_xy, lift):
        # away from the opening's centre in x-y by d_xy, and lifted off the ball
        dx, dy = p[0] - cx, p[1] - cy
        n = math.hypot(dx, dy) or 1.0
        x, y = p[0] + d_xy * dx / n, p[1] + d_xy * dy / n
        return [x, y, max(on_ball(x, y, lift), p[2] - 0.004)]

    front = [out(p, 0.0008, 0.0027 if k in (3, 4, 5, 6, 7) else 0.0020) for k, p in enumerate(margin)]
    # the lid fold: the upper lid over the ball (4 mm above the margin), the lower lid (3 mm below)
    fold = []
    for k, p in enumerate(margin):
        up = k in (4, 5, 6)
        down = k in (0, 1, 2)
        d = 0.0042 if up else (0.0032 if down else 0.0030)
        fold.append(out(p, d, 0.0036 if up else 0.0012))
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

# ---- the ear: centre (y, z), outline scale, lean (deg), back stand-off, skull side x = a + b (z - c)
EAR = [0.122, -0.029, 1.12, 11.0, 0.019, 0.0745, 0.08, -0.03]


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
        "ear": EAR,
    }
    with open(sys.argv[1], "w") as f:
        json.dump(cage, f, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main()
