#!/usr/bin/env python3
"""Author the soldier v2 locomotion clip sets (plan docs/plans/soldier-v2.md A1).

Usage (from the repository root):
  python3 -I tools/character/soldier_a1/locomotion.py [--skeleton PATH] [--out DIR] [--walks-only | --crouch-only] [--write]

--skeleton PATH  the shared skeleton (default assets/rigs/humanoid.skeleton)
--out DIR        where the clip sets go without --write
                 (default ./genos-debug/soldier/a1/clips)
--walks-only     regenerate just the free walk cycles on the production rig,
                 preserving the installed sets and all later authoring passes
--crouch-only    regenerate just the crouch walk cycles on the production rig
--write          write assets/anims/humanoid_locomotion.clips and
                 assets/anims/humanoid_directional.clips (each keeps its key)

Every cycle is built from where the feet stand, not from swinging angles:
a planted foot stays put on the ground (which slides back under the in-place
root at the clip's speed) and rolls heel, flat, ball; the swing foot follows
a C1 curve between lift and contact; the pelvis drops (an `offset` key) as far
as the planted legs need to reach, with the knee never straight; two-bone IK
gives the thigh, shin and foot keys. Phase 0 is the left foot's contact in
every cycle; the right foot's is half a cycle later.

Free hands use the project's own relaxed and fist poses in
assets/anims/humanoid_hands.clips. Eight samples per cycle interpolate
the finger rotations with a slight delay from knuckle to fingertip.
"""
import argparse
import json
import os
import secrets
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rig import BALL, HEEL, TOE, Skeleton, axis_angle, between, euler_matrix, matrix_euler, rx, ry, rz  # noqa: E402

ANKLE_Y = 0.08  # the ankle's height over the floor with the foot flat
GAP = 0.12  # the planned narrowest gap between the feet across the hips (the gate wants 6 cm)
# The weapon bone's turn in the right hand that the test upper-body, aim and hand
# clip sets key (assets/test/anims/test_humanoid_*.clips); A3 replaces it with the
# rifle's own grip, and every clip keeps one value.
WEAPON_GRIP = (64.35, -7.69, -60.74)

# speed m/s, cycle s, duty (planted share of a cycle per foot), keys per cycle,
# heel-strike toe-up deg, heel rocker end, heel-off start (shares of stance), toe-off heel-up deg,
# swing lift m, swing peak skew, pelvis cap (m from rest), knee flex at mid-stance over the 5 deg floor,
# pelvis yaw / list / tilt deg, side sway m, chest lean deg, arm swing deg, elbow base deg, elbow swing deg, arm out deg
GAITS = {
    "walk": dict(v=1.4, T=1.0, duty=0.62, n=32, prog=3, window=(0.03, 0.9), reach_from=0.8, hs=16, s1=0.14, s2=0.50, to=48, lift=0.05, skew=(1.2, 1.6), cap=0.0, flex=10,
                 yaw=5, list=4, tilt=3, sway=0.022, lean=3, arm=20, elbow=18, elbow_swing=14, arm_out=9, width=0.085),
    "run": dict(v=3.8, T=0.70, duty=0.32, prog=3, ext=20, rate=90, window=(0.0, 0.98), reach_from=0.8, kick=True, prof=(1.0, 0.5), backward_swing=dict(prof=(0.5, 0.5), reach_until=0.25), n=28, hs=6, s1=0.10, s2=0.36, to=50, lift=0.16, skew=(1.1, 1.2), cap=0.0, flex=25,
                yaw=8, list=5, tilt=4, sway=0.008, lean=8, arm=34, elbow=82, elbow_swing=14, arm_out=12, width=0.07),
    "sprint": dict(v=6.0, T=0.56, duty=0.27, prog=3, ext=20, rate=120, window=(0.0, 0.98), reach_from=0.8, kick=True, prof=(0.8, 0.5), backward_swing=dict(prof=(0.5, 0.5), reach_until=0.25), n=28, hs=4, s1=0.08, s2=0.34, to=52, lift=0.24, skew=(1.1, 1.2), cap=0.0, flex=22,
                   yaw=10, list=4, tilt=6, sway=0.005, lean=14, arm=48, elbow=90, elbow_swing=18, arm_out=10, width=0.065),
    "crouch_walk": dict(v=0.8, T=1.50, duty=0.66, n=36, hs=10, s1=0.14, s2=0.32, to=40, lift=0.06, skew=(1.6, 1.8), ankle_up=44.9, cap=-0.16, flex=0, back=0.12,
                        yaw=4, list=3, tilt=16, sway=0.02, lean=18, arm_bias=14, arm=4, elbow=70, elbow_swing=3, arm_out=12, width=0.11),
}

# name suffix: move angle (+ is the character's left, +X), pelvis yaw toward the movement
DIRECTIONS = {"f": 0, "fl": 45, "l": 90, "bl": 135, "b": 180, "br": -135, "r": -90, "fr": -45}
# Samples between the diagonals and the side-steps (soldier v2 A3): with
# only the 45 and 90 degree samples, the blend at 67.5 degrees mixed a 1.0 s
# cycle with the side-step's 0.55 s one and slid 4.8 cm a contact (112.5: 3.5;
# the half crouch at 67.5: 5.6). A sample there has its own stride and cycle,
# between its neighbours', so each blend partner is close.
EXTRA = {
    "walk": {"l67": 67.5, "l112": 112.5, "r112": -112.5, "r67": -67.5},
    "crouch_walk": {"l67": 67.5, "l112": 112.5, "r112": -112.5, "r67": -67.5},
    # The run needs them too: the animator blends gaits at one angle, so an
    # angle with a walk sample and no run sample plays the walk at run speed.
    "run": {"l67": 67.5, "l112": 112.5, "r112": -112.5, "r67": -67.5},
}
# Per gait, at a movement angle of 0, 45, 90, 135 and 180 degrees (the right side
# mirrors the left): speed m/s, pelvis yaw toward the movement, chest yaw, and the
# share of the sideways angle the feet turn. A soldier side-steps with the hips and
# the rifle forward and the feet apart; the feet never cross. Each foot moves
# speed x cycle in its swing, so in a walk (no flight) the gap between the feet
# opens and closes by speed x cycle x the sideways share: the side-steps are
# slower than the forward walk, or quicker: the sixth value is its own cycle (s),
# so walk_l takes short quick steps (0.55 s) at 0.8 m/s. The animator plays every
# sample on one normalized phase, so clips of different lengths blend in step.
# A run has flights: the fifth value (pair) keeps
# the airborne foot level with the planted one across the hips, so the side run
# can be faster. The diagonals turn the hips part of the way (the run 26, skel3:
# 30 with the swing asked 2.6 degrees more waist twist than the torso chain's 40).
PLAN = {
    "walk": {0: (1.4, 0, 0, 0.5), 45: (1.1, 25, 0, 0.5), 67.5: (0.95, 15, 0, 0.3, 0.0, 0.9), 112.5: (0.95, -12, 0, 0.0, 0.0, 0.7), 90: (0.8, 0, 0, 0.15, 0.0, 0.55), 135: (1.1, -25, 0, 0.5), 180: (1.4, 0, 0, 0.5)},
    "run": {0: (3.8, 0, 0, 0.5), 45: (3.0, 26, 0, 0.5), 67.5: (2.7, 25, 0, 0.3, 0.4), 112.5: (2.6, -12, 0, 0.0, 0.6), 90: (2.4, 0, 0, 0.15, 0.85), 135: (3.0, -26, 0, 0.5), 180: (3.8, 0, 0, 0.5)},
    # Four fifths of the pace with the same planted stride, including the short side steps.
    "crouch_walk": {0: (0.8, 0, 0, 0.5), 45: (0.64, 20, 0, 0.5), 67.5: (0.496, 10, 0, 0.0, 0.0, 1.0), 112.5: (0.48, -12, 0, 0.0, 0.0, 1.25), 90: (0.36, 0, 0, 0.0), 135: (0.64, -25, 0, 0.0), 180: (0.8, 0, 0, 0.5)},
}


