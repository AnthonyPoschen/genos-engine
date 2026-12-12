#!/usr/bin/env python3
"""The soldier's hand-action clips (weapons phase 3): one human clip per
action type, shared by every weapon of that type.

Usage (from the repository root):
  python3 -I tools/character/soldier_a3/actions.py [--write] [--out DIR]
      [--wear body|coat|carrier|all] [--rifle PATH] [--pistol PATH]
      [--rifle-weapon PATH] [--pistol-weapon PATH] [--ak PATH] [--ak-weapon PATH]
      [--skeleton PATH] [--check]

--write          merge the clips into the clip sets under assets/anims
                 (default: write the sets under DIR)
--out DIR        work folder (default ./genos-debug/soldier/a3/actions)
--wear           the worn layer whose aim the rifle clips start from (default
                 all): body writes humanoid_combat.clips (the rifle's four
                 clips and the pistol's rack_slide and slide_release, so
                 every animator finds every state) and humanoid_pistol.clips
                 (the pistol's four); coat and carrier write their
                 humanoid_<wear>.clips
--rifle, --pistol  the reference weapon documents (default
                 assets/meshes/m4_rifle.json, assets/meshes/pistol.json)
--rifle-weapon, --pistol-weapon  their mechanism files (default
                 assets/weapons/m4_rifle.weapon, assets/weapons/pistol.weapon)
--skeleton       the rig (default assets/rigs/humanoid.skeleton)
--check          rebuild A3's rifle `reload` from the set's `aim_idle` and
                 print how far it is from the stored clip, and stop (the
                 aim pose read back from the clip is the solved aim)

Run it after upper.py --write (upper.py writes the sets whole). It reads each
set's `aim_idle` as the start and end pose (the rifle aim on that worn
layer; the pistol's square aim).

The clips: `charge_handle_r` (the AK: the right hand pulls the charging
handle on the right of the carrier, the left keeps the handguard; built on
--ak and --ak-weapon), `rack_handle` and `rack_slide` (pull the charging handle or the
slide back and let go), `bolt_catch_press` and `slide_release` (press the
held-open part's release), `mag_change_tactical` (a magazine change with a
round chambered) and `mag_change_empty` (the same, then the bolt catch or
slide release). Each has an `action` object: markers (grab, pull, release,
seat, press; a magazine change adds drop and stow), reach windows (the grip
the left hand's IK holds: `handle`, `magazine`, `release`, the wrist's offset
and the hand's turn in that grip socket's frame), the magazine's carry, and
the pouch (`stow`: the magazine's frame on the chest bone while the hand is
at the pouch). The weapon maps each grip to its own socket
(`hands` in its .weapon file), so the IK puts the hand on any weapon's grab
socket of that kind; the clip's own arm goes to the reference weapon's
socket, so on the reference the IK changes little.
"""

import argparse
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from body import (MAG_POUCH_L, SUPPORT_L, UPPER, Pose, Skeleton, Weapon, first_keys, hold, look, matrix_euler, point, quat_slerp, rot,  # noqa: E402
                  solve_arm, weapon_frame)
from upper import PISTOL_SUPPORT, POLE_R, RELOAD_WS, clip_from, existing_key, fix_gimbal, foregrip_target, reload_clip, smooth  # noqa: E402

STEP = 1 / 120
# The last frames each clip was built from, by name (probes read them).
LAST = {}

# The wrist in each grip socket's frame (m), as the hand holds that grip.
WRIST = {
    "rifle": {"handle": (0.08, 0.04, 0.01), "release": (0.03, -0.03, -0.04), "magazine": (0.07, -0.08, 0.04)},
    "pistol": {"handle": (0.055, 0.045, -0.03), "release": (0.03, -0.03, -0.04), "magazine": (0.035, -0.12, -0.02)},
}

# How the left hand lies on each grip, in the weapon's frame (+x its left,
# +y up, +z the muzzle): the fingers' direction and the palm's normal.
GRIP = {
    # Fingers across the top to the right, hooked over the latch, palm down.
    "handle": ((-1.0, -0.25, 0.0), (0.0, -1.0, 0.0)),
    # The palm on the receiver's left side over the button, fingers forward and up.
    "release": ((0.0, 0.5, 0.86), (-1.0, 0.0, 0.0)),
    # Fingers round the magazine's front to the right, palm on its front face.
    "magazine": ((-1.0, -0.2, 0.0), (0.0, 0.0, -1.0)),
}
# The pistol slide: an overhand rack. The palm comes over the top of the
# slide's rear serrations, the fingers down its right side, the heel of the
# hand on its left (the palm turns about 170 degrees from the support grip).
PISTOL_GRIP = dict(GRIP, handle=((-1.0, -0.45, -0.1), (0.0, -1.0, 0.1)))
# On the way over, the elbow swings out to the left.
PISTOL_POLE_OVER = (1.0, -0.45, 0.1)


