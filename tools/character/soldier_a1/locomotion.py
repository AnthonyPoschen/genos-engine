#!/usr/bin/env python3
"""Author the soldier v2 locomotion clip sets (plan docs/plans/soldier-v2.md A1).

Usage (from the repository root):
  python3 -I tools/character/soldier_a1/locomotion.py [--skeleton PATH] [--out DIR] [--write]

--skeleton PATH  the shared skeleton (default assets/rigs/humanoid.skeleton)
--out DIR        where the clip sets go without --write
                 (default ./genos-debug/soldier/a1/clips)
--write          write assets/anims/humanoid_locomotion.clips and
                 assets/anims/humanoid_directional.clips (each keeps its key)

Every cycle is built from where the feet stand, not from swinging angles:
a planted foot stays put on the ground (which slides back under the in-place
root at the clip's speed) and rolls heel, flat, ball; the swing foot follows
a C1 curve between lift and contact; the pelvis drops (an `offset` key) as far
as the planted legs need to reach, with the knee never straight; two-bone IK
gives the thigh, shin and foot keys. Phase 0 is the left foot's contact in
every cycle; the right foot's is half a cycle later.
"""
import argparse
import json
import os
import secrets
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rig import BALL, HEEL, Skeleton, axis_angle, between, euler_matrix, matrix_euler, rx, ry, rz  # noqa: E402

ANKLE_Y = 0.08  # the ankle's height over the floor with the foot flat
# The weapon bone's turn in the right hand that the test upper-body, aim and hand
# clip sets key (assets/test/anims/test_humanoid_*.clips); A3 replaces it with the
# rifle's own grip, and every clip keeps one value.
WEAPON_GRIP = (64.35, -7.69, -60.74)

# speed m/s, cycle s, duty (planted share of a cycle per foot), keys per cycle,
# heel-strike toe-up deg, heel rocker end, heel-off start (shares of stance), toe-off heel-up deg,
# swing lift m, swing peak skew, pelvis cap (m from rest), knee flex at mid-stance over the 5 deg floor,
# pelvis yaw / list / tilt deg, side sway m, chest lean deg, arm swing deg, elbow base deg, elbow swing deg, arm out deg
GAITS = {
    "walk": dict(v=1.4, T=1.0, duty=0.62, n=32, prog=3, window=(0.03, 0.92), hs=16, s1=0.14, s2=0.50, to=48, lift=0.05, skew=(1.2, 2.4), cap=0.0, flex=10,
                 yaw=5, list=4, tilt=3, sway=0.022, lean=3, arm=20, elbow=18, elbow_swing=14, arm_out=9, width=0.085),
    "run": dict(v=3.8, T=0.70, duty=0.32, prog=3, ext=20, rate=90, window=(0.015, 0.94), n=28, hs=6, s1=0.10, s2=0.36, to=50, lift=0.16, skew=(1.1, 1.8), cap=0.0, flex=25,
                yaw=8, list=5, tilt=4, sway=0.008, lean=8, arm=34, elbow=82, elbow_swing=14, arm_out=12, width=0.07),
    "sprint": dict(v=6.0, T=0.56, duty=0.27, prog=3, ext=20, rate=120, window=(0.015, 0.94), n=28, hs=4, s1=0.08, s2=0.34, to=52, lift=0.24, skew=(1.1, 1.8), cap=0.0, flex=22,
                   yaw=10, list=4, tilt=6, sway=0.005, lean=14, arm=48, elbow=90, elbow_swing=18, arm_out=10, width=0.065),
    "crouch_walk": dict(v=1.0, T=1.20, duty=0.66, n=36, hs=10, s1=0.14, s2=0.32, to=40, lift=0.05, skew=(1.6, 2.4), cap=-0.16, flex=0, back=0.12,
                        yaw=4, list=3, tilt=16, sway=0.02, lean=18, arm=12, elbow=42, elbow_swing=10, arm_out=12, width=0.11),
}

# name suffix: move angle (+ is the character's left, +X), pelvis yaw toward the movement
DIRECTIONS = {"f": 0, "fl": 45, "l": 90, "bl": 135, "b": 180, "br": -135, "r": -90, "fr": -45}
# pelvis yaw toward the movement at f, fl, l, bl, b (the right side mirrors it): a strafe
# at walking or running speed cannot side-step (the stance would open by speed x cycle),
# so the hips turn and the legs cross over; the chest stays forward
# (pelvis yaw, chest yaw): at a run sideways the hips turn 60 degrees, more than the
# spine can take back, so the chest turns 15 with them and the aim offset does the rest
HIP_YAW = {"walk": ((0, 0), (25, 0), (50, 10), (-25, 0), (0, 0)), "run": ((0, 0), (30, 0), (60, 22), (-30, 0), (0, 0))}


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
        p = hs * (1 - smooth(s / g["s1"]))
        return HEEL + rx(-p) @ (-HEEL), p
    if s <= g["s2"]:
        return np.zeros(3), 0.0
    p = -to * smooth((s - g["s2"]) / (1 - g["s2"]))
    return BALL + rx(-p) @ (-BALL), p