def smooth(x):
    x = np.clip(x, 0.0, 1.0)
    return x * x * (3 - 2 * x)


def foot_rot(yaw, pitch):
    """World rotation of a foot turned `yaw` and pitched `pitch` (+ is toe up)."""
    return ry(yaw) @ rx(-pitch)


def stance(s, g, backward):
    """Ankle offset from its flat-foot spot (foot frame) and pitch at stance share s.

    Forward: heel rocker (toe up, turning about the heel), flat, heel-off (turning
    about the ball). Backward is the reverse: land on the ball, flat, lift the toe."""
    if backward:
        s = 1.0 - s
    hs, to = g["hs_eff"], g["to_eff"]
    if s < g["s1"]:
        x = s / g["s1"]
        # walking back, a kick lifts the toe fast at the end of the stance (see heel-off)
        p = hs * ((1 - x) ** 2 if g.get("kick") and backward else 1 - smooth(x))
        return HEEL + rx(-p) @ (-HEEL), p
    if s <= g["s2"]:
        return np.zeros(3), 0.0
    x = (s - g["s2"]) / (1 - g["s2"])
    # with a kick the heel still rises fast at lift (ease in), and the swing carries
    # that speed on; without one the heel comes to rest there
    p = -to * (x * x if g.get("kick") else smooth(x))
    return BALL + rx(-p) @ (-BALL), p


_XS = np.linspace(0.0, 1.0, 2001)
_CDFS = {}


def beta_cdf(x, shape=(0.5, 0.5)):
    """The share of the swing's forward move done at x: the integral of the speed
    profile x^p (1 - x)^q, normalized. p under 1 leaves fast; q over 1 ends gently."""
    if shape not in _CDFS:
        mid = _XS[1:] - 0.5 / 2000
        cdf = np.concatenate([[0.0], np.cumsum(mid ** shape[0] * (1 - mid) ** shape[1])])
        _CDFS[shape] = cdf / cdf[-1]
    return float(np.interp(x, _XS, _CDFS[shape]))


def hermite(p0, v0, p1, v1, tau, x):
    h00 = 2 * x**3 - 3 * x**2 + 1
    h10 = x**3 - 2 * x**2 + x
    h01 = -2 * x**3 + 3 * x**2
    h11 = x**3 - x**2
    return h00 * p0 + h10 * tau * v0 + h01 * p1 + h11 * tau * v1


class Leg:
    def __init__(self, sk, side):
        s = "l" if side > 0 else "r"
        self.names = (f"thigh_{s}", f"shin_{s}", f"foot_{s}", f"toes_{s}")
        h, k, a = (sk.head(n) for n in self.names[:3])
        self.hip, self.thigh, self.shin = h, k - h, a - k
        self.side = side

    def length(self, flex):
        return np.linalg.norm(self.thigh + rx(flex) @ self.shin)

    def within_reach(self, hip, ankle, flex=5.0):
        """Re-plan a swing ankle that the leg reaches only with the knee under `flex`.

        With q = (straight leg length)^2 - (hip to ankle)^2, q is ts * knee^2 near
        a straight knee: a hard clamp of the knee snaps (the knee's rate is
        dq / (2 ts knee)). Below q1 (the knee at `flex`) q eases to 0 as
        q1 * exp(q / q1 - 1), so the knee bends smoothly and never locks. The
        ankle rises to the new distance: a heel kick behind the hip, and a foot
        that comes down from above in front. A stance foot's knee is bent 5
        degrees or more, so the swing meets it at contact unchanged."""
        ts = float(np.linalg.norm(self.thigh) * np.linalg.norm(self.shin))
        full = self.length(0.0)
        q1 = 2 * ts * (1 - np.cos(np.radians(flex)))
        d = ankle - hip
        dist = float(np.linalg.norm(d))
        q = full**2 - dist**2
        if q >= q1:
            return ankle
        want = np.sqrt(full**2 - q1 * np.exp(q / q1 - 1))
        dh = float(np.hypot(d[0], d[2]))
        if dh >= want:
            return hip + d * (want / dist)
        return np.array([ankle[0], hip[1] - np.sqrt(want**2 - dh**2), ankle[2]])

    def solve(self, hip, ankle, pole, floor=2.0):
        """Thigh world rotation and knee flex putting the ankle at `ankle`; returns the miss too."""
        d = np.linalg.norm(ankle - hip)
        lo, hi = floor, 170.0
        if self.length(lo) < d:
            flex = lo
        else:
            for _ in range(60):
                mid = 0.5 * (lo + hi)
                lo, hi = (mid, hi) if self.length(mid) > d else (lo, mid)
            flex = 0.5 * (lo + hi)
        v = self.thigh + rx(flex) @ self.shin
        e1 = v / np.linalg.norm(v)
        e2 = np.array([0.0, 0.0, 1.0]) - e1[2] * e1
        e2 /= np.linalg.norm(e2)
        f1 = (ankle - hip) / np.linalg.norm(ankle - hip)
        f2 = pole - (pole @ f1) * f1
        f2 /= np.linalg.norm(f2)
        e = np.column_stack([e1, e2, np.cross(e1, e2)])
        f = np.column_stack([f1, f2, np.cross(f1, f2)])
        rt = f @ e.T
        reached = hip + rt @ v
        return rt, flex, float(np.linalg.norm(reached - ankle))