def hand_turn(sk, fingers, palm, side="l"):
    """The hand's turn in the weapon's frame (`build` takes it) that lays its
    fingers along `fingers` and its palm's normal along `palm`, from the rest
    hand (the left hand, or the right with `side` "r": its palm is on the
    other side of the index-to-pinky line)."""
    f0 = sk.bones[f"hand_{side}"]["tail"] - sk.head(f"hand_{side}")
    s0 = sk.head(f"index_1_{side}") - sk.head(f"pinky_1_{side}")
    f0 = f0 / np.linalg.norm(f0)
    s0 = s0 - f0 * (s0 @ f0)
    s0 = s0 / np.linalg.norm(s0)
    n0 = np.cross(f0, s0) if side == "l" else np.cross(s0, f0)
    f1 = np.asarray(fingers, float) / np.linalg.norm(fingers)
    p1 = np.asarray(palm, float) - f1 * (np.asarray(palm, float) @ f1)
    p1 = p1 / np.linalg.norm(p1)
    s1 = np.cross(p1, f1) if side == "l" else np.cross(f1, p1)
    return np.stack([f1, s1, p1], axis=1) @ np.stack([f0, s0, n0], axis=1).T


class Mech:
    """The reference weapon's mechanism data: each role's slide or turn, and where its sockets go."""

    def __init__(self, path, doc_path):
        self.data = json.load(open(path))
        self.roles = {r.get("bone", r["role"]): r for r in self.data["roles"]}
        self.by_role = {r["role"]: r for r in self.data["roles"]}
        doc = json.load(open(doc_path))
        self.sockets = {s["name"]: s for s in doc["sockets"]}
        self.grips = self.data["hands"]["grips"]

    def full(self, role):
        r = self.by_role[role]
        rest = r.get("rest", r["travel"][0])
        return r["travel"][1] if abs(rest - r["travel"][0]) <= abs(rest - r["travel"][1]) else r["travel"][0]

    def moved(self, bone, value, p):
        r = self.roles.get(bone)
        if r is None:
            return np.asarray(p, float)
        d = value - r.get("rest", r["travel"][0])
        axis = np.asarray(r["axis"], float) / np.linalg.norm(r["axis"])
        if r["motion"] == "slide":
            return np.asarray(p, float) + axis * d
        from scipy.spatial.transform import Rotation
        piv = np.asarray(r.get("pivot", [0, 0, 0]), float)
        return Rotation.from_rotvec(np.radians(d) * axis).apply(np.asarray(p, float) - piv) + piv

    def target(self, grip, wrist, share=0.0):
        """The wrist target of `grip` with its role moved `share` of its full travel, in the weapon's frame."""
        s = self.sockets[self.grips[grip]]
        frame = rot(s.get("rotation", [0, 0, 0]))
        p = np.asarray(s["position"], float) + frame @ np.asarray(wrist, float)
        bone = s.get("bone")
        r = self.roles.get(bone)
        if r is None:
            return p
        rest = r.get("rest", r["travel"][0])
        return self.moved(bone, rest + (self.full(r["role"]) - rest) * share, p)


def aim_from(sk, clip):
    """The aim pose of a set's `aim_idle`: the layer keys are the clip's own."""
    r, o = first_keys(clip)
    p = Pose(sk, r, o, r.get("weapon", (0.0, 0.0, 0.0)))
    for b in UPPER:
        if b != "chest":
            p.layer[b] = p.base[b]
    p.layer["spine"] = p.base["spine"]
    w0 = sk.pose({b: matrix_euler(p.base[b]) for b in sk.order}, p.off)
    p.chest = w0["chest"][0]
    return p


def frame_of(r, t):
    """A point map (rotation, translation) as the engine's frame of a bone: its turn and its head."""
    return np.asarray(r, float), np.asarray(t, float)


def compose(a, b):
    return a[0] @ b[0], a[0] @ b[1] + a[1]


def inverse(a):
    return a[0].T, -a[0].T @ a[1]


