"""body_landmarks.py DOC.json: compare body widths and depths at landmark heights with the S1 targets.

Targets: front widths traced from Richer pl. 74 (front) and depths from pl. 76 (side),
scaled to 1.78 m, cross-checked with ANSUR II male 50th percentile (assets/source/soldier/CREDITS.md).
Prints one line per landmark and PASS or FAIL. Exit code 1 when a landmark is out of tolerance.
"""
import argparse
import json
import sys

import numpy as np

parser = argparse.ArgumentParser(
    description="Slice a body mesh document at landmark heights and compare widths and depths "
    "with the soldier v2 S1 targets (assets/source/soldier/SPEC.md). Exit code 1 when a landmark is out of range."
)
parser.add_argument("document", help="a genos mesh document in JSON (mesh_do saves this form)")
args = parser.parse_args()
d = json.load(open(args.document))["mesh"]
V = [v[1:] for v in d["vertices"]]
ys = [p[1] for p in V]
height = max(ys) - min(ys)


P = {v[0]: v[1:] for v in d["vertices"]}
E = set()
for f in d["faces"]:
    c = f[1]
    for i in range(len(c)):
        a, b = c[i], c[(i + 1) % len(c)]
        E.add((min(a, b), max(a, b)))


def band(y, xmin, xmax):
    """The cross-section of the surface with the plane at height y: edge crossings."""
    pts = []
    for a, b in E:
        p, q = P[a], P[b]
        if (p[1] - y) * (q[1] - y) <= 0 and p[1] != q[1]:
            t = (y - p[1]) / (q[1] - p[1])
            pts.append([p[k] + t * (q[k] - p[k]) for k in range(3)])
    pts = [p for p in pts if xmin <= p[0] <= xmax]
    if not pts:
        return None
    xs = [p[0] for p in pts]
    zs = [p[2] for p in pts]
    return max(xs) - min(xs), max(zs) - min(zs)


def foot():
    pts = [p for p in V if p[1] < 0.06 and p[0] > 0]
    xs = [p[0] for p in pts]
    zs = [p[2] for p in pts]
    return max(zs) - min(zs), max(xs) - min(xs)


# name, y, x range, target width, target depth, tolerance (fraction)
rows = [
    ("neck", 1.53, (-0.1, 0.1), 0.128, None, 0.10),
    ("chest", 1.26, (-0.2, 0.2), 0.336, 0.265, 0.08),
    ("waist", 1.08, (-0.22, 0.22), 0.302, 0.241, 0.08),
    ("iliac crest", 1.00, (-0.22, 0.22), 0.312, 0.244, 0.08),
    ("hip", 0.92, (-0.25, 0.25), 0.346, 0.262, 0.08),
    ("thigh top (one)", 0.77, (0.0, 0.25), 0.172, 0.194, 0.10),
    ("mid thigh (one)", 0.62, (0.0, 0.25), 0.145, 0.165, 0.10),
    ("knee (one)", 0.47, (0.0, 0.25), 0.107, 0.115, 0.10),
    ("calf (one)", 0.36, (0.0, 0.25), 0.125, 0.13, 0.10),
    ("ankle (one)", 0.11, (0.0, 0.25), 0.066, 0.085, 0.12),
]
bad = 0
print(f"height {height:.4f} (target 1.780 +-0.01) {'PASS' if abs(height - 1.78) <= 0.01 else 'FAIL'}")
bad += abs(height - 1.78) > 0.01
for name, y, (a, b), tw, td, tol in rows:
    r = band(y, a, b)
    if r is None:
        print(f"{name:16s} y={y:.2f} no vertices FAIL")
        bad += 1
        continue
    w, dd = r
    ok_w = abs(w - tw) <= tol * tw
    ok_d = td is None or abs(dd - td) <= tol * td
    bad += (not ok_w) + (not ok_d)
    dtxt = f" depth {dd:.3f}/{td:.3f} {'ok' if ok_d else 'OUT'}" if td else ""
    print(f"{name:16s} y={y:.2f} width {w:.3f}/{tw:.3f} {'ok' if ok_w else 'OUT'}{dtxt}")

# Shoulder, neck and head landmarks (the arm root decides where the S3 shoulder joint goes).
shoulder = [p for p in V if 0.15 < abs(p[0]) < 0.26 and abs(p[2]) < 0.08 and p[1] > 1.3]
acromion = max(p[1] for p in shoulder)
ok = 1.445 <= acromion <= 1.475
bad += not ok
print(f"acromion height   {acromion:.3f}/1.46 (ANSUR II 1.439 at 1.755 m, scaled) {'ok' if ok else 'OUT'}")
r = band(acromion - 0.015, -0.3, 0.3)
ok = r is not None and 0.38 <= r[0] <= 0.44
bad += not ok
print(f"shoulder breadth  {r[0] if r else 0:.3f} at acromion - 1.5 cm (Richer pl. 74 outline on the Epaule line 0.41; ANSUR II biacromial 0.415) {'ok' if ok else 'OUT'}")
front = sorted((p for p in V if abs(p[0]) < 0.004 and 1.38 < p[1] < 1.62 and p[2] > 0), key=lambda p: p[1])
chin = min(p[1] for p in front if p[2] > 0.13 and p[1] > 1.5)
neck_z = max(p[2] for p in front if chin - 0.04 < p[1] < chin - 0.02)
notch = max(p[1] for p in front if p[1] < chin - 0.03 and p[2] > neck_z + 0.02)
ok = 0.09 <= chin - notch <= 0.13
bad += not ok
print(f"neck front length {chin - notch:.3f} (chin {chin:.3f} to sternal notch {notch:.3f}; plate 0.118) {'ok' if ok else 'OUT'}")
hb = band(1.70, -0.2, 0.2)
ok = hb is not None and 0.145 <= hb[0] <= 0.168
bad += not ok
print(f"head breadth      {hb[0] if hb else 0:.3f} at 1.70 m (ANSUR II 0.154) {'ok' if ok else 'OUT'}")
fl, fb = foot()
ok = abs(fl - 0.27) <= 0.015 and abs(fb - 0.10) <= 0.012
bad += not ok
print(f"foot             length {fl:.3f}/0.270 breadth {fb:.3f}/0.100 {'ok' if ok else 'OUT'}")