def lowpass(y, keep):
    """Keep the first `keep` harmonics of a periodic sequence (no end sample)."""
    f = np.fft.rfft(y)
    f[keep + 1:] = 0
    return np.fft.irfft(f, len(y))


class Builder:
    def __init__(self, sk):
        self.sk = sk
        self.legs = {1: Leg(sk, 1), -1: Leg(sk, -1)}
        self.pelvis_head = sk.head("pelvis")
        ua, fa = sk.head("upper_arm_l"), sk.head("forearm_l")
        self.ua_dir = (fa - ua) / np.linalg.norm(fa - ua)

    # -- feet -------------------------------------------------------------
    def foot(self, g, side, t):
        """Root-frame ankle, foot and toes world rotations, planted flag and stance share."""
        T, v, m = g["T"], g["v"], g["m"]
        phase = 0.0 if side > 0 else 0.5
        u = (t / T - phase) % 1.0
        yaw = g["feet"][side][2] if "feet" in g else g["psi0"] + g["foot_turn"] + side * g["toe_out"]
        ryaw = ry(yaw)
        base = g["base"][side]
        beta = g["duty"]
        flat_mid = g["fm"]
        if v == 0.0:
            return base + np.array([0, ANKLE_Y, 0]), foot_rot(yaw, 0), foot_rot(yaw, 0), True, 0.5
        if u < beta:
            s = u / beta
            rel, p = stance(s, g, g["backward"])
            ankle = base + np.array([0, ANKLE_Y, 0]) + v * m * (beta * T * (flat_mid - s)) + ryaw @ rel
            rf = foot_rot(yaw, p)
            rt = rf if p > 0 else foot_rot(yaw, 0)
            return ankle, rf, rt, True, s
        # swing: from lift (stance share 1) to the next contact (stance share 0)
        sig = (u - beta) / (1 - beta)
        tau = (1 - beta) * T
        rel1, p1 = stance(1.0, g, g["backward"])
        rel0, p0 = stance(0.0, g, g["backward"])
        a0 = base + np.array([0, ANKLE_Y, 0]) + v * m * (beta * T * (flat_mid - 1.0)) + ryaw @ rel1
        a1 = base + np.array([0, ANKLE_Y, 0]) + v * m * (beta * T * flat_mid) + ryaw @ rel0
        # In the ground's frame the foot leaves and lands at rest, so the ankle's
        # velocity is continuous at lift and contact; the ground slides back under
        # the root. The forward move waits for the lift at the start (a walk) and ends
        # before the set-down, so no sole point drifts near the floor. A run's foot
        # leaves fast (a beta(1.5, 1.5) speed profile), or it trails far behind the hip, and keeps
        # its speed until late, or it swings far ahead of the knee and comes back.
        start, end = g.get("window", (0.06, 0.92))
        x = float(np.clip((sig - start) / (end - start), 0.0, 1.0))
        prog = x**3 * (10 - 15 * x + 6 * x**2) if g.get("prog", 5) == 5 else beta_cdf(x, g.get("prof", (0.5, 0.5)))
        ankle = a0 + (a1 + v * m * tau - a0) * prog - v * m * tau * sig
        a, b = g["skew"]
        peak = (a / (a + b)) ** a * (b / (a + b)) ** b
        ankle = ankle + np.array([0, g["lift"], 0]) * (sig**a * (1 - sig) ** b / peak)
        ankle = ankle + g["lat"] * side * g["detour"] * 4 * sig * (1 - sig)
        pitch = p1 + (p0 - p1) * smooth(sig)
        if g.get("kick"):
            # the swing starts at the speed the heel-off ends with (the ankle turning
            # about the ball), and that speed fades out: no jump in speed at toe-off
            eps = 1e-4
            rel_e, p_e = stance(1.0 - eps, g, g["backward"])
            rate = 1.0 / (eps * beta * T)
            hump = sig * (1 - sig) ** 2 * tau
            ankle = ankle + ryaw @ (rel1 - rel_e) * rate * hump
            pitch = pitch + (p1 - p_e) * rate * hump
        k = g.get("pair", 0.0)
        if k > 0 and beta < 0.5:
            # A running side-step: across the hips the airborne foot keeps pace with the
            # planted one (ground-still) and both move together in the flights, so the
            # gap between the feet opens and closes by (1 - k) of a free swing's.
            lat = g["lat"]
            v_lat = v * float(m @ lat)
            f_len = (0.5 - beta) * T
            t_s = sig * tau

            def ease(x):
                x = min(max(x, 0.0), f_len)
                return x / f_len - np.sin(2 * np.pi * x / f_len) / (2 * np.pi)

            paired = float(a0 @ lat) - v_lat * t_s + 0.5 * v_lat * T * (ease(t_s) + ease(t_s - f_len - beta * T))
            ankle = ankle + lat * k * (paired - float(ankle @ lat))
        # the toes leave the ground bent up, and straighten by 40 % of the swing
        rf = foot_rot(yaw, pitch)
        bend = min(0.0, pitch)  # flat on the floor while the foot points down
        lim = -g["to_eff"]
        if bend < lim:  # past the heel-off's bend the toes turn with the foot (soft, C1)
            bend = lim - 10.0 * np.tanh((lim - bend) / 10.0)
        rt = rf @ rx(bend)
        return ankle, rf, rt, False, sig

    # -- one clip ---------------------------------------------------------
    def clip(self, name, gait, angle, psi0, idle=None, chest=0.0, speed=None, turn=0.5, pair=0.0, cycle=None):
        g = dict(GAITS[gait]) if idle is None else dict(idle)
        if speed is not None:
            g["v"] = speed
        if cycle is not None:
            g["T"] = cycle
        g["pair"] = pair
        a = np.radians(angle)
        g["m"] = np.array([np.sin(a), 0.0, np.cos(a)])
        if gait == "walk" and name.startswith("walk_"):
            g.update(sway=0.016, list=3.0, early_drop=True)
            # Clear both thighs on forward diagonals, just the trailing
            # hand going back. Fade to zero at the cardinal steps.
            if 90 < abs(angle) < 180:
                g["arm_clearance"] = 3.0 * np.sin(2 * a)
            elif 0 < abs(angle) < 90:
                g["arm_out"] += 2.5 * abs(np.sin(2 * a))
        g["psi0"] = psi0
        g["chest"] = chest
        hip_fwd = ry(psi0) @ np.array([0, 0, 1.0])
        hip_lat = ry(psi0) @ np.array([1.0, 0, 0])
        g["lat"] = hip_lat
        c = float(g["m"] @ hip_fwd) if g["v"] > 0 else 1.0
        g["backward"] = c < 0
        if g["backward"]:
            g.update(g.get("backward_swing", {}))
        # The rocker fades out toward a side-step (c = 0), where the heel-first
        # and the ball-first contacts meet: the 90 and 112.5 degree samples blend
        # without the foot pitch changing sign (it jumped 2.2 degrees a tick).
        k = (0.45 + 0.55 * abs(c)) * (0.3 + 0.7 * min(1.0, abs(c)))
        g["hs_eff"], g["to_eff"] = g["hs"] * k, g["to"] * k
        if g["backward"]:
            # walking back the foot lands on the ball and lifts the toe last; both smaller
            g["hs_eff"], g["to_eff"] = 0.6 * g["hs_eff"], 0.6 * g["to_eff"]
        side_share = abs(float(g["m"] @ hip_lat)) if g["v"] > 0 else 0.0
        # the feet turn part of the way toward a sideways movement in the hips' frame
        g["foot_turn"] = turn * float(np.degrees(np.arcsin(np.clip(g["m"] @ hip_lat, -1, 1)))) * (1 if c >= 0 else -1) if g["v"] > 0 else 0.0
        g.setdefault("toe_out", 5.0)
        width = g["width"] + 0.08 * side_share
        stagger = g.get("stagger", 0.0)
        g["base"] = {s: width * s * hip_lat + stagger * s * hip_fwd for s in (1, -1)}
        if "feet" in g:  # a still stance placed in the root's frame (the rifle stance: x left, z toward the target)
            g["base"] = {s: np.array([g["feet"][s][0], 0.0, g["feet"][s][1]]) for s in (1, -1)}
        g["detour"] = 0.04 * side_share
        T = g["T"]
        n = int(round(T * g.get("rate", 60)))  # keys a second: at least the 60 Hz sim tick; more where the sole turns fast
        times = np.arange(n) * T / n
        w = 2 * np.pi / T
        t_ml = g.get("duty", 0.5) * T / 2  # the left foot's mid-stance
        cs = c

        for _ in range(3 if g["v"] > 0 else 1):
            best = None
            for fm in np.linspace(0.15, 0.85, 29) if g["v"] > 0 else [0.5]:
                g["fm"] = fm
                frames = self.frames(g, times, w, t_ml, cs, hip_lat, idle)
                ymax, ext = self.reach(g, frames)
                score = ymax.min() - 0.01 * max(0.0, ext - g.get("ext", 26.0) + (4.0 if g["backward"] and g["v"] > 3 else 0.0))
                if best is None or score > best[0]:
                    best = (score, fm, frames, ymax)
            _, g["fm"], frames, ymax = best
            # The feet never cross: across the hips the left heel, ankle and toe stay
            # GAP left of the right ones. Each foot's path moves with its base, so widen
            # the bases by half of what is missing and plan again.
            narrow = min(self.gap(f, hip_lat) for f in frames)
            if narrow >= GAP - 0.002:
                break
            width += (GAP - narrow) / 2
            g["base"] = {s: width * s * hip_lat + stagger * s * hip_fwd for s in (1, -1)}
        g["narrow"] = narrow if g["v"] > 0 else None
        # Following each peak of the reach limit as support changes
        # used to give the head a second bounce on each step.
        # Keep stride asymmetry and step cadence, then fit the smooth curve
        # under every reach limit before solving the knees and foot plants.
        if gait == "walk" and name.startswith("walk_"):
            y = lowpass(ymax, 2)
            # Limit acceleration on faster side steps (height scales with T²).
            span = 0.032 * min(1.0, g["T"] ** 2)
            y = y.mean() + (y - y.mean()) * min(1.0, span / max(np.ptp(y), 1e-8))
            # Small compensatory nod towards a virtual point ahead during
            # brisk walking. The existing neck split shares the rotation.
            response = smooth((g["v"] - 1.1) / 0.3)
            for f, dy in zip(frames, y - y.mean()):
                f["nod"] = response * np.degrees(np.arctan2(dy, 1.4))
        else:
            y = lowpass(ymax, g.get("harmonics", 6))
        y -= max(0.0, float(np.max(y - ymax)))
        for f, yi in zip(frames, y):
            f["off"] = f["off"] + np.array([0, yi, 0])
        g["cs"] = cs
        return self.keys(name, g, frames, y, w, psi0, idle)

    @staticmethod
    def gap(f, lat):
        """The narrowest of the heel, ankle and toe gaps across the hips in a frame."""
        (al, fl, _, _, _), (ar, fr, _, _, _) = f["feet"][1], f["feet"][-1]
        return min(float((al - ar) @ lat), float((al + fl @ HEEL - ar - fr @ HEEL) @ lat), float((al + fl @ TOE - ar - fr @ TOE) @ lat))

    def frames(self, g, times, w, t_ml, cs, hip_lat, idle):
        psi0 = g["psi0"]
        frames = []
        for t in times:
            f = {"t": t}
            f["psi"] = psi0 - g["yaw"] * cs * np.cos(w * t)
            f["list"] = g["list"] * np.cos(w * (t - t_ml))
            if g.get("early_drop"):
                # The swing side dips early and recovers before the hips
                # finish transferring weight. Keep both contacts level.
                phase = w * t
                f["list"] = g["list"] * np.sin(phase + 0.5 * np.sin(phase) ** 2)
            f["tilt"] = g["tilt"] + 1.5 * np.cos(2 * w * t) * (g["v"] > 0)
            if idle is not None:
                f["psi"] = psi0 + g["yaw"] * np.sin(w * t)
                f["tilt"] = g["tilt"]
            f["rp"] = ry(f["psi"]) @ rz(f["list"]) @ rx(f["tilt"])
            if "pelvis_turn" in g:  # aim_idle: the test aim pose's root and pelvis turn
                f["rp"] = ry(f["psi"] - psi0) @ g["pelvis_turn"]
            sway = g["sway"] * np.cos(w * (t - t_ml))
            f["off"] = sway * hip_lat - g.get("back", 0.0) * (ry(psi0) @ np.array([0, 0, 1.0]))
            f["feet"] = {s: self.foot(g, s, t) for s in (1, -1)}
            frames.append(f)
        return frames

    def reach(self, g, frames):
        """Per frame, the highest pelvis offset at which every leg reaches its ankle:
        a planted knee bent at least 5 degrees (more at mid-stance), a swing knee 2."""
        ymax = np.full(len(frames), g["cap"])
        ext = 0.0
        for i, f in enumerate(frames):
            for s, leg in self.legs.items():
                ankle, _, _, planted, sh = f["feet"][s]
                give = g["flex"] * (0.5 if g["backward"] else 1.0)
                if not planted and g.get("reach_until", -1.0) < sh < g.get("reach_from", 2.0):
                    # Early in the swing a foot out of reach is lifted (within_reach): lowering
                    # the pelvis for the whole swing crouched the gait.
                    continue
                # a run lands with the knee bent (cflex), so the leg reaching forward late in
                # the swing, just before contact, is in reach at the same pelvis height
                flex = 5.0 + give * np.sin(np.pi * sh) + g.get("cflex", 0.0) * (1 - smooth(sh / 0.4)) if planted else 5.0
                hip = f["rp"] @ (leg.hip - self.pelvis_head) + self.pelvis_head + f["off"]
                dh = np.hypot(*(ankle - hip)[[0, 2]])
                reach = leg.length(flex)
                top = ankle[1] + np.sqrt(max(reach**2 - dh**2, 0.0)) - hip[1] if dh < reach else -1.0
                ymax[i] = min(ymax[i], top - 0.002)
                d = f["rp"].T @ (ankle - hip)
                ext = max(ext, float(np.degrees(np.arctan2(-d[2], -d[1]))))  # the leg behind the hip
        return ymax, ext

    def keys(self, name, g, frames, y, w, psi0, idle):
        T, cs = g["T"], g["cs"]

        tracks = {b: [] for b in ("pelvis", "spine", "chest", "neck", "head", "upper_arm_l", "forearm_l", "upper_arm_r", "forearm_r",
                                  "thigh_l", "shin_l", "foot_l", "toes_l", "thigh_r", "shin_r", "foot_r", "toes_r", "weapon")}
        stats = {"miss": 0.0, "knee_contact_min": 180.0, "pelvis_y": (float(y.min()), float(y.max())), "narrow": g.get("narrow"), "v": g["v"]}
        for i, f in enumerate(frames):
            t = f["t"]
            rp = f["rp"]
            keys = {"pelvis": (rp, f["off"])}
            # trunk: the chest stays forward and counters the pelvis's swing; the head stays level
            rc = ry(g["chest"] - 0.45 * (f["psi"] - psi0)) @ rz(-0.5 * f["list"]) @ rx(g["lean"] + 0.5 * np.cos(2 * w * t) * (g["v"] > 0))
            if idle is not None:
                rc = ry(-0.6 * (f["psi"] - psi0)) @ rx(g["lean"] + g.get("breath", 0.0) * np.sin(w * t * g.get("breaths", 1)))
            rh = rx(0.3 * g["lean"] + f.get("nod", 0.0))
            if "chest_yaw" in f:  # a turn in place: the head and chest lead the hips
                rc = ry(f["chest_yaw"]) @ rx(g["lean"] + g.get("breath", 0.0) * np.sin(w * t))
                rh = ry(f["head_yaw"]) @ rh
            rs = rp @ half(rp.T @ rc)
            rn = rc @ half(rc.T @ rh)
            keys["spine"] = rp.T @ rs
            keys["chest"] = rs.T @ rc
            keys["neck"] = rc.T @ rn
            keys["head"] = rn.T @ rh
            # arms swing against the legs
            for s in (1, -1):
                sn = "l" if s > 0 else "r"
                swing = -s * g["arm"] * cs * np.cos(w * t) if idle is None else g["arm"] + 1.5 * np.sin(w * t + s)
                out = np.radians(g["arm_out"] + max(0, s * g.get("arm_clearance", 0)))
                # The crouch keeps the forearms lifted even at mid-swing.
                want = rx(-swing - g.get("arm_bias", 0.0)) @ np.array([s * np.sin(out), -np.cos(out), 0.0])
                rest = self.ua_dir * np.array([s, 1, 1])
                rua = rc @ between(rest, want)
                elbow = g["elbow"] + g["elbow_swing"] * (swing / g["arm"] if g["arm"] else 0.0)
                axis = np.cross(rest, [0, 0, 1.0])
                rfa = axis_angle(axis, elbow)
                keys[f"upper_arm_{sn}"] = rc.T @ rua
                keys[f"forearm_{sn}"] = rfa
            # legs
            for s, leg in self.legs.items():
                ankle, rf, rtoe, planted, sh = f["feet"][s]
                hip = rp @ (leg.hip - self.pelvis_head) + self.pelvis_head + f["off"]
                pole = f["pole"][s] if "pole" in f else ry(psi0 + g["foot_turn"] + s * g["toe_out"]) @ np.array([0, 0, 1.0])
                if not planted:
                    planned = ankle
                    ankle = leg.within_reach(hip, ankle)
                    stats["short"] = max(stats.get("short", 0.0), float(np.linalg.norm(ankle - planned)))
                rt, flex, miss = leg.solve(hip, ankle, pole)
                stats["miss"] = max(stats["miss"], miss)
                if not planted and (sh < 0.15 or sh > 0.85):
                    stats["miss_ends"] = max(stats.get("miss_ends", 0.0), miss)
                if planted:
                    stats["knee_contact_min"] = min(stats["knee_contact_min"], flex)
                th, sh_, ft, to = leg.names
                keys[th] = rp.T @ rt
                keys[sh_] = rx(flex)
                local = (rt @ rx(flex)).T @ rf
                if not planted:
                    # in the air the foot keeps within the ankle's range of the shin (-40 to 25;
                    # a crouch's shin leans far forward, so its foot may bend up to 45)
                    fwd = local @ np.array([0, 0, 1.0])
                    pitch = float(np.degrees(np.arctan2(fwd[1], fwd[2])))
                    local = rx(-(np.clip(pitch, -40.0, g.get("ankle_up", 25.0)) - pitch)) @ local
                keys[ft] = local
                keys[to] = rf.T @ rtoe
            # the weapon bone holds the grip every upper-body clip uses, so a layer that
            # blends in over the walk does not turn the weapon in the hand
            keys["weapon"] = euler_matrix(WEAPON_GRIP)
            for b, val in keys.items():
                r, off = val if isinstance(val, tuple) else (val, None)
                key = {"time": round(float(t), 5), "rotation": matrix_euler(r)}
                if off is not None:
                    key["offset"] = off
                tracks[b].append(key)
        out_tracks = []
        for b, keys in tracks.items():
            prev = None
            for kk in keys:  # keep the Euler angles continuous: the kernel interpolates each angle
                if prev is not None:
                    kk["rotation"] = prev + (kk["rotation"] - prev + 180.0) % 360.0 - 180.0
                prev = kk["rotation"]
            if not g.get("one_shot"):
                end = dict(keys[0])
                end["time"] = round(T, 5)
                if np.max(np.abs(keys[-1]["rotation"] - keys[0]["rotation"])) > 90:
                    raise SystemExit(f"{name}: {b} winds a full turn over the cycle")
                keys.append(end)  # the last key is the first: a seamless loop
            out_tracks.append({"bone": b, "keys": [fmt(kk) for kk in keys]})
        clip = {"name": name, "duration": round(T, 5), "tracks": out_tracks}
        if g["v"] > 0:
            clip["velocity"] = [round(float(x), 4) for x in g["v"] * g["m"]]
            clip["markers"] = {"foot_l_down": [0.0], "foot_r_down": [round(T / 2, 5)]}
        return clip, stats