def build(sk, aim, weapon, mech, kind, plan, duration, action, ws_turn, ws_off, pole_r, pole_l, name, stow=None, ws_chest=None):
    """Key the clip: per time the weapon's share toward the workspace, the
    left wrist's target (a weapon point, a chest point, or a grip track),
    the hand's turn (in the weapon's frame) and the left elbow's pole (a
    plan row's optional fifth item), each eased between plan rows.
    `stow` (grab, pouch times) writes the pouch into the action: the
    magazine's frame on the chest while the hand is at the pouch, carried
    as the hand took it at the grab. `ws_chest` (Euler turn, point in the
    chest's rest frame) places the workspace on the chest instead (the
    rifle's magazine change: upper.py RELOAD_WS). Returns the clip and the
    largest wrist miss."""
    w = aim.world()
    r0, at0 = weapon_frame(sk, w, weapon)
    origin0 = at0(np.zeros(3))
    chest0 = w["chest"]
    r_ws = r0 @ rot((ws_turn[0], 0.0, 0.0)) @ rot((0.0, 0.0, ws_turn[1]))
    origin_ws = origin0 + chest0[0] @ np.array(ws_off)
    if ws_chest is not None:
        r_ws = chest0[0] @ rot(ws_chest[0])
        origin_ws = point(sk, w, "chest", np.array(ws_chest[1]))
    head_up = look((0, 0, 1.0))
    frames, misses = [], []
    times = np.round(np.arange(0.0, duration + 1e-6, STEP), 4)
    probe = {}
    twists = {}
    for t in times:
        i = max(j for j in range(len(plan)) if plan[j][0] <= t + 1e-9)
        a, b = plan[i], plan[min(i + 1, len(plan) - 1)]
        s = smooth((t - a[0]) / (b[0] - a[0])) if b[0] > a[0] else 0.0
        share = a[1] + (b[1] - a[1]) * s
        p = aim.copy()
        r_frame = quat_slerp(r0, r_ws, share)
        org = origin0 + (origin_ws - origin0) * share
        wp = p.world()
        p.set_world(wp, "head", quat_slerp(wp["head"][0], head_up, share))
        r_h, wrist = hold(sk, p, p.world(), weapon, r_frame, org, np.zeros(3))
        mr, _ = solve_arm(sk, p, "r", wrist, r_h, pole_r)
        wp = p.world()
        rr, at = weapon_frame(sk, wp, weapon)

        def where(spec):
            if spec[0] == "chest":
                return point(sk, wp, "chest", spec[1])
            q = spec[1](t) if callable(spec[1]) else spec[1]
            return at(q)
        target = where(a[2]) + (where(b[2]) - where(a[2])) * s

        def at_t(v):
            return v(t) if callable(v) else v
        hand = quat_slerp(rr @ at_t(a[3]), rr @ at_t(b[3]), s)
        pa = np.asarray(at_t(a[4]) if len(a) > 4 else pole_l, float)
        pb = np.asarray(at_t(b[4]) if len(b) > 4 else pole_l, float)
        ml, _ = solve_arm(sk, p, "l", target, hand, pa + (pb - pa) * s, twists=twists, clamp_hand=True)
        misses.append(max(mr, ml))
        frames.append((float(t), p))
        if stow is not None:
            wf = p.world()
            # The engine's frame of a bone: its turn and its head's position.
            hand_f = frame_of(wf["hand_l"][0], sk.point(wf, "hand_l", sk.head("hand_l")))
            if "carry" not in probe and t >= stow[0] - 1e-9:
                r_w, at_w = weapon_frame(sk, wf, weapon)
                probe["carry"] = compose(inverse(hand_f), frame_of(r_w, at_w(np.zeros(3))))
            if "stow" not in probe and t >= stow[1] - 1e-9 and "carry" in probe:
                chest_f = frame_of(wf["chest"][0], sk.point(wf, "chest", sk.head("chest")))
                probe["stow"] = compose(inverse(chest_f), compose(hand_f, probe["carry"]))
    fix_gimbal(sk, frames)
    LAST[name] = frames
    clip = clip_from(name, [(t, p.keys()) for t, p in frames], duration, spine=[(t, aim.layer["spine"]) for t, _ in frames], pelvis=aim.world()["pelvis"][0])
    clip["action"] = action
    if "stow" in probe:
        from scipy.spatial.transform import Rotation
        r, tr = probe["stow"]
        clip["action"]["stow"] = {"bone": "chest", "trans": [round(float(x), 5) for x in tr], "rot": [round(float(x), 6) for x in Rotation.from_matrix(r).as_quat()]}
    return clip, max(misses)


