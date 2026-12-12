#!/usr/bin/env python3
"""Gates for the soldier v2 locomotion clip sets (plan docs/plans/soldier-v2.md A1).

Usage (from the repository root):
  python3 -I tools/character/soldier_a1/check_locomotion.py [CLIPS ...] [--skeleton PATH] [--out FILE] [--calibrate | --fingers]

CLIPS        clip sets to check (default assets/anims/humanoid_locomotion.clips
             and assets/anims/humanoid_directional.clips)
--skeleton   the shared skeleton (default assets/rigs/humanoid.skeleton)
--out FILE   the full report as JSON (default ./genos-debug/soldier/a1/gates.json)
--fingers    only check fingertip travel in unarmed locomotion at 32 phases
--calibrate  check naive clips instead (a sine-wave walk with no plant, the
             same walk with an open loop, one with crossed thighs and knees bent
             backward, the walk with one key that bends the knees 40 degrees
             more, and a turn that spins the hips 80 degrees with the feet
             riding along). The walks include a frozen head and a double
             rise within one step, with the old wide and late hip sway.
             Each gate must fail on a faulty input.

The clips are sampled the way the mesh kernel samples them (linear in each
Euler angle between keys, `offset` linear) at 240 samples a second:

  head    free walk height, vertical speed and bob above step frequency
  pelvis  free walk side travel, roll at contact and timing of each hip drop
  crouch  crouched elbow bend, wrist clearance over both knees and wrist swing
  slide   each sole point (heel, ball, toe tip) on the floor (under 5 mm)
          moves under 1 cm in the ground's frame (the root moves at the clip's
          `velocity`), per contact; and a foot is on the floor at least 25 %
          of a moving cycle
  speed   the planted points sweep back at the clip's speed within 5 %
          (stride length x cadence = speed)
  seam    the last pose equals the first (bone heads within 1 mm) and the
          velocity across the loop changes no more than at a key inside it
  phase   in normalized time (a share of the cycle) foot_l_down is 0 and
          foot_r_down 0.5 in every moving clip, so clips of different lengths
          (a quick side-step) stay in step on the animator's one phase; each
          marker within 3 % of the foot's real contact
  limits  knee 0 to 150 and at least 3 deg while planted; hip flexion -30 to 125,
          abduction -30 to 45, turn +-45; ankle -55 to 45 (the weight-bearing lunge norm); toes -30 to 65;
          pelvis-to-chest twist 50, bend 30; elbow 0 to 150; arm up to 120
  legs    the legs do not pass through each other: thigh (7 cm), shin (5.5 cm)
          and foot (4.5 cm) capsules of the two legs keep apart
  turn    (turn_* clips; they and `regrip` do not loop and skip seam) the clip starts at
          idle (bone heads within 1.5 cm) and ends with the hips turned by the
          name's angle (within 3 deg) and the ankles at idle's turned (2 cm)
  smooth  no kink in a leg: the velocity of a knee, ankle or toe tip changes
          by at most 6 m/s at a key (the first A1 sprint changed 9.7 at the
          knee where the swing foot hit the IK's reach, the run 6.3 to 6.9)
  fingers each free fingertip moves relative to the palm over a cycle
          (at least 1 mm, 0.5 mm for thumbs, at most 25 mm)
  cross   the feet never cross: across the hips (thigh heads) the left heel,
          ankle and toe tip stay at least 6 cm left of the right ones; a
          soldier side-steps with the hips forward and the feet apart
Prints one line per clip and gate, then PASS or FAIL; exits 1 on a FAIL
(with --calibrate: on a gate that passes a naive clip).
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rig import BALL, HEEL, TOE, Skeleton, euler_matrix, offset_at, rotation_at  # noqa: E402

RATE = 240
FLOOR = 0.005
TOUCH = 0.002  # a contact starts when a sole point comes within 2 mm
RADII = {"thigh": 0.07, "shin": 0.055, "foot": 0.045}
KINK = 6.0  # m/s: the most a knee, ankle or toe tip's velocity may change at one key
CROSS = 0.06  # the narrowest heel, ankle or toe gap across the hips


def world(sk, clip, time, wrap=True):
    d = clip["duration"]
    at = time % d if wrap and d > 0 else min(max(time, 0.0), d)
    rot = {t["bone"]: rotation_at(t["keys"], at) for t in clip["tracks"]}
    off = {t["bone"]: offset_at(t["keys"], at) for t in clip["tracks"] if any("offset" in k for k in t["keys"])}
    return sk.pose(rot, off)


def sole(sk, w, s):
    ankle = sk.head(f"foot_{s}")
    pts = {"heel": sk.point(w, f"foot_{s}", ankle + HEEL), "ball": sk.point(w, f"foot_{s}", ankle + BALL), "toe": sk.point(w, f"toes_{s}", ankle + TOE)}
    return pts


def seg_dist(p1, q1, p2, q2):
    d1, d2, r = q1 - p1, q2 - p2, p1 - p2
    a, e, f = d1 @ d1, d2 @ d2, d2 @ r
    c, b = d1 @ r, d1 @ d2
    den = a * e - b * b
    s = np.clip((b * f - c * e) / den, 0, 1) if den > 1e-12 else 0.0
    t = np.clip((b * s + f) / e, 0, 1)
    s = np.clip((b * t - c) / a, 0, 1)
    return float(np.linalg.norm(p1 + d1 * s - (p2 + d2 * t)))


def angle(u, v):
    return float(np.degrees(np.arccos(np.clip(u @ v / np.linalg.norm(u) / np.linalg.norm(v), -1, 1))))


def limits(sk, clip, plants):
    """Worst joint angles at every key: (name, value, low, high)."""
    worst = {}

    def note(name, value, lo, hi):
        over = max(lo - value, value - hi, 0.0)
        if name not in worst or over > worst[name][3] or (over == 0 and worst[name][3] == 0 and abs(value) > abs(worst[name][0])):
            worst[name] = (value, lo, hi, over)

    times = sorted({k["time"] for t in clip["tracks"] for k in t["keys"]})
    for time in times:
        w = world(sk, clip, time, wrap=False)
        rp = w["pelvis"][0]
        for s, side in (("l", 1), ("r", -1)):
            hip, knee, ankle = (sk.point(w, b, sk.head(b)) for b in (f"thigh_{s}", f"shin_{s}", f"foot_{s}"))
            # signed: + bends the shin back about the thigh's own X axis, - is hyperextension
            axis = w[f"thigh_{s}"][0] @ np.array([1.0, 0, 0])
            flex = angle(knee - hip, ankle - knee) * (1 if np.cross(knee - hip, ankle - knee) @ axis >= 0 else -1)
            note("knee flex", flex, 0, 150)
            if plants[s](time) >= 0.99:
                note("planted knee bent", flex, 3, 180)
            d = rp.T @ (knee - hip)
            note("hip flexion", float(np.degrees(np.arctan2(d[2], -d[1]))), -30, 125)
            note("hip abduction", float(np.degrees(np.arcsin(np.clip(side * d[0] / np.linalg.norm(d), -1, 1)))), -30, 45)
            knee_fwd = rp.T @ w[f"thigh_{s}"][0] @ np.array([0, 0, 1.0])
            note("hip turn", float(np.degrees(np.arctan2(knee_fwd[0], knee_fwd[2]))) * side, -45, 45)
            rs, rf, rt = w[f"shin_{s}"][0], w[f"foot_{s}"][0], w[f"toes_{s}"][0]
            f = rs.T @ rf @ np.array([0, 0, 1.0])
            note("ankle (+ toe up)", float(np.degrees(np.arctan2(f[1], f[2]))), -55, 45)
            tdir = rf.T @ rt @ np.array([0, 0, 1.0])
            note("toes (+ up)", float(np.degrees(np.arctan2(tdir[1], tdir[2]))), -30, 65)
            sh, el, wr = (sk.point(w, b, sk.head(b)) for b in (f"upper_arm_{s}", f"forearm_{s}", f"hand_{s}"))
            note("elbow flex", angle(el - sh, wr - el), 0, 150)
            note("arm raise", angle(el - sh, np.array([0, -1.0, 0])), 0, 120)
        rc = w["chest"][0]
        rel = rp.T @ rc
        fwd, up = rel @ np.array([0, 0, 1.0]), rel @ np.array([0, 1.0, 0])
        note("pelvis-chest twist", float(np.degrees(np.arctan2(fwd[0], fwd[2]))), -50, 50)
        note("pelvis-chest side bend", float(np.degrees(np.arctan2(up[0], up[1]))), -30, 30)
    return worst


def free_hands(clip):
    return clip["name"].startswith(("idle", "crouch_idle", "turn_", "walk", "crouch_walk", "run", "sprint"))


def finger_gate(sk, clip):
    """Measure in the hand frame so a rigid hand on a swinging arm fails."""
    poses = [world(sk, clip, i * clip["duration"] / 32) for i in range(32)]
    travel = {}
    for side in "lr":
        for digit in ("thumb", "index", "middle", "ring", "pinky"):
            bone = f"{digit}_3_{side}"
            tip = sk.bones[bone]["tail"]
            points = []
            for w in poses:
                r, t = w[f"hand_{side}"]
                points.append(r.T @ (sk.point(w, bone, tip) - t))
            # The widest pair of samples, in mm.
            p = np.array(points)
            travel[bone] = 1000 * np.linalg.norm(p[:, None] - p, axis=2).max()
    bad = [b for b, d in travel.items() if not (0.5 if b.startswith("thumb") else 1) <= d <= 25]
    detail = f"tip span in palm frame {min(travel.values()):.2f}..{max(travel.values()):.2f} mm"
    return not bad, detail + (f", out of range: {', '.join(bad)}" if bad else "")


def head_gate(sk, poses, duration, forward):
    """Measure in the root frame, including the step across the loop seam."""
    y = np.array([sk.point(w, "head", sk.head("head"))[1] for w in poses])
    span = np.ptp(y)
    peak = np.max(np.abs(np.roll(y, -1) - y)) * len(y) / duration
    # A stride includes two steps. Preserve asymmetry and measure the
    # remaining motion independently of where the clip starts.
    spectrum = np.fft.rfft(y)
    spectrum[:3] = 0
    residual = np.sqrt(np.mean(np.fft.irfft(spectrum, n=len(y)) ** 2))
    low = 0.022 if forward else 0.003
    ok = low <= span <= 0.042 and peak <= 0.31 and residual <= 0.0015
    return ok, (f"head travel {span * 1000:.1f} mm, peak {peak:.3f} m/s, "
                f"above step frequency {residual * 1000:.2f} mm RMS")


def pelvis_gate(sk, poses):
    """Resolve translation along the mean hip axis, even on diagonals."""
    n = len(poses)
    centre = np.array([sk.point(w, "pelvis", sk.head("pelvis")) for w in poses])
    axis = np.array([w["pelvis"][0][:, 0] for w in poses])
    side = axis.mean(axis=0)
    side[1] = 0
    shift = centre @ side / max(np.linalg.norm(side), 1e-8)
    travel = np.ptp(shift) * 1000
    roll = np.degrees(np.arcsin(np.clip(axis[:, 1], -1, 1)))
    span = np.ptp(roll)
    contact = max(abs(roll[0]), abs(roll[n // 2]))
    left, right = roll.argmax() / n, roll.argmin() / n
    ok = (20 <= travel <= 38 and 4 <= span <= 7 and contact <= 1
          and 0.10 <= left <= 0.24 and 0.60 <= right <= 0.74)
    return ok, (f"side travel {travel:.1f} mm, roll {span:.1f} deg, "
                f"at contact up to {contact:.1f} deg, peaks at {left:.2f}/{right:.2f}")


def crouch_gate(sk, poses):
    """Measure the free arms, including a raised knee on the opposite side."""
    def joint(name):
        return np.array([sk.point(w, name, sk.head(name)) for w in poses])

    knee = np.maximum(joint("shin_l")[:, 1], joint("shin_r")[:, 1])
    bends = []
    clearance, swing = np.inf, 0.0
    for side in "lr":
        shoulder, elbow, wrist = (joint(f"{bone}_{side}") for bone in ("upper_arm", "forearm", "hand"))
        bends.extend(angle(a, b) for a, b in zip(elbow - shoulder, wrist - elbow))
        clearance = min(clearance, np.min(wrist[:, 1] - knee))
        swing = max(swing, np.ptp(wrist[:, 2]))
    ok = 60 <= min(bends) and max(bends) <= 100 and clearance >= 0.22 and swing <= 0.12
    return ok, (f"elbow bend {min(bends):.1f}..{max(bends):.1f} deg, wrist above knees "
                f"{clearance * 1000:.0f} mm, fore-aft span {swing * 1000:.0f} mm")


def check_clip(sk, clip, gait_of):
    T = clip["duration"]
    vel = np.array(clip.get("velocity", [0.0, 0.0, 0.0]))
    speed = float(np.linalg.norm(vel))
    n = max(int(round(T * RATE)), 8)
    ts = np.arange(n) * T / n
    poses = [world(sk, clip, t) for t in ts]
    res = {}
    if clip["name"] == "walk" or clip["name"].startswith(("walk_", "naive_walk")):
        res["head"] = head_gate(sk, poses, T, clip["name"] in ("walk", "walk_f"))
        res["pelvis"] = pelvis_gate(sk, poses)
    if clip["name"].startswith(("crouch_walk", "naive_walk")):
        res["crouch"] = crouch_gate(sk, poses)
    if free_hands(clip):
        res["fingers"] = finger_gate(sk, clip)
    curves = clip.get("curves", {})

    def plant_fn(s):
        keys = curves.get(f"foot_{s}_plant")
        if not keys:
            return lambda t: 0.0
        kt, kv = np.array(keys).T
        return lambda t: float(np.interp(t % T, kt, kv))

    plants = {s: plant_fn(s) for s in ("l", "r")}
    one_shot = clip["name"].startswith(("turn_", "regrip"))

    # slide and speed
    worst_slide, sweep, sweep_w, on_floor, lowest, worst_at = 0.0, np.zeros(3), 0.0, {"l": 0, "r": 0}, 1.0, ""
    contact_start = {}
    for s in ("l", "r"):
        pts = [sole(sk, w, s) for w in poses]
        down_any = [min(p[k][1] for k in p) < FLOOR for p in pts]
        on_floor[s] = sum(down_any) / n
        lowest = min(lowest, min(min(p[k][1] for k in p) for p in pts))
        for k in ("heel", "ball", "toe"):
            ys = np.array([p[k][1] for p in pts])
            xs = np.array([p[k] for p in pts])
            down = ys < FLOOR
            if down.all() or not down.any():
                runs = [list(range(n))] if down.all() else []
            else:
                start = 0 if one_shot else int(np.argmin(down))  # a frame in the air: runs do not wrap past it (a one-shot clip does not wrap)
                order = [(start + i) % n for i in range(n)]
                runs, cur = [], []
                for i in order:
                    if down[i]:
                        cur.append(i)
                    elif cur:
                        runs.append(cur)
                        cur = []
                if cur:
                    runs.append(cur)
            for run in runs:
                if len(run) < 3:
                    continue
                tt = np.array([ts[i] + (T if i < run[0] else 0.0) for i in run])
                ground = xs[run] + np.outer(tt, vel)
                drift = np.linalg.norm((ground - ground[0])[:, [0, 2]], axis=1).max()
                if drift > worst_slide:
                    worst_slide, worst_at = float(drift), f"{k}_{s} at {tt[0] / T:.2f}..{tt[-1] / T:.2f}"
                if k == "heel" or k == "ball":
                    a = np.polyfit(tt, xs[run][:, 0], 1)[0], np.polyfit(tt, xs[run][:, 2], 1)[0]
                    sweep += np.array([a[0], 0, a[1]]) * len(run)
                    sweep_w += len(run)
                touch = [i for i in run if ys[i] < TOUCH]
                if touch and k in ("heel", "toe"):
                    first = ts[touch[0]] % T
                    contact_start.setdefault(s if k == "heel" else s + "_toe", first)
    moving = speed > 0
    floor_share = min(on_floor.values())
    res["slide"] = (worst_slide < 0.01 and floor_share >= 0.25 and lowest > -0.006, f"worst {worst_slide * 100:.2f} cm per contact ({worst_at}), feet on the floor {on_floor['l'] * 100:.0f}/{on_floor['r'] * 100:.0f} %, sole low {lowest * 100:+.1f} cm")
    if moving:
        u = -sweep / sweep_w if sweep_w else np.zeros(3)
        err = float(np.linalg.norm(u - vel) / speed)
        res["speed"] = (err < 0.05, f"planted sweep {np.linalg.norm(u):.2f} m/s vs {speed:.2f} ({err * 100:.1f} %); stride {np.linalg.norm(u) * T:.2f} m x cadence {1 / T:.2f}/s")
    # seam
    first, last = world(sk, clip, 0.0, wrap=False), world(sk, clip, T, wrap=False)
    gap = max(np.linalg.norm(sk.point(first, b, sk.head(b)) - sk.point(last, b, sk.head(b))) for b in sk.order)
    key_ts = sorted({k["time"] for t in clip["tracks"] for k in t["keys"]})
    h = min(np.diff(key_ts)) / 4

    def heads(t):
        w = world(sk, clip, t, wrap=False)
        return np.array([sk.point(w, b, sk.head(b)) for b in sk.order])

    seam_jump = float(np.linalg.norm(((heads(h) - heads(0.0)) - (heads(T) - heads(T - h))) / h, axis=1).max())
    inner = [float(np.linalg.norm(((heads(t + h) - heads(t)) - (heads(t) - heads(t - h))) / h, axis=1).max()) for t in key_ts[1:-1]]
    allowed = max(0.1, 1.05 * max(inner)) if inner else 0.1
    # smooth: no kink in a leg's motion (a toe-off that starts at once, a knee that snaps straight)
    def legs_at(t):
        w = world(sk, clip, t, wrap=False)
        out = [sk.point(w, b, sk.head(b)) for b in ("shin_l", "shin_r", "foot_l", "foot_r")]
        return np.array(out + [sk.point(w, f"toes_{q}", sk.head(f"foot_{q}") + TOE) for q in "lr"])

    labels = ("knee_l", "knee_r", "ankle_l", "ankle_r", "toe_l", "toe_r")
    kink, kink_at = 0.0, ""
    for t in key_ts[1:-1]:
        a, b, c = legs_at(t - h), legs_at(t), legs_at(t + h)
        dv = np.linalg.norm(((c - b) - (b - a)) / h, axis=1)
        if dv.max() > kink:
            kink, kink_at = float(dv.max()), f"{labels[int(np.argmax(dv))]} at {t / T:.2f}"
    res["smooth"] = (kink <= KINK, f"largest leg velocity change at a key {kink:.2f} m/s ({kink_at}; at most {KINK})")
    if clip["name"].startswith(("turn_", "regrip")):
        res.pop("seam", None)
    else:
        res["seam"] = (gap < 0.001 and seam_jump <= allowed, f"pose gap {gap * 1000:.2f} mm, velocity jump {seam_jump:.2f} m/s (at most {allowed:.2f}, the largest change at a key inside)")
    # phase
    if moving:
        mk = clip.get("markers", {})
        want = {"l": 0.0, "r": T / 2}
        errs = []
        ok = "foot_l_down" in mk and "foot_r_down" in mk and abs(mk["foot_l_down"][0]) < 1e-6 and abs(mk["foot_r_down"][0] - T / 2) < 1e-3
        for s in ("l", "r"):
            got = [contact_start.get(s), contact_start.get(s + "_toe")]
            got = [g for g in got if g is not None]
            if not got:
                ok = False
                errs.append("none")
                continue
            e = min(abs((g - want[s] + T / 2) % T - T / 2) / T for g in got)
            errs.append(f"{e * 100:.1f} %")
            ok = ok and e <= 0.03
        res["phase"] = (ok, f"markers {mk or 'none'}; contact vs marker {', '.join(errs)}; normalized {mk.get('foot_l_down', [0])[0] / T:.2f}, {mk.get('foot_r_down', [0])[0] / T:.2f}; cycle {T} s")
    # limits
    worst = limits(sk, clip, plants)
    bad = [f"{k} {v[0]:.0f} ({v[1]}..{v[2]})" for k, v in worst.items() if v[3] > 0]
    res["limits"] = (not bad, "; ".join(bad) if bad else ", ".join(f"{k} {v[0]:.0f}" for k, v in worst.items() if k in ("knee flex", "hip flexion", "hip abduction", "ankle (+ toe up)", "planted knee bent")))
    # legs
    clear = 1.0
    where = ""
    for i, w in enumerate(poses[:: max(1, n // 96)]):
        caps = {}
        for s in ("l", "r"):
            hip, knee, ankle = (sk.point(w, b, sk.head(b)) for b in (f"thigh_{s}", f"shin_{s}", f"foot_{s}"))
            p = sole(sk, w, s)
            heel = sk.point(w, f"foot_{s}", sk.head(f"foot_{s}") + HEEL + np.array([0, 0.035, 0]))
            toe = p["toe"] + np.array([0, 0.035, 0])
            caps[s] = {"thigh": (hip + 0.5 * (knee - hip), knee), "shin": (knee, ankle), "foot": (heel, toe)}
        for a in ("thigh", "shin", "foot"):
            for b in ("thigh", "shin", "foot"):
                d = seg_dist(*caps["l"][a], *caps["r"][b]) - RADII[a] - RADII[b]
                if d < clear:
                    clear, where = d, f"{a}_l/{b}_r"
    res["legs"] = (clear > 0.0, f"closest {where} {clear * 100:+.1f} cm")
    # cross: the left foot stays left of the right one, across the hips
    narrow, wide, at = 1.0, -1.0, 0.0
    for i, w in enumerate(poses[:: max(1, n // 96)]):
        lat = sk.point(w, "thigh_l", sk.head("thigh_l")) - sk.point(w, "thigh_r", sk.head("thigh_r"))
        lat[1] = 0.0
        lat /= np.linalg.norm(lat)
        feet = {s: sole(sk, w, s) | {"ankle": sk.point(w, f"foot_{s}", sk.head(f"foot_{s}"))} for s in ("l", "r")}
        gap = min((feet["l"][k] - feet["r"][k]) @ lat for k in ("ankle", "heel", "toe"))
        if gap < narrow:
            narrow, at = float(gap), i * max(1, n // 96) / n
        wide = max(wide, float((feet["l"]["ankle"] - feet["r"]["ankle"]) @ lat))
    res["cross"] = (narrow >= CROSS, f"narrowest {narrow * 100:+.1f} cm across the hips (at {at:.2f}; at least {CROSS * 100:.0f}), ankles up to {wide * 100:.0f} cm apart")
    return res


def turn_gate(sk, clip, idle):
    """A turn in place starts at idle and ends at idle turned by its angle (the name's)."""
    angle = (1 if "_l_" in clip["name"] else -1) * float(clip["name"].rsplit("_", 1)[1])
    T = clip["duration"]
    a, b = world(sk, clip, 0.0, wrap=False), world(sk, idle, 0.0)
    start = max(np.linalg.norm(sk.point(a, n, sk.head(n)) - sk.point(b, n, sk.head(n))) for n in sk.order)
    end = world(sk, clip, T, wrap=False)
    lat = sk.point(end, "thigh_l", sk.head("thigh_l")) - sk.point(end, "thigh_r", sk.head("thigh_r"))
    yaw = float(np.degrees(np.arctan2(-lat[2], lat[0])))
    c, s_ = np.cos(np.radians(angle)), np.sin(np.radians(angle))
    turned = lambda p: np.array([c * p[0] + s_ * p[2], p[1], -s_ * p[0] + c * p[2]])  # noqa: E731
    feet = max(np.linalg.norm(sk.point(end, f"foot_{q}", sk.head(f"foot_{q}")) - turned(sk.point(b, f"foot_{q}", sk.head(f"foot_{q}")))) for q in "lr")
    ok = start < 0.015 and abs(yaw - angle) < 3.0 and feet < 0.02
    return ok, f"starts {start * 100:.1f} cm from idle; ends with the hips turned {yaw:+.1f} deg (want {angle:+.0f}) and the ankles {feet * 100:.1f} cm from idle turned"


def naive_turn(idle):
    """A turn that spins the hips 80 degrees with the feet riding along: the feet
    slide on the floor and the turn ends short (calibration for slide and turn)."""
    clip = json.loads(json.dumps(idle))
    clip["name"] = "turn_l_90"
    clip["duration"] = 1.0
    for t in clip["tracks"]:
        first = t["keys"][0]
        t["keys"] = [dict(first, time=0.0), dict(first, time=1.0)]
        if t["bone"] == "pelvis":
            t["keys"][1] = dict(first, time=1.0, rotation=[first["rotation"][0], first["rotation"][1] + 80.0, first["rotation"][2]])
    clip.pop("curves", None)
    return clip


def naive(sk, open_loop=False, crossed=False, snap=False):
    """A sine-wave walk with no plant: what the gates must refuse. `crossed`
    swings the thighs in across each other and bends the knees backward."""
    T, n = 1.06, 32
    tracks = []
    for s, ph in (("l", 0.0), ("r", np.pi)):
        keys = {f"thigh_{s}": [], f"shin_{s}": []}
        for i in range(n + 1):
            t = i * T / n
            a = 2 * np.pi * t / (T * (0.9 if open_loop else 1.0)) + ph
            side = 1 if s == "l" else -1
            keys[f"thigh_{s}"].append({"time": t, "rotation": [-25 * np.cos(a), 0, (-22 * side) if crossed else 0]})
            flex = -15 if crossed else 20 * (1 - np.cos(a + 1.2)) + (40 if snap and i == 10 else 0)  # snap: one key bends the knee 40 more
            keys[f"shin_{s}"].append({"time": t, "rotation": [flex, 0, 0]})
        tracks += [{"bone": b, "keys": k} for b, k in keys.items()]
    if not (open_loop or crossed or snap):
        # Plausible overall height and speed but two crests per step. The
        # other naive walks have a fixed head and test the lower bound.
        keys = []
        for i in range(n + 1):
            phase = 4 * np.pi * i / n
            height = -0.013 * np.cos(phase) - 0.004 * np.cos(2 * phase)
            sway = np.cos(2 * np.pi * (i / n - 0.31))
            keys.append({"time": i * T / n, "rotation": [0, 0, 4 * sway], "offset": [0.022 * sway, height, 0]})
        tracks.append({"bone": "pelvis", "keys": keys})
    return {"name": "naive_walk" + ("_open" if open_loop else "") + ("_crossed" if crossed else "") + ("_snap" if snap else ""), "duration": T, "tracks": tracks, "velocity": [0, 0, 1.4],
            "markers": {"foot_l_down": [0.0], "foot_r_down": [T / 2]}}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("clips", nargs="*", default=["assets/anims/humanoid_locomotion.clips", "assets/anims/humanoid_directional.clips"])
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--out", default="genos-debug/soldier/a1/gates.json")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--calibrate", action="store_true")
    mode.add_argument("--fingers", action="store_true")
    args = ap.parse_args()
    for path in [args.skeleton, *args.clips]:
        print(f"{path} mtime {os.path.getmtime(path)}")
    sk = Skeleton(args.skeleton)
    given = [c for p in args.clips for c in json.load(open(p))["clips"]]
    idle = next((c for c in given if c["name"] == "idle"), None)
    clips = [naive(sk), naive(sk, open_loop=True), naive(sk, crossed=True), naive(sk, snap=True)] + ([naive_turn(idle)] if idle else []) if args.calibrate else given
    if args.fingers:
        clips = [c for c in clips if free_hands(c)]
        if not clips:
            ap.error("--fingers found no unarmed locomotion clips")
    gait_of = lambda c: c["name"].rsplit("_", 1)[0] if c["name"].split("_")[-1] in ("f", "fl", "l", "bl", "b", "br", "r", "fr") else c["name"]  # noqa: E731
    report, failed, passed_naive = {}, 0, []
    for c in clips:
        if args.fingers:
            res = {"fingers": finger_gate(sk, c)}
        else:
            res = check_clip(sk, c, gait_of)
        if not args.fingers and c["name"].startswith("turn_"):
            res["turn"] = turn_gate(sk, c, idle) if idle else (False, "no idle clip to compare with")
        report[c["name"]] = {k: {"pass": bool(v[0]), "detail": v[1]} for k, v in res.items()}
        for gate, (ok, detail) in res.items():
            print(f"{c['name']:16s} {gate:7s} {'PASS' if ok else 'FAIL'}  {detail}")
            failed += not ok
            if ok:
                passed_naive.append(f"{c['name']}:{gate}")
    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    json.dump(report, open(args.out, "w"), indent=1)
    if args.calibrate:
        # the closed naive walk loops (its seam passes by design); the open one must fail the seam
        # the crossed walk must fail limits and legs
        expected = {"naive_walk:seam", "naive_walk_open:legs", "naive_walk:legs", "naive_walk:limits", "naive_walk_open:limits", "naive_walk_crossed:seam",
                    "naive_walk:cross", "naive_walk_open:cross",
                    "turn_l_90:limits", "turn_l_90:legs", "turn_l_90:cross",
                    "naive_walk:smooth", "naive_walk_open:smooth", "naive_walk_crossed:smooth", "turn_l_90:smooth",
                    "naive_walk_snap:seam", "naive_walk_snap:limits", "naive_walk_snap:legs", "naive_walk_snap:cross"}
        wrong = [p for p in passed_naive if p not in expected]
        print(("CALIBRATION FAIL: gates passed a naive clip: " + ", ".join(wrong)) if wrong else "CALIBRATION PASS: every gate refuses a naive clip (crouch: straight elbows; pelvis: wide late sway or fixed hips; head: double rise or frozen height; slide, speed, phase: the sine walk; seam: the open loop; limits, legs, cross: the crossed walk; slide, turn: a turn that spins the hips 80 degrees with the feet riding along; smooth: the walk with one key that bends the knees 40 degrees more)")
        sys.exit(1 if wrong else 0)
    print(f"{'PASS' if failed == 0 else 'FAIL'}: {failed} failing gates over {len(clips)} clips; report {args.out}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