def step_path(p0, p1, x, lift):
    """A foot's step from p0 to p1 at step share x (0 to 1): quintic in the floor
    plane (it leaves and lands at rest) and a sin^2 lift."""
    e = x**3 * (10 - 15 * x + 6 * x**2)
    return p0 + (p1 - p0) * e + np.array([0.0, lift * np.sin(np.pi * x) ** 2, 0.0]), e


def turn_clip(b, name, turn, g, T=1.1):
    """A turn in place of `turn` degrees (+ is left) from `g`'s stance (idle or aim_idle).

    The head leads, then the chest, then the hips; the feet step three times: the
    foot on the side of the turn opens half way, the other foot comes round, and the
    first foot settles. Each step leaves and lands at rest, one foot at a time, and
    the hips shift over the planted foot. The clip ends in the stance turned by
    `turn` about the root (the engine does not take the turn from the clip as root
    motion yet: issue #530)."""
    g = dict(g)
    g["one_shot"] = True
    g["T"] = T
    g["m"] = np.array([0.0, 0.0, 1.0])
    g["psi0"] = 0.0
    g["chest"] = 0.0
    g["foot_turn"] = 0.0
    g["lat"] = np.array([1.0, 0, 0])
    g.setdefault("toe_out", 5.0)
    g["cs"] = 1.0
    lead = 1 if turn > 0 else -1
    n = int(round(T * 60))
    times = np.arange(n + 1) * T / n
    w = 2 * np.pi / T
    base = {s: g["width"] * s * np.array([1.0, 0, 0]) + g.get("stagger", 0.0) * s * np.array([0, 0, 1.0]) for s in (1, -1)}
    yaw0 = {s: s * g["toe_out"] + g.get("foot_yaw", {}).get(s, 0.0) for s in (1, -1)}
    ank = {s: base[s] + np.array([0, ANKLE_Y, 0]) for s in (1, -1)}
    # (foot, start share, end share, from turn share, to turn share)
    steps = [(lead, 0.12, 0.42, 0.0, 0.5), (-lead, 0.42, 0.74, 0.0, 1.0), (lead, 0.74, 0.96, 0.5, 1.0)]
    frames = []
    for t in times:
        u = t / T
        f = {"t": t, "list": 0.0, "tilt": g["tilt"]}
        f["head_yaw"] = turn * smooth(u / 0.55)
        f["chest_yaw"] = turn * smooth((u - 0.05) / 0.7)
        f["psi"] = turn * smooth((u - 0.12) / 0.8)
        f["rp"] = ry(f["psi"]) @ rx(g["tilt"])
        feet, support = {}, []
        for s in (1, -1):
            share = 0.0
            pos = ank[s]
            air = False
            sh = 0.5
            for foot, a, e, k0, k1 in steps:
                if foot != s:
                    continue
                if u >= e:
                    share = k1
                elif u > a:
                    x = (u - a) / (e - a)
                    p_from = ry(turn * k0) @ ank[s]
                    p_to = ry(turn * k1) @ ank[s]
                    pos, ee = step_path(p_from, p_to, x, 0.07)
                    share = k0 + (k1 - k0) * ee
                    air, sh = True, x
                    break
            if not air:
                pos = ry(turn * share) @ ank[s]
            else:
                support.append(-s)
            r = foot_rot(turn * share + yaw0[s], 0.0)
            feet[s] = (pos, r, r, not air, sh)
        f["feet"] = feet
        f["pole"] = {q: feet[q][1] @ np.array([0, 0, 1.0]) for q in (1, -1)}
        # the hips sit between the feet, and shift toward the planted foot in a step
        mid = 0.5 * (feet[1][0] + feet[-1][0])
        shift = np.zeros(3)
        for foot, a, e, _, _ in steps:
            if a - 0.06 < u < e + 0.06:
                k = np.sin(np.pi * np.clip((u - a + 0.06) / (e - a + 0.12), 0, 1)) ** 2
                shift = shift + 0.45 * k * (feet[-foot][0] - mid)
        f["off"] = np.array([mid[0] + shift[0], g["cap"], mid[2] + shift[2]]) - g.get("back", 0.0) * (ry(f["psi"]) @ np.array([0, 0, 1.0]))
        frames.append(f)
    y = np.array([fr["off"][1] for fr in frames])
    return b.keys(name, g, frames, y, w, 0.0, g)