# Segment lengths, joint to joint (the A-pose hides them from heights and widths).
# Joints are placed as the S3a skeleton fit places them (tools/character/soldier_s3a/fit_skeleton.py):
# arm axes from the 24-vertex lathe rings, the glenohumeral centre 3 cm under and 1.8 cm inside
# the acromion tip at x 0.2155, the elbow where the upper-arm and forearm axes meet, the wrist at
# the hand template's wrist ring, the sternoclavicular joint 1.8 cm behind the front skin at
# (0.025, 1.445); the hip at 0.90 m, the knee at the narrowest leg section, the ankle at the widest.
parts = {q["name"]: q["vertices"] for q in d["parts"]}


def crossings(origin, normal):
    o = np.asarray(origin, float)
    n = np.asarray(normal, float)
    out = []
    for a, b in E:
        pa, pb = np.array(P[a]), np.array(P[b])
        da, db = np.dot(pa - o, n), np.dot(pb - o, n)
        if da * db <= 0 and da != db:
            out.append(pa + (pb - pa) * da / (da - db))
    return np.array(out)


def axis(points):
    c = points.mean(0)
    _, _, vt = np.linalg.svd(points - c)
    return c, vt[0] / np.linalg.norm(vt[0])


def meet(c1, d1, c2, d2):
    w = c1 - c2
    a, b, c = d1 @ d1, d1 @ d2, d2 @ d2
    dd, e = d1 @ w, d2 @ w
    den = a * c - b * b
    return 0.5 * ((c1 + d1 * (b * e - c * dd) / den) + (c2 + d2 * (a * e - b * dd) / den))


arm_ids = sorted(parts["arm_l"])
rings = np.array([np.mean([P[i] for i in arm_ids[k:k + 24]], axis=0) for k in range(0, len(arm_ids), 24)])
uc, ud = axis(rings[2:8])
fc, fd = axis(rings[9:18])
cut = crossings([0, 0, uc[2]], [0, 0, 1])
top = cut[(cut[:, 1] > 1.38) & (np.abs(cut[:, 0] - 0.2155) < 0.004)]
acro = np.array([0.2155, top[:, 1].max(), uc[2]])
g = acro - np.array([0.018, 0.030, 0.0])
gh = uc + ud * np.dot(g - uc, ud)
elbow = meet(uc, ud, fc, fd)
wrist = np.mean([P[i] for i in parts["hand_l_wrist_ring"]], axis=0)
cut = crossings([0, 1.445, 0], [0, 1, 0])
sc_front = cut[np.abs(cut[:, 0] - 0.025) < 0.004][:, 2].max()
sc = np.array([0.025, 1.445, sc_front - 0.018])


def leg_section(y):
    c = crossings([0, y, 0], [0, 1, 0])
    return c[(c[:, 0] > 0.012) & (c[:, 0] < 0.3)]


ky = min(np.arange(0.40, 0.60, 0.005), key=lambda y: np.ptp(leg_section(y)[:, 0]))
ks = leg_section(ky)
knee = np.array([ks[:, 0].mean(), ky, ks[:, 2].max() - 0.5 * np.ptp(ks[:, 2])])
ay = max(np.arange(0.05, 0.13, 0.005), key=lambda y: np.ptp(leg_section(y)[:, 0]))
an = leg_section(ay)
ankle = np.array([0.5 * (an[:, 0].min() + an[:, 0].max()), ay, 0.5 * (an[:, 2].min() + an[:, 2].max())])
mid = crossings([0, 0.90, 0], [0, 1, 0])
mz = mid[np.abs(mid[:, 0]) < 0.01][:, 2]
hip = np.array([knee[0], 0.90, 0.5 * (mz.min() + mz.max())])
# name, length, target, low, high, source
segments = [
    ("upper arm", np.linalg.norm(elbow - gh), 0.31, 0.29, 0.33, "ANSUR II shoulder-elbow at 1.78 m"),
    ("forearm", np.linalg.norm(wrist - elbow), 0.26, 0.24, 0.28, "ANSUR II elbow-wrist at 1.78 m"),
    ("clavicle", np.linalg.norm(gh - sc), 0.17, 0.14, 0.19, "sternoclavicular joint to glenohumeral centre"),
    ("thigh", np.linalg.norm(knee - hip), 0.43, 0.40, 0.46, "hip centre to knee axis"),
    ("shin", np.linalg.norm(ankle - knee), 0.41, 0.38, 0.44, "knee axis to ankle axis"),
]
for name, length, target, low, high, src in segments:
    ok = low <= length <= high
    bad += not ok
    print(f"{name:16s} {length:.3f}/{target:.2f} ({low:.2f} to {high:.2f}; {src}) {'ok' if ok else 'OUT'}")
print(f"joints: glenohumeral {np.round(gh, 3).tolist()} elbow {np.round(elbow, 3).tolist()} wrist {np.round(wrist, 3).tolist()} sc {np.round(sc, 3).tolist()}")
print("PASS" if bad == 0 else f"FAIL ({bad} out of range)")
sys.exit(1 if bad else 0)