def via(t0, t1, p0, pc, p1, r0, rm, r1, pole0, pole1):
    """One eased move from t0 to t1 that passes a via turn: the point on a
    quadratic curve (p0, control pc, p1, weapon frame), the turn by slerp
    r0 to rm then rm to r1 split by their angles (so the turn's speed does
    not step at the via), the pole straight. Plan rows at t0 and t1 that
    both carry these follow the curve."""
    from scipy.spatial.transform import Rotation
    a1 = np.linalg.norm(Rotation.from_matrix(rm @ r0.T).as_rotvec())
    a2 = np.linalg.norm(Rotation.from_matrix(r1 @ rm.T).as_rotvec())
    split = a1 / max(a1 + a2, 1e-9)

    def u(t):
        return smooth((t - t0) / (t1 - t0))

    def point_at(t):
        x = u(t)
        return (1 - x) ** 2 * np.asarray(p0, float) + 2 * x * (1 - x) * np.asarray(pc, float) + x ** 2 * np.asarray(p1, float)

    def turn_at(t):
        x = u(t)
        return quat_slerp(r0, rm, x / split) if x < split else quat_slerp(rm, r1, (x - split) / max(1 - split, 1e-9))

    def pole_at(t):
        x = u(t)
        return np.asarray(pole0, float) + (np.asarray(pole1, float) - np.asarray(pole0, float)) * x
    return ("rifle", point_at), turn_at, pole_at


def reach(grip, start, on, off, end, wrist, hand=None):
    out = {"grip": grip, "start": round(start, 4), "on": round(on, 4), "off": round(off, 4), "end": round(end, 4), "wrist": [round(x, 4) for x in wrist]}
    if hand is not None:
        out["hand"] = [round(float(x), 6) for x in hand]
    return out