def half(r):
    """Half of rotation r (same axis, half the angle)."""
    ang = np.degrees(np.arccos(np.clip((np.trace(r) - 1) / 2, -1, 1)))
    if ang < 1e-9:
        return np.eye(3)
    axis = np.array([r[2, 1] - r[1, 2], r[0, 2] - r[2, 0], r[1, 0] - r[0, 1]])
    return axis_angle(axis, ang / 2)


def fmt(k):
    out = {"time": k["time"], "rotation": [round(float(x), 4) for x in k["rotation"]]}
    if "offset" in k:
        out["offset"] = [round(float(x), 5) for x in k["offset"]]
    return out


def plant_curves(sk, clip, samples=None):
    """foot_*_plant from the ankle height: 1 within 4 cm of its lowest, 0 from 6 cm (ANIMATION.md)."""
    from rig import sample
    d = clip["duration"]
    keys_t = [k["time"] for k in clip["tracks"][0]["keys"]]
    out = {}
    for s in ("l", "r"):
        hs = [sk.point(sample(sk, clip, t), f"foot_{s}", sk.head(f"foot_{s}"))[1] for t in keys_t]
        lo = min(hs)
        vals = [float(np.clip((0.06 - (h - lo)) / 0.02, 0.0, 1.0)) for h in hs]
        vals[-1] = vals[0]
        out[f"foot_{s}_plant"] = [[round(t, 5), round(v, 3)] for t, v in zip(keys_t, vals)]
    return out