_XS = np.linspace(0.0, 1.0, 2001)
_CDF = np.concatenate([[0.0], np.cumsum((_XS[1:] - 0.5 / 2000) ** 0.5 * (1 - (_XS[1:] - 0.5 / 2000)) ** 0.5)])
_CDF /= _CDF[-1]


def beta_cdf(x):
    return float(np.interp(x, _XS, _CDF))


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
        yaw = g["psi0"] + g["foot_turn"] + side * g["toe_out"]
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
        prog = x**3 * (10 - 15 * x + 6 * x**2) if g.get("prog", 5) == 5 else beta_cdf(x)
        ankle = a0 + (a1 + v * m * tau - a0) * prog - v * m * tau * sig
        a, b = g["skew"]
        peak = (a / (a + b)) ** a * (b / (a + b)) ** b
        ankle = ankle + np.array([0, g["lift"], 0]) * (sig**a * (1 - sig) ** b / peak)
        ankle = ankle + g["lat"] * side * g["detour"] * 4 * sig * (1 - sig)
        pitch = p1 + (p0 - p1) * smooth(sig)
        # the toes leave the ground bent up, and straighten by 40 % of the swing
        rf = foot_rot(yaw, pitch)
        bend = min(0.0, pitch)  # flat on the floor while the foot points down
        rt = rf @ rx(bend)
        return ankle, rf, rt, False, sig

    # -- one clip ---------------------------------------------------------
    def clip(self, name, gait, angle, psi0, idle=None, chest=0.0):
        g = dict(GAITS[gait]) if idle is None else dict(idle)
        a = np.radians(angle)
        g["m"] = np.array([np.sin(a), 0.0, np.cos(a)])
        g["psi0"] = psi0
        g["chest"] = chest
        hip_fwd = ry(psi0) @ np.array([0, 0, 1.0])
        hip_lat = ry(psi0) @ np.array([1.0, 0, 0])
        g["lat"] = hip_lat
        c = float(g["m"] @ hip_fwd) if g["v"] > 0 else 1.0
        g["backward"] = c < 0
        k = 0.45 + 0.55 * abs(c)
        g["hs_eff"], g["to_eff"] = g["hs"] * k, g["to"] * k
        if g["backward"]:
            # walking back the foot lands on the ball and lifts the toe last; both smaller
            g["hs_eff"], g["to_eff"] = 0.6 * g["hs_eff"], 0.6 * g["to_eff"]
        side_share = abs(float(g["m"] @ hip_lat)) if g["v"] > 0 else 0.0
        # the feet turn part of the way toward a sideways movement in the hips' frame
        g["foot_turn"] = 0.5 * float(np.degrees(np.arcsin(np.clip(g["m"] @ hip_lat, -1, 1)))) * (1 if c >= 0 else -1) if g["v"] > 0 else 0.0
        g.setdefault("toe_out", 5.0)
        width = g["width"] + 0.08 * side_share
        stagger = g.get("stagger", 0.0)
        g["base"] = {s: width * s * hip_lat + stagger * s * hip_fwd for s in (1, -1)}
        g["detour"] = 0.04 * side_share
        T = g["T"]
        n = int(round(T * g.get("rate", 60)))  # keys a second: at least the 60 Hz sim tick; more where the sole turns fast
        times = np.arange(n) * T / n
        w = 2 * np.pi / T
        t_ml = g.get("duty", 0.5) * T / 2  # the left foot's mid-stance
        cs = c

        best = None
        for fm in np.linspace(0.15, 0.85, 29) if g["v"] > 0 else [0.5]:
            g["fm"] = fm
            frames = self.frames(g, times, w, t_ml, cs, hip_lat, idle)
            ymax, ext = self.reach(g, frames)
            score = ymax.min() - 0.01 * max(0.0, ext - g.get("ext", 26.0) + (4.0 if g["backward"] and g["v"] > 3 else 0.0))
            if best is None or score > best[0]:
                best = (score, fm, frames, ymax)
        _, g["fm"], frames, ymax = best
        y = lowpass(ymax, g.get("harmonics", 6))
        y -= max(0.0, float(np.max(y - ymax)))
        for f, yi in zip(frames, y):
            f["off"] = f["off"] + np.array([0, yi, 0])
        g["cs"] = cs
        return self.keys(name, g, frames, y, w, psi0, idle)

    def frames(self, g, times, w, t_ml, cs, hip_lat, idle):
        psi0 = g["psi0"]
        frames = []
        for t in times:
            f = {"t": t}
            f["psi"] = psi0 - g["yaw"] * cs * np.cos(w * t)
            f["list"] = g["list"] * np.cos(w * (t - t_ml))
            f["tilt"] = g["tilt"] + 1.5 * np.cos(2 * w * t) * (g["v"] > 0)
            if idle is not None:
                f["psi"] = psi0 + g["yaw"] * np.sin(w * t)
                f["tilt"] = g["tilt"]
            f["rp"] = ry(f["psi"]) @ rz(f["list"]) @ rx(f["tilt"])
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
                if not planted:
                    # A swing foot out of reach ends short of its path, along the line from
                    # the hip (the IK's clamp): that is continuous, and the stance frames
                    # on each side are in reach. Lowering the pelvis for it crouches the gait.
                    continue
                flex = 5.0 + give * np.sin(np.pi * sh)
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
        stats = {"miss": 0.0, "knee_contact_min": 180.0, "pelvis_y": (float(y.min()), float(y.max()))}
        for f in frames:
            t = f["t"]
            rp = f["rp"]
            keys = {"pelvis": (rp, f["off"])}
            # trunk: the chest stays forward and counters the pelvis's swing; the head stays level
            rc = ry(g["chest"] - 0.45 * (f["psi"] - psi0)) @ rz(-0.5 * f["list"]) @ rx(g["lean"] + 0.5 * np.cos(2 * w * t) * (g["v"] > 0))
            if idle is not None:
                rc = ry(-0.6 * (f["psi"] - psi0)) @ rx(g["lean"] + g.get("breath", 0.0) * np.sin(w * t * g.get("breaths", 1)))
            rs = rp @ half(rp.T @ rc)
            rh = rx(0.3 * g["lean"])
            rn = rc @ half(rc.T @ rh)
            keys["spine"] = rp.T @ rs
            keys["chest"] = rs.T @ rc
            keys["neck"] = rc.T @ rn
            keys["head"] = rn.T @ rh
            # arms swing against the legs
            for s in (1, -1):
                sn = "l" if s > 0 else "r"
                swing = -s * g["arm"] * cs * np.cos(w * t) if idle is None else g["arm"] + 1.5 * np.sin(w * t + s)
                out = np.radians(g["arm_out"])
                want = rx(-swing) @ np.array([s * np.sin(out), -np.cos(out), 0.0])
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
                pole = ry(psi0 + g["foot_turn"] + s * g["toe_out"]) @ np.array([0, 0, 1.0])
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
                    # in the air the foot keeps within the ankle's range of the shin (-40 to 25)
                    fwd = local @ np.array([0, 0, 1.0])
                    pitch = float(np.degrees(np.arctan2(fwd[1], fwd[2])))
                    local = rx(-(np.clip(pitch, -40.0, 25.0) - pitch)) @ local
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
    "crouch_idle": dict(v=0.0, T=2.4, n=24, duty=1.0, cap=-0.22, flex=0, back=0.13, yaw=1.0, list=1.0, tilt=18, sway=0.01, lean=20, breath=1.0, breaths=1,
                        arm=14, elbow=48, elbow_swing=0, arm_out=12, width=0.13, stagger=0.06, hs=0, to=0, s1=0.1, s2=0.9, lift=0, skew=(2, 2), toe_out=10),
}