def clips_for(sk, aim, weapon, mech, kind, pole_r, pole_l, back=0.0, mag_ws=None):
    """The four clips of a weapon kind (`rifle` or `pistol`)."""
    wr = WRIST[kind]
    fg = ("rifle", weapon.sockets["foregrip_l"])
    support = rot(SUPPORT_L) if kind == "rifle" else rot(PISTOL_SUPPORT)
    grips = GRIP if kind == "rifle" else PISTOL_GRIP
    turn = {g: hand_turn(sk, *grips[g]) for g in grips}
    from scipy.spatial.transform import Rotation
    # The hand's turn in each grip socket's frame: the IK turns the hand to it on any weapon.
    hq = {g: Rotation.from_matrix(rot(mech.sockets[mech.grips[g]].get("rotation", [0, 0, 0])).T @ turn[g]).as_quat() for g in grips}
    mag_out = mech.data["durations"]["mag_out"]
    mag_in = mech.data["durations"]["mag_in"]
    if kind == "rifle":
        ws_rack, off_rack = (15.0, -10.0), (0.03, -0.10, 0.10)
        ws_mag, off_mag = (20.0, -35.0), (0.03, -0.12, 0.10 - back)
        ws_rel, off_rel = (8.0, -10.0), (0.0, -0.04, 0.04)
        names = {"rack": "rack_handle", "release": "bolt_catch_press"}
    else:
        ws_rack, off_rack = (-10.0, -25.0), (0.0, -0.10, -0.24)
        ws_mag, off_mag = (-10.0, -25.0), (0.0, -0.10, -0.24)
        ws_rel, off_rel = (-5.0, -15.0), (0.0, -0.05, -0.12)
        names = {"rack": "rack_slide", "release": "slide_release"}

    def track(grip, share_fn):
        return ("rifle", lambda t: mech.target(grip, wr[grip], share_fn(t)))

    out = {}
    # Rack: reach the handle, pull it to full travel (the mechanism's ease), hold, let go.
    # The pistol comes back to the chest: its rack and release take longer (the arms move further).
    k = 1.0 if kind == "rifle" else 1.3
    g, pl, rl = 0.50 * k, 0.70 * k, 0.78 * k
    rack_end = 1.45 * k
    if kind == "pistol":
        # The overhand roll needs a longer reach in and out (each joint's turn speed changes by at most 2 degrees a tick).
        g, pl, rl, rack_end = 0.86, 1.06, 1.16, 2.25
    pull = track("handle", lambda t: smooth((t - g) / (pl - g)))
    if kind == "rifle":
        plan = [
            (0.0, 0.0, fg, support),
            # Round 5: 0.40 s in (0.36 put the fingertips at 2.00 deg/tick of turn speed change, the limit).
            (0.40 * k, 1.0, ("rifle", mech.target("handle", np.array(wr["handle"]) + [0.03, 0.04, 0.0])), turn["handle"]),
            (g, 1.0, pull, turn["handle"]),
            (pl, 1.0, pull, turn["handle"]),
            (rl, 1.0, pull, turn["handle"]),
            (1.45 * k, 0.0, fg, support),
        ]
    else:
        # Overhand: the hand rolls about 170 degrees to palm down over the
        # slide while the elbow swings out and the wrist passes outside the
        # slide (a curved path): one eased move, the forearm's roll unwrapped
        # and eased into its limit (solve_arm's `twists`); back the same way.
        over = quat_slerp(support, turn["handle"], 0.5)
        fg_p = np.asarray(fg[1], float)
        grab_p = mech.target("handle", wr["handle"])
        side_p = mech.target("handle", np.array(wr["handle"]) + [0.08, 0.03, -0.02])
        gone_p = mech.target("handle", wr["handle"], 1.0)
        reach_in = via(0.0, g, fg_p, side_p, grab_p, support, over, turn["handle"], pole_l, PISTOL_POLE_OVER)
        back_out = via(rl, rack_end, gone_p, mech.target("handle", np.array(wr["handle"]) + [0.09, 0.06, -0.04]), fg_p, turn["handle"], over, support, PISTOL_POLE_OVER, pole_l)
        plan = [
            (0.0, 0.0, *reach_in),
            (g, 1.0, *reach_in),
            (g, 1.0, pull, turn["handle"], PISTOL_POLE_OVER),
            (pl, 1.0, pull, turn["handle"], PISTOL_POLE_OVER),
            (rl, 1.0, *back_out),
            (rack_end, 0.0, *back_out),
        ]
    action = {"markers": {"grab": round(g, 4), "pull": round(pl, 4), "release": round(rl, 4)}, "reach": [reach("handle", 0.10, g, rl, rl + 0.45 * (rack_end / 1.45) ** 0.5, wr["handle"], hq["handle"])]}
    out[names["rack"]] = build(sk, aim, weapon, mech, kind, plan, round(rack_end, 4), action, ws_rack, off_rack, pole_r, pole_l, names["rack"])
    # Release: press the held-open part's release with the left hand.
    g, pl, rl = 0.52 * k, 0.52 * k + 0.08, 0.52 * k + 0.14
    plan = [
        (0.0, 0.0, fg, support),
        (0.38 * k, 1.0, ("rifle", mech.target("release", np.array(wr["release"]) + [0.03, -0.02, -0.02])), turn["release"]),
        (g, 1.0, ("rifle", mech.target("release", wr["release"])), turn["release"]),
        (pl, 1.0, ("rifle", mech.target("release", wr["release"], 1.0)), turn["release"]),
        (rl, 1.0, ("rifle", mech.target("release", wr["release"], 1.0)), turn["release"]),
        (rl + 0.46 * k, 0.0, fg, support),
    ]
    action = {"markers": {"grab": round(g, 4), "pull": round(pl, 4), "release": round(rl, 4)}, "reach": [reach("release", 0.05, g, rl, rl + 0.3, wr["release"], hq["release"])]}
    out[names["release"]] = build(sk, aim, weapon, mech, kind, plan, round(rl + 0.46 * k, 4), action, ws_rel, off_rel, pole_r, pole_l, names["release"])
    # Magazine changes: the hand rides the magazine out (the mechanism's drop), carries it to the pouch and back, seats it.
    for empty in (False, True):
        g = 0.50
        pl = g + mag_out
        seat = 1.93
        held = seat + mag_in
        # The hand strips the magazine (it rides the hand from grab) out along the well, eased.
        down = track("magazine", lambda t: smooth((t - g) / (pl - g)))
        up = track("magazine", lambda t: 1.0 - smooth((t - seat) / (0.85 * mag_in)) if t >= seat else 1.0)
        plan = [
            (0.0, 0.0, fg, support),
            (0.38, 1.0, ("rifle", mech.target("magazine", np.array(wr["magazine"]) + [0.02, -0.03, 0.0])), turn["magazine"]),
            (g, 1.0, down, turn["magazine"]),
            (pl, 1.0, down, turn["magazine"]),
            (1.30, 1.0, ("chest", MAG_POUCH_L), turn["magazine"]),
            (1.38, 1.0, ("chest", MAG_POUCH_L), turn["magazine"]),
            (1.83, 1.0, up, turn["magazine"]),
            (seat, 1.0, up, turn["magazine"]),
            (held, 1.0, up, turn["magazine"]),
        ]
        # The hand is at the pouch from 1.30 to 1.38 s; an empty change lets the old magazine fall once it is clear of the well.
        markers = {"grab": g, "pull": round(pl, 4), "seat": seat, "stow": 1.34}
        if empty:
            markers["drop"] = round(pl + 0.08, 4)
        reaches = [reach("magazine", 0.10, g, g, g + 0.25, wr["magazine"], hq["magazine"]), reach("magazine", 1.55, 1.83, held, held + 0.25, wr["magazine"], hq["magazine"])]
        if empty:
            press = held + 0.55
            plan += [
                (held + 0.30, 1.0, ("rifle", mech.target("release", np.array(wr["release"]) + [0.03, -0.02, -0.02])), turn["release"]),
                (press - 0.08, 1.0, ("rifle", mech.target("release", wr["release"])), turn["release"]),
                (press, 1.0, ("rifle", mech.target("release", wr["release"], 1.0)), turn["release"]),
                (press + 0.06, 1.0, ("rifle", mech.target("release", wr["release"], 1.0)), turn["release"]),
            ]
            end = press + 0.75
            markers.update({"press": round(press, 4), "release": round(press + 0.06, 4)})
            # The hand slides from the magazine to the release: the two windows cross over the same time, so their weights sum to 1.
            reaches[1]["end"] = round(press - 0.08, 4)
            reaches.append(reach("release", held, press - 0.08, press + 0.06, press + 0.40, wr["release"], hq["release"]))
        else:
            end = held + 0.45
            markers["release"] = round(held, 4)
        plan.append((end, 0.0, fg, support))
        action = {"markers": {k: round(v, 4) for k, v in markers.items()}, "reach": reaches, "carry": {"from": "grab", "to": round(held, 4)}}
        name = "mag_change_empty" if empty else "mag_change_tactical"
        out[name] = build(sk, aim, weapon, mech, kind, plan, round(end, 4), action, ws_mag, off_mag, pole_r, pole_l, name, stow=(g, 1.34), ws_chest=mag_ws)
    return out