IDLES = {
    "idle": dict(v=0.0, T=3.2, n=32, duty=1.0, cap=-0.012, flex=0, yaw=1.0, list=1.0, tilt=2, sway=0.012, lean=1, breath=1.0, breaths=1,
                 arm=2, elbow=14, elbow_swing=0, arm_out=8, width=0.11, stagger=0.0, hs=0, to=0, s1=0.1, s2=0.9, lift=0, skew=(2, 2), toe_out=7),
    "aim_idle": dict(v=0.0, T=2.0, n=32, duty=1.0, cap=-0.03, flex=0, yaw=0.4, list=0.8, tilt=0, sway=0.01, lean=0, breath=0.0, breaths=1,
                     arm=2, elbow=14, elbow_swing=0, arm_out=8, width=0.12, stagger=0.10, hs=0, to=0, s1=0.1, s2=0.9, lift=0, skew=(2, 2), toe_out=14),
    "crouch_idle": dict(v=0.0, T=2.4, n=24, duty=1.0, cap=-0.22, flex=0, back=0.13, yaw=1.0, list=1.0, tilt=18, sway=0.01, lean=20, breath=1.0, breaths=1,
                        arm=14, elbow=48, elbow_swing=0, arm_out=12, width=0.13, stagger=0.06, hs=0, to=0, s1=0.1, s2=0.9, lift=0, skew=(2, 2), toe_out=10),
}