def clip_set(sk, clips, key):
    return {"format": "genos-clip-set", "version": 1, "key": key, "skeleton": {"path": "assets/rigs/humanoid.skeleton", "key": sk.key}, "clips": clips}


def existing_key(path):
    try:
        return json.load(open(path))["key"]
    except (OSError, KeyError, ValueError):
        return secrets.token_hex(8)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--out", default="genos-debug/soldier/a1/clips")
    ap.add_argument("--write", action="store_true")
    args = ap.parse_args()
    sk = Skeleton(args.skeleton)
    b = Builder(sk)
    loco, direc = [], []
    report = []

    def add(dest, name, *a, **kw):
        clip, st = b.clip(name, *a, **kw)
        clip["curves"] = plant_curves(sk, clip)
        dest.append(clip)
        plant = np.mean([v for _, v in clip["curves"]["foot_l_plant"][:-1]])
        report.append(f"{name:16s} ankle miss {st['miss'] * 100:5.2f} cm (swing ends {st.get('miss_ends', 0) * 100:4.2f})  knee in contact >= {st['knee_contact_min']:5.1f} deg  pelvis y {st['pelvis_y'][0]:+.3f}..{st['pelvis_y'][1]:+.3f} m  left planted {plant * 100:3.0f} %")

    add(loco, "idle", None, 0, 0, idle=IDLES["idle"])
    add(loco, "crouch_idle", None, 0, 0, idle=IDLES["crouch_idle"])
    for gait in ("walk", "run"):
        for d, angle in DIRECTIONS.items():
            yaw, chest = HIP_YAW[gait][[0, 45, 90, 135, 180].index(abs(angle))]
            sign = 1 if angle >= 0 else -1
            add(direc, f"{gait}_{d}", gait, angle, sign * yaw, chest=sign * chest)
    walk_f = next(c for c in direc if c["name"] == "walk_f")
    run_f = next(c for c in direc if c["name"] == "run_f")
    loco.append(dict(walk_f, name="walk"))
    loco.append(dict(run_f, name="run"))
    add(loco, "sprint", "sprint", 0, 0)
    add(loco, "crouch_walk", "crouch_walk", 0, 0)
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