# The AK's right-hand charge (skel4): the right hand leaves the pistol grip,
# goes over to the charging handle on the right of the carrier, pulls it to
# full travel and lets it go, and comes back to the grip; the left hand keeps
# the handguard. The weapon stays where the left hand holds it: the clip keys
# the `weapon` bone (turn and offset) under the moving right hand.
# The right hand on the handle, in the weapon's frame (+x its left): the
# fingers forward along the bore and curled round the knob, the palm against
# the receiver's right side.
CHARGE_GRIP = ((0.0, -0.35, 1.0), (1.0, -0.25, 0.0))
# The wrist from the handle knob, in the weapon's frame: behind it and out to the right.
CHARGE_WRIST = (-0.025, -0.01, -0.085)
# The workspace: the weapon rolls its right side up and dips a little while the right hand is off the grip.
CHARGE_WS = (-6.0, 0.0, -18.0)   # Euler degrees in the weapon's frame
CHARGE_OFF = (0.0, -0.03, -0.02)  # metres in the weapon's frame
# Seconds: grab, pull (full travel), release, end.
CHARGE_T = (0.62, 0.86, 0.94, 1.70)


def charge_clip(sk, aim, weapon, mech, pole_r, pole_l, name="charge_handle_r"):
    """The right-hand charge on `weapon` (its `.weapon` mechanism `mech`).
    Returns the clip and the largest wrist miss (m) of either hand."""
    from scipy.spatial.transform import Rotation
    w = aim.world()
    r0, at0 = weapon_frame(sk, w, weapon)
    origin0 = at0(np.zeros(3))
    r_ws = r0 @ rot(CHARGE_WS)
    origin_ws = origin0 + r0 @ np.asarray(CHARGE_OFF)
    turn_h = hand_turn(sk, *CHARGE_GRIP, side="r")
    support = rot(SUPPORT_L)
    s_handle = mech.sockets[mech.grips["handle"]]
    r_sock = rot(s_handle.get("rotation", [0, 0, 0]))
    wrist_sock = r_sock.T @ np.asarray(CHARGE_WRIST)
    g, pl, rl, end = CHARGE_T
    fg = weapon.sockets["foregrip_l"]

    def handle(share):
        return mech.target("handle", wrist_sock, share)
    approach = handle(0.0) + np.array([-0.06, 0.05, -0.03])
    let_go = handle(1.0) + np.array([-0.05, 0.02, 0.0])

    def pull(t):
        return handle(smooth((t - g) / (pl - g)))
    # (time, workspace share, the right wrist in the weapon's frame or "grip", the right hand's turn or "grip")
    plan = [
        (0.0, 0.0, "grip", "grip"),
        (0.14, 0.15, "grip", "grip"),
        (0.46, 1.0, approach, turn_h),
        (g, 1.0, pull, turn_h),
        (pl, 1.0, pull, turn_h),
        (rl, 1.0, pull, turn_h),
        (1.08, 1.0, let_go, turn_h),
        (1.52, 0.1, "grip", "grip"),
        (end, 0.0, "grip", "grip"),
    ]
    times = np.round(np.arange(0.0, end + 1e-6, STEP), 4)
    frames, misses, offsets, twists = [], [], [], {}
    hw = sk.head("weapon")
    for t in times:
        i = max(j for j in range(len(plan)) if plan[j][0] <= t + 1e-9)
        a, b = plan[i], plan[min(i + 1, len(plan) - 1)]
        u = smooth((t - a[0]) / (b[0] - a[0])) if b[0] > a[0] else 0.0
        share = a[1] + (b[1] - a[1]) * u
        p = aim.copy()
        r_frame = quat_slerp(r0, r_ws, share)
        org = origin0 + (origin_ws - origin0) * share
        r_g, wrist_g = hold(sk, p, p.world(), weapon, r_frame, org, np.zeros(3))

        def at(q):
            return r_frame @ np.asarray(q, float) + org

        def wrist_of(spec):
            if isinstance(spec, str):
                return wrist_g
            return at(spec(t) if callable(spec) else spec)

        def turn_of(spec):
            return r_g if isinstance(spec, str) else r_frame @ spec
        wrist = wrist_of(a[2]) + (wrist_of(b[2]) - wrist_of(a[2])) * u
        r_h = quat_slerp(turn_of(a[3]), turn_of(b[3]), u)
        mr, _ = solve_arm(sk, p, "r", wrist, r_h, pole_r, twists=twists, clamp_hand=True)
        ml, _ = solve_arm(sk, p, "l", at(fg), r_frame @ support, pole_l, twists=twists, clamp_hand=True)
        # The weapon bone under the moving right hand, so the weapon's frame stays (r_frame, org).
        wp = p.world()
        r_wb = r_frame @ weapon.rs.T
        t_wb = org - r_wb @ (weapon.pos - weapon.rs @ weapon.grip)
        rh, th = wp["hand_r"]
        r_loc = rh.T @ r_wb
        off = rh.T @ (t_wb - th) - (hw - r_loc @ hw)
        p.layer["weapon"] = r_loc
        offsets.append(off)
        misses.append(max(mr, ml))
        frames.append((float(t), p))
    fix_gimbal(sk, frames)
    LAST[name] = frames
    clip = clip_from(name, [(t, p.keys()) for t, p in frames], end, spine=[(t, aim.layer["spine"]) for t, _ in frames], pelvis=aim.world()["pelvis"][0])
    for tr in clip["tracks"]:
        if tr["bone"] == "weapon":
            for k, off in zip(tr["keys"], offsets):
                k["offset"] = [round(float(x), 5) for x in off]
    hq = Rotation.from_matrix(r_sock.T @ turn_h).as_quat()
    clip["action"] = {"markers": {"grab": g, "pull": pl, "release": rl},
                      "reach_right": [reach("handle", 0.46, g, rl, 1.08, wrist_sock, hq)]}
    return clip, max(misses)