UPPER = ("spine", "chest", "neck", "head", "clavicle_l", "clavicle_r", "upper_arm_l", "upper_arm_r", "forearm_l", "forearm_r", "hand_l", "hand_r", "weapon")
AIM_SOURCE = "assets/test/anims/test_humanoid_locomotion.clips"


# The rifle stance's hip turn (degrees, - is to the right): TC 3-22.9 blades the
# feet and hips toward the support side, so the hips take most of the aim's
# turn and the waist (between the belt and the rigid plate carrier) little.
# The pistol's isosceles stance is square.
AIM_STANCE_YAW = -26.0
# The rifle stance's feet in the root's frame (A7, the user's three reference
# photos): (x left, z toward the target, heading + left) of each ankle. The
# left foot 28 cm ahead and 30 cm left of the right (gates body.py STAGGER
# 20 to 40, WIDTH 25 to 40), pointing 8 degrees right of the target line
# (FRONT_FOOT_MAX 15); the right foot turned out 45 (REAR_FOOT 35 to 55).
# The old stance (width 0.12 and stagger 0.10 across and along the hips'
# 32 degree turn) put the ankles 9.8 cm apart across the target line.
AIM_FEET = {1: (0.15, 0.14, -8.0), -1: (-0.15, -0.14, -45.0)}
PISTOL_STANCE_YAW = -4.0
# The aim walk's hips: turned with the aim stance.
AIM_WALK_YAW = -22.0  # A7: the engine's blend of the wide aim stance into the aim walk slid 2.0, 1.8 and 1.6 cm at -45 and 135 with the hips at 32, 28 and 26; the chest turns to the shoulder line's 30
# More aim walk samples: next to the forward and back ones the hips' turn puts
# a diagonal step beside a side-step (the blend at 22.5 degrees slid 2.6 cm).
AIM_EXTRA = {"l22": 22.5, "r22": -22.5, "l157": 157.5, "r157": -157.5}
AIM_WALK_SPEED = 0.8  # of the walk's speed: shorter steps keep the pelvis drop of the square walk (at 1.0 it dropped 17 cm)
AIM_WALK_CYCLE = 0.8  # of the sample's cycle: quicker, shorter steps (at 0.85 to 1.1 a side-step slid 1.02 to 1.09 cm a contact)


def aim_idle_clip(b, name="aim_idle", stance_yaw=AIM_STANCE_YAW, **legs):
    """aim_idle: the rifle-ready stance every upper-body layer starts and ends at.

    The upper body (spine to hands and the weapon) is the test aim pose, which the
    aim offset, fire and reload clips are made against; its root pitch and pelvis
    pitch become the pelvis's world turn here, turned to `stance_yaw`. The legs
    are new: a bladed stance, knees bent, both feet planted, a slow weight
    shift. `legs` replaces IDLES["aim_idle"] values: `feet` (AIM_FEET, the
    rifle) places each ankle and its heading in the root's frame (the left
    foot 28 cm ahead and 30 cm left of the right, toward the target; the
    right turned out 45), the pistol's square stance gives width, stagger
    and toe_out across the hips."""
    src = next(c for c in json.load(open(AIM_SOURCE))["clips"] if c["name"] == "aim_idle")
    first = {t["bone"]: t["keys"][0]["rotation"] for t in src["tracks"]}
    g = dict(IDLES["aim_idle"], **legs)
    turn = euler_matrix(first["root"]) @ euler_matrix(first["pelvis"])
    src_yaw = float(np.degrees(np.arctan2(turn[0, 2], turn[2, 2])))
    g["pelvis_turn"] = ry(stance_yaw - src_yaw) @ turn
    g["T"] = src["duration"]
    psi0 = float(np.degrees(np.arctan2(g["pelvis_turn"][0, 2], g["pelvis_turn"][2, 2])))
    clip, st = b.clip(name, None, 0, psi0, idle=g)
    keep = [t for t in clip["tracks"] if t["bone"] not in UPPER]
    clip["tracks"] = keep + [t for t in src["tracks"] if t["bone"] in UPPER]
    return clip, st


def clip_set(sk, clips, key):
    return {"format": "genos-clip-set", "version": 1, "key": key, "skeleton": {"path": "assets/rigs/humanoid.skeleton", "key": sk.key}, "clips": clips}


def existing_key(path):
    try:
        return json.load(open(path))["key"]
    except (OSError, KeyError, ValueError):
        return secrets.token_hex(8)


def free_fingers(clip, poses):
    """Curl slightly behind each arm swing, with the smaller fingers trailing."""
    name = clip["name"]
    if name.startswith(("run", "sprint")):
        curl, swing = 0.20, 0.060
    elif name.startswith(("walk", "crouch_walk")):
        curl, swing = 0.055, 0.040
    elif name in ("idle", "crouch_idle", "turn_l_90", "turn_r_90"):
        curl, swing = 0.04, 0.014
    else:
        return

    # The arms reverse on back steps. A side step retains a small pulse
    # with the weight transfer even where the arm swing passes through zero.
    x, _, z = clip.get("velocity", [0, 0, 0])
    forward = z / np.hypot(x, z) if x or z else 1.0
    for side, sign in (("l", -1), ("r", 1)):
        for bone, relaxed in poses["relaxed_" + side].items():
            digit, joint, _ = bone.split("_")
            order = {"thumb": 0, "index": 0, "middle": 1, "ring": 2, "pinky": 3}[digit]
            delay = 0.025 + 0.012 * order + 0.008 * (int(joint) - 1)
            delta = poses["fist_" + side][bone] - relaxed
            keys = []
            for i in range(8):
                phase = 2 * np.pi * (i / 8 - delay)
                pulse = forward * np.cos(phase) + 0.45 * (1 - abs(forward)) * np.sin(phase)
                weight = curl + 0.021 * order + sign * swing * pulse
                keys.append(fmt({"time": round(clip["duration"] * i / 8, 5), "rotation": relaxed + weight * delta}))
            keys.append(dict(keys[0], time=clip["duration"]))
            clip["tracks"].append({"bone": bone, "keys": keys})


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--out", default="genos-debug/soldier/a1/clips")
    partial = ap.add_mutually_exclusive_group()
    partial.add_argument("--walks-only", action="store_true")
    partial.add_argument("--crouch-only", action="store_true")
    ap.add_argument("--write", action="store_true")
    args = ap.parse_args()
    sk = Skeleton(args.skeleton)
    b = Builder(sk)
    loco, direc = [], []
    report = []
    hands = json.load(open("assets/anims/humanoid_hands.clips"))
    poses = {c["name"]: {t["bone"]: np.array(t["keys"][0]["rotation"]) for t in c["tracks"]} for c in hands["clips"]}

    def add(dest, name, *a, **kw):
        add_made(dest, name, b.clip(name, *a, **kw))

    def add_made(dest, name, made):
        clip, st = made
        clip["curves"] = plant_curves(sk, clip)
        free_fingers(clip, poses)
        dest.append(clip)
        plant = np.mean([v for _, v in clip["curves"]["foot_l_plant"][:-1]])
        report.append(f"{name:16s} ankle miss {st['miss'] * 100:5.2f} cm  knee in contact >= {st['knee_contact_min']:5.1f} deg  pelvis y {st['pelvis_y'][0]:+.3f}..{st['pelvis_y'][1]:+.3f} m  swing short {st.get('short', 0) * 100:4.1f} cm  left planted {plant * 100:3.0f} %" + (f"  {st['v']:.2f} m/s, feet {st['narrow'] * 100:+.1f} cm apart at the narrowest" if st.get("narrow") is not None else ""))

    def add_directions(gait):
        for d, angle in list(DIRECTIONS.items()) + list(EXTRA.get(gait, {}).items()):
            v, yaw, chest, turn, *more = PLAN[gait][abs(angle)]
            sign = 1 if angle >= 0 else -1
            pair, cycle = more + [0.0, None][len(more):]
            add(direc, f"{gait}_{d}", gait, angle, sign * yaw, chest=sign * chest, speed=v, turn=turn, pair=pair, cycle=cycle)

    if args.walks_only or args.crouch_only:
        gait = "crouch_walk" if args.crouch_only else "walk"
        add_directions(gait)
        walks = {c["name"]: sk.split_clip(c) for c in direc}
        walks[gait] = dict(walks[f"{gait}_f"], name=gait)
        output = "assets/anims" if args.write else args.out
        sets = {}
        for filename in ("humanoid_locomotion.clips", "humanoid_directional.clips"):
            with open(os.path.join("assets/anims", filename)) as source:
                doc = json.load(source)
            if doc["skeleton"]["key"] != sk.key:
                ap.error(f"{filename} belongs to a different skeleton")
            for i, clip in enumerate(doc["clips"]):
                if clip["name"] in walks:
                    doc["clips"][i] = walks.pop(clip["name"])
            sets[filename] = doc
        if walks:
            ap.error(f"missing installed walks: {', '.join(walks)}")
        print("\n".join(report))
        os.makedirs(output, exist_ok=True)
        for filename, doc in sets.items():
            path = os.path.join(output, filename)
            with open(path + ".tmp", "w") as fh:
                json.dump(doc, fh, separators=(",", ":"))
            os.replace(path + ".tmp", path)
            print(f"wrote {path}")
        return

    add(loco, "idle", None, 0, 0, idle=IDLES["idle"])
    add(loco, "crouch_idle", None, 0, 0, idle=IDLES["crouch_idle"])
    add_made(loco, "aim_idle", aim_idle_clip(b, feet=AIM_FEET))
    add_made(loco, "aim_idle_square", aim_idle_clip(b, "aim_idle_square", PISTOL_STANCE_YAW, stagger=0.04, toe_out=10, width=0.13))
    add_made(loco, "turn_l_90", turn_clip(b, "turn_l_90", 90.0, IDLES["idle"]))
    add_made(loco, "turn_r_90", turn_clip(b, "turn_r_90", -90.0, IDLES["idle"]))
    for gait in ("walk", "run", "crouch_walk"):
        add_directions(gait)
    # The aim walk (A3 round 4): the walk with the hips at AIM_WALK_YAW in every direction
    # (as in aim_idle: the aimed chest holds the blade), so the waist
    # keeps its twist under 20 degrees (the square walk's hips twisted it 49).
    for d, angle in list(DIRECTIONS.items()) + list(EXTRA["walk"].items()) + list(AIM_EXTRA.items()):
        # The step (speed, foot turn, cycle) of the walk sample nearest the movement's angle to the hips.
        rel = abs((angle - AIM_WALK_YAW + 180.0) % 360.0 - 180.0)
        v, yaw, chest, turn, *more = PLAN["walk"][min(PLAN["walk"], key=lambda k: abs(k - rel))]
        sign = 1 if angle >= 0 else -1
        pair, cycle = more + [0.0, None][len(more):]
        cycle = (cycle or GAITS["walk"]["T"]) * AIM_WALK_CYCLE
        add(direc, f"aim_walk_{d}", "walk", angle, AIM_WALK_YAW, chest=sign * chest, speed=v * AIM_WALK_SPEED, turn=turn, pair=pair, cycle=cycle)
    walk_f = next(c for c in direc if c["name"] == "walk_f")
    run_f = next(c for c in direc if c["name"] == "run_f")
    loco.append(dict(walk_f, name="walk"))
    loco.append(dict(run_f, name="run"))
    add(loco, "sprint", "sprint", 0, 0)
    loco.append(dict(next(c for c in direc if c["name"] == "crouch_walk_f"), name="crouch_walk"))
    print("\n".join(report))
    if args.write:
        paths = ("assets/anims/humanoid_locomotion.clips", "assets/anims/humanoid_directional.clips")
    else:
        os.makedirs(args.out, exist_ok=True)
        paths = (os.path.join(args.out, "humanoid_locomotion.clips"), os.path.join(args.out, "humanoid_directional.clips"))
    for path, clips in zip(paths, (loco, direc)):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        key = existing_key(path if args.write else os.path.join("assets/anims", os.path.basename(path)))
        with open(path, "w") as fh:
            json.dump(clip_set(sk, clips, key), fh, separators=(",", ":"))
        print(f"wrote {path}")


if __name__ == "__main__":
    main()