def merge(path, folder, clips, skel):
    """Replace the clips of these names in the set at `path` (or add them), keep the rest."""
    doc = json.load(open(path)) if os.path.exists(path) else {"format": "genos-clip-set", "version": 1, "key": existing_key(path), "skeleton": skel, "clips": []}
    doc["clips"] = [c for c in doc["clips"] if c["name"] not in clips] + list(clips.values())
    os.makedirs(folder, exist_ok=True)
    out = os.path.join(folder, os.path.basename(path))
    with open(out, "w") as fh:
        json.dump(doc, fh, separators=(",", ":"))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--out", default="genos-debug/soldier/a3/actions")
    ap.add_argument("--wear", choices=["body", "coat", "carrier", "all"], default="all")
    ap.add_argument("--rifle", default="assets/meshes/m4_rifle.json")
    ap.add_argument("--pistol", default="assets/meshes/pistol.json")
    ap.add_argument("--rifle-weapon", default="assets/weapons/m4_rifle.weapon")
    ap.add_argument("--pistol-weapon", default="assets/weapons/pistol.weapon")
    ap.add_argument("--ak", default="assets/meshes/ak_rifle.json")
    ap.add_argument("--ak-weapon", default="assets/weapons/ak_rifle.weapon")
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    sk = Skeleton(args.skeleton)
    rifle, pistol = Weapon(args.rifle), Weapon(args.pistol)
    fitted = foregrip_target(args.rifle)
    if fitted is not None:
        rifle.sockets["foregrip_l"] = fitted[1]
    rmech, pmech = Mech(args.rifle_weapon, args.rifle), Mech(args.pistol_weapon, args.pistol)
    ak, akmech = Weapon(args.ak), Mech(args.ak_weapon, args.ak)
    load = lambda p: {c["name"]: c for c in json.load(open(p))["clips"]}  # noqa: E731
    pole_l = (0.4, -1.0, 0.6)
    if args.check:
        aim = aim_from(sk, load("assets/anims/humanoid_locomotion.clips")["aim_idle"])
        mine, _, _ = reload_clip(sk, aim, rifle, step=1 / 240, pole_r=POLE_R, pole_l=pole_l, ws_chest=RELOAD_WS["body"])
        stored = load("assets/anims/humanoid_combat.clips")["reload"]
        worst = 0.0
        for a, b in zip(mine["tracks"], stored["tracks"]):
            for ka, kb in zip(a["keys"][::24], b["keys"][::24]):
                worst = max(worst, float(np.degrees(np.linalg.norm(__import__("scipy.spatial.transform", fromlist=["Rotation"]).Rotation.from_matrix(rot(ka["rotation"]).T @ rot(kb["rotation"])).as_rotvec()))))
        print(f"{'PASS' if worst < 1.0 else 'FAIL'} check: the reload rebuilt from aim_idle is within {worst:.2f} deg of the stored clip")
        return 0 if worst < 1.0 else 1
    skel = {"path": "assets/rigs/humanoid.skeleton", "key": sk.key}
    folder = "assets/anims" if args.write else args.out
    wears = ["body", "coat", "carrier"] if args.wear == "all" else [args.wear]
    fails = 0
    pistol_clips = None
    for wear in wears:
        src = {"body": "assets/anims/humanoid_locomotion.clips", "coat": "assets/anims/humanoid_coat.clips", "carrier": "assets/anims/humanoid_carrier.clips"}[wear]
        aim = aim_from(sk, load(src)["aim_idle"])
        made = clips_for(sk, aim, rifle, rmech, "rifle", POLE_R, pole_l, back={"body": 0.0, "coat": 0.03, "carrier": 0.05}[wear],
                         # A7: the magazine change's workspace on the chest (the aim-relative one missed by 2 to 5 cm over the upright aim), `back` as before.
                         mag_ws=(RELOAD_WS[wear][0], np.subtract(RELOAD_WS[wear][1], (0.0, 0.0, {"body": 0.0, "coat": 0.03, "carrier": 0.05}[wear]))))
        for name, (clip, miss) in made.items():
            ok = miss < 0.01
            fails += not ok
            print(f"{'PASS' if ok else 'FAIL'} {wear} {name}: {clip['duration']:.2f} s, hands on their targets within {miss * 100:.2f} cm; markers {clip['action']['markers']}")
        charge, miss = charge_clip(sk, aim, ak, akmech, POLE_R, pole_l)
        fails += not miss < 0.01
        print(f"{'PASS' if miss < 0.01 else 'FAIL'} {wear} charge_handle_r (AK): {charge['duration']:.2f} s, hands on their targets within {miss * 100:.2f} cm; markers {charge['action']['markers']}")
        clips = {n: c for n, (c, _) in made.items()}
        clips["charge_handle_r"] = charge
        if wear == "body":
            paim = aim_from(sk, load("assets/anims/humanoid_pistol.clips")["aim_idle"])
            pmade = clips_for(sk, paim, pistol, pmech, "pistol", (-0.6, -1.0, 0.0), (0.6, -1.0, 0.0))
            for name, (clip, miss) in pmade.items():
                ok = miss < 0.01
                fails += not ok
                print(f"{'PASS' if ok else 'FAIL'} pistol {name}: {clip['duration']:.2f} s, hands on their targets within {miss * 100:.2f} cm; markers {clip['action']['markers']}")
            pistol_clips = {n: c for n, (c, _) in pmade.items()}
            clips["rack_slide"] = pistol_clips["rack_slide"]
            clips["slide_release"] = pistol_clips["slide_release"]
            print("wrote", merge("assets/anims/humanoid_combat.clips", folder, clips, skel))
            print("wrote", merge("assets/anims/humanoid_pistol.clips", folder, pistol_clips, skel))
        else:
            print("wrote", merge(f"assets/anims/humanoid_{wear}.clips", folder, clips, skel))
    print(f"SUMMARY {'PASS' if not fails else 'FAIL'}: {fails} clip(s) missed their targets")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
