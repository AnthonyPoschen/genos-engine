#!/usr/bin/env python3
"""The soldier's production upper-body clips (soldier v2 A3).

Usage (from the repository root):
  python3 -I tools/character/soldier_a3/upper.py [--write] [--out DIR] [--rifle PATH] [--pistol PATH]
      [--body GMESH] [--mesh-do PATH] [--skeleton PATH] [--skin GMESH]
      [--fit-pistol-grip] [--fit-pistol-support] [--wear body|coat|carrier]

--write     write the clip sets under assets/anims (default: under DIR)
--out DIR   work folder (default ./genos-debug/soldier/a3/clips)
--rifle     the rifle document (default assets/meshes/m4_rifle.json)
--pistol    the pistol document (default assets/meshes/pistol.json)
--body      the soldier body, for the face points of the cheek weld
            (default assets/source/soldier/body_cage.gmesh)
--mesh-do   the mesh_do binary that exports the body
            (default target/release/examples/mesh_do)
--skeleton  the rig (default assets/rigs/humanoid.skeleton)
--skin      the bound body for the shoulder hump gate
            (default genos-debug/soldier/a3/render/bound.gmesh)
--fit-pistol-grip     print the pistol's grip_r turn that keeps the right
                      wrist straightest, and stop
--fit-pistol-support  print the support hand's turn on the pistol
                      (PISTOL_SUPPORT) that keeps the left wrist
                      straightest, and stop
--wear      the outermost worn layer that gives `shoulder_pocket_r`
            (body.py WEAR_POCKET; default body). body writes the sets
            below; coat and carrier write only humanoid_<wear>.clips,
            that layer's option set: `aim_idle`, `carry`, `carry_aim`,
            `carry_crouch`, `regrip`, the aim grid, `fire` and `reload`
            with the butt on its pocket. Run carrier and coat before body
            (they read A1's aim_idle before body's write).

It reads A1's `aim_idle` (the bladed rifle stance, the hips 26 degrees to
the right) and `aim_idle_square` (the pistol's square stance) from
assets/anims/humanoid_locomotion.clips: run locomotion.py --write first.

It writes:
  humanoid_locomotion.clips  `aim_idle` (upper body replaced; the legs are
                             A1's), `carry`, `carry_aim` (the carry with the
                             spine square, under the aim), `carry_crouch`
                             and `regrip` (rifle)
  humanoid_directional.clips A1's `aim_walk_*` with the aim's upper body
  humanoid_aim.clips         `aim_c` and the 8 poses 45 degrees round it
  humanoid_combat.clips      `fire` (recoil and return) and `reload`
  humanoid_hands.clips       `relaxed_l`, `relaxed_r`, `fist_l`, `fist_r`
  humanoid_m4.clips          `grip_r`, `support_l` (the handguard), and the
                             foregrip options' `support_l_vertical`,
                             `support_l_angled`
  humanoid_pistol.clips      the pistol option's set: `grip_r`, `support_l`,
                             `carry`, `regrip`, `aim_idle`, `aim_c` and its
                             grid, `fire`

The aim: the rifle's sight line goes through the right eye with the eye 9 cm
behind the grip, the butt's upper half in the shoulder pocket, the head
upright (its forward axis on the aim, so the animator's look leaves it), and
the cheek on the stock. A least-squares solve finds the chest, neck, head
cant, right clavicle and the rifle's cant. A7: the stance is bladed and
upright (body.py `stance`): no side bend of the spine and the chest, the
head's roll at most HEAD_ROLL_MAX, the torso's lean at most LEAN_MAX from
the hips, the shoulder line at SHOULDER_AIM. Each aim grid pose is a least
squares over the hips' turn and roll over the planted feet, the feet's
pivot, the upper body's roll about the bore and the spine's share (the side
bend 0, the waist's twist at most WAIST_GOAL); its low row bends the hips
and the knees. The carry is
the low ready of TC 3-22.9 (figure 6-5): chest upright with a slight lean,
the butt on the plate carrier under the pocket, the muzzle 35 degrees down,
the head up, the elbows as low as the carrier's pouches let them be; the
crouched carry keeps the muzzle 35 degrees down. Gates on the dressed
soldier's kit (body.py KIT): the torso's twist (`twists`) and the arms'
clearance (`clearance`). It prints each gate (PASS or FAIL) and a summary.
"""
import argparse
import json
import os
import secrets
import subprocess
import sys

import numpy as np
from scipy.optimize import least_squares
from scipy.spatial.transform import Rotation

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from body import (MASK, CARRIER_FRONT, CARRY_AHEAD, WEAR_POCKET, pocket_of, CLEAR_MIN, CONTACT_MAX, FRONT_POUCHES, KIT, NEED, TWIST_MAX, WAIST_MAX, clearance, solve_leg, twists, SOCKET, UPPER, BUTT, elbow_bend, EYE_R, EYE_Z, MAG_POUCH_L, PISTOL_SIGHT, POCKET_R, SIGHT_Y, STOCK, SUPPORT_L, Pose, Skeleton, Weapon,  # noqa: E402
                  aim_dir, angle, first_keys, hold, look, matrix_euler, point, posture, rot, solve_arm, weapon_frame,
                  stance, LATERAL_MAX, HEAD_ROLL_MAX, LEAN_MAX, SHOULDER_LINE, FRONT_FOOT_MAX, REAR_FOOT, STAGGER, WIDTH, KNEE_SOFT, ELBOW_DROP, ELBOW_OUT,
                  neck_rom, clavicles, rom_ok, rom_text, past_limits, LIMITS, jl, NECK, NECK_FLEX_MAX, NECK_SIDE_MAX, NECK_TWIST_MAX, CLAVICLE_FWD_MAX, CLAVICLE_UP_MAX)
import skin as skin_mod  # noqa: E402

# The aim's shoulder posture (A8: "the carry shoves the shoulder bones
# forward"): a style goal for the solver, well inside the clavicle's joint
# limit (the skeleton's: protraction 25, elevation 45).
AIM_CLAVICLE_FWD = 15.0
AIM_CLAVICLE_UP = 10.0
# skel3: a steep row (the chest fixed, the rifle turned in the shoulder) may use the clavicles' range to the skeleton's
# limits and the cheek further back on the stock: at 15 / 10 and -0.21 the butt missed the pocket by 2.8 to 7 cm.
STEEP_CLAVICLE_FWD = 24.0
STEEP_CLAVICLE_UP = 30.0
STEEP_EYE_Z_MIN = -0.275  # skel4: -0.245 held the cheek forward and the butt 2.3 cm off the pocket aimed down
STEEP_BUTT_UP = 0.064  # skel4: the pocket under the pad's top (0.065); BUTT_UP, the pad's top (0.064 put the pocket 0.9 cm under the pad: the engine gate clamps it onto -0.066 to 0.065 of the rifle's origin)
STEEP_UP_SHOULDER_TOP = 0.03  # aimed up (skel3's value; skel4 r1: 0 there put the butt 1.5 cm off)
STEEP_SHOULDER_TOP = 0.0  # skel4: aimed down the head comes over the shoulder (0.03 held the shoulder 1.7 cm under the pocket the butt needs); aimed down the cheek comes down the stock toward the shoulder: at 0.065 the butt missed the pocket by 3 to 4 cm
STEEP_CANT = 15.0  # aimed up the pocket sat 3 cm outboard of the butt at 8
TORSO = ("spine_1", "spine_2", "chest")
LEGS = ("thigh_l", "thigh_r", "shin_l", "shin_r", "foot_l", "foot_r")  # skel3: the grid keeps the re-solved legs inside their limits too
LEAN = 8.0        # chest forward lean in the aim (model space), degrees (A7: 20 with a 40 degree neck roll leaned the torso toward the gun; the lean is the hips')
BLADE = -27.0     # chest yaw in the aim, a start (A7: the solve turns the chest to SHOULDER_AIM; round 5 held it at -36, the shoulder line 42)
FACE_YAW_BAND = 0.25  # skel4: degrees per unit of the hard band past HEAD_YAW_GOAL
HEAD_YAW_GOAL = 10.0  # skel3: the face's heading at most this far off the target's (aim_c was 27 with the eye on the sight)
FACE_PITCH_FREE = 12.0  # skel3: the face's pitch may differ from the aim's this much free (the eyes look up or down in their sockets)
NECK_CURVE_MAX = 10.0  # skel3: the neck's forward curve (rig.py CURVE) at most this far each way, degrees (20 stretched the steep rows' neck skin 1.65)
NECK_CURVE_SIDE_MAX = 14.0  # skel4, the lead: the face's heading wins (within HEAD_YAW_GOAL with the side curve); the neck correctives (tools/character/soldier_skel4/neck_correctives.py) take the skin's stretch
RELOAD_LOOK_TWIST = 12.0  # skel3: the reload's head turn toward the target at most this (degrees)
HEAD_FACE = 0.1  # the head faces the aim: the scale of its turn off it (radians) in the aim solve (A8: at 0.35 the head turned 36 degrees right of the target to put the eye over the stock)
SHOULDER_AIM = 30.0  # the shoulder line's turn the solve aims for, left forward (gate body.py SHOULDER_LINE 20 to 35)
HIP = 8.0         # the aim stance's hip bend: the pelvis turns forward, the thighs keep their turn
SPINE_LEAN = 8.0  # the aim stance's spine lean in the model (A7: the hips' bend, so the spine is straight on the pelvis; 14 bent it)
HIP_DOWN = 30.0   # more hip bend at the grid's low row (aim 45 degrees down; round 5: 25 left the down-right waist at 21)
HIP_UP = 24.0     # the top row: the hips tilt back (A7: 16 with the spine and the chest straight on the hips arched the chest 37 back of them; the chest pitched up over a level pelvis twisted the waist 23 at up-left)
KNEE_DROP = 0.04  # the low row: the pelvis lower (the knees bend), m
SIT_BACK = 0.03   # and further back, m
KNEE_DROP_UP = 0.02  # the top row: the pelvis this much lower (A7: the hips tilted back lifted a planted ball 0.8 to 1.6 cm at up-left), m
# A8: the rifle grid's steep rows use the body (the user: a 46 degree bend at the hips aimed down, 25 to 30 back aimed up).
LEAN_DOWN_MAX = 35.0   # skel4: aimed 45 down the knees bend into a crouch (STEEP_KNEE_DROP) and the straight back leans from the hips at most this far forward (body.py `stance` lean; 25 standing)
LEAN_BACK_MAX = 10.0   # aimed 45 up: at most this far back
STEEP_K_MIN = 0.2      # skel3: the back stays straight (FOLD_STEEP, ARCH_STEEP), so the chest takes only what the hips' lean gives it and the rifle turns in the shoulder over the neck chain's curve (rig.py CURVE). skel2 kept 1.0 after a retry at 0.5 (the rifle turns in the shoulder over the split neck): the butt missed the pocket by 1.9 to 9.1 cm and the right wrist went 11 to 16 deg past its limit, so the rows stay rigid on the chest; the chest's share of the pitch on the steep rows (1: the upper body rigid on the chest; below 1 the rest is the rifle's turn in the shoulder, solved again by solve_aim: with one neck bone it missed the pocket by 6 to 9 cm, so it waits for the split neck)
STEEP_HIP_DOWN = 8.0   # the hips' bend aimed 45 down (the knees bend instead)
STEEP_HIP_UP = 6.0     # the hips' tilt back aimed 45 up
STEEP_KNEE_DROP = 0.20  # skel4: aimed down the pelvis this much lower, a crouch (skel3: 0.10, 0.08 with a rounded back), m
STEEP_SIT_BACK = 0.08   # and back, m (skel3 0.04)
STEEP_HIP_RANGE = (-15.0, 40.0)  # the steep rows' hip bend the grid's least squares may choose (+ forward: aimed down the hips hinge)
FOLD_STEEP = 12.0      # skel3, the user: "move the body, not the neck or the back": aimed down the chest at most this far forward of the pelvis (a straight back; the hips hinge, the knees bend). A8 let the back round 65
ARCH_STEEP = 10.0      # skel3: aimed up the chest arches at most this far back of the pelvis; the arms and the rifle take the rest (A8 60)
CARRY_CHEST = -14.0  # the carry's chest yaw over the square hips (round 3: -22 twisted the waist 27 walking; A6: -4 with the left clavicle 55 forward; A8: the torso turns, gate 10 to 25 right)
CARRY_SPINE = -22.0  # the carry's spine key (the layer takes 30 %: the spine turns about half the chest's yaw)
CARRY_CLAV_L = -8.0  # the left clavicle's key in the carry (A6: -55, the shoulder shoved forward; gate at most 15 forward)
# The diagonal low ready (soldier A6, the user's two references): the muzzle
# 30 to 50 degrees down (the default leans to the higher, shallower one),
# turned across the body to the left; the butt high on the right chest.
CARRY_DOWN = 36.0
CARRY_ACROSS = 60.0
CROUCH_CARRY = {"down": 34.0, "across": 65.0, "butt_drop": 0.04}  # the crouched carry (the muzzle down in the world)
CROUCH_OFF_VEST = -0.008
CARRY_CANT = -20.0  # the rifle's roll about its bore (degrees, + turns its top to the left; -20 drops the right elbow from 1.36 m, forward of the chest, to 1.20 m by the side: the grip then turns the forearm under the front pouches)
CARRY_BUTT_DROP = 0.09  # the butt under the shoulder pocket, m
CARRY_BUTT_OUT = 0.075   # and outboard of it, m (A8: with the rifle on the vest, 0.02 put the right forearm 2.6 cm into the front pouch)
CARRY_OFF_VEST = 0.004  # the butt this far ahead of the worn layer's face at the pocket (A8: 0.055 left the stock and receiver 4.3 cm off the pouches; the engine gate wants at most 0.5 cm)
HIP_MAX = 34.0  # the grid's hip turn over planted feet at most (degrees; past it the feet step: a turn in place; the corners need 33)
FOOT_PIVOT_MAX = 8.0  # past HIP_MAX the grid's corners pivot the feet on their balls at most this far (degrees; round 5: the up-left corner needs 6 to 8 with the plate carrier)
WAIST_GOAL = 15.0  # the waist's twist the grid's yaw may reach, degrees (gate WAIST_MAX 20; A7: the engine read 20.4 at aim_l over 17 here)
# The cheek's place along the stock and the butt's height in the pocket are
# solved inside these ranges (TC 3-22.9: the butt is high enough in the
# shoulder for an upright head; each firer finds the cheek's place).
EYE_Z_RANGE = (-0.21, -0.06)   # the eye along the bore from the rifle's origin (m; round 4: the butt on the vest puts the cheek further back on the stock; round 5: the body alone wants it 7 cm, -0.08 held it)
INBOARD = 0.001  # the butt at most this far inboard of the pocket (m; round 4: none, the worn layer's socket is where it sits)
BUTT_UP = 0.055    # the butt (BUTT, 1 cm under the middle of the pad) at most this far over the pocket (m; the pad spans -0.066 to 0.065, so the pocket stays on its face; A8: 0.065 put it 1.1 cm under the pad)
CANT_MAX = 8.0  # the rifle's roll about its bore in the aim at most (degrees, + its top to the left; A7: upright, the sight reaches the eye over the pocket by a slight cant)
POLE_R = (-0.35, -1.0, -0.25)   # right elbow: down, out a little, back
AIM_POLE_R = (-0.9, -0.65, -0.2)  # the aim's right elbow: out and down (A7, the user's photos: out a little below shoulder height; 18 cm under the shoulder and 7 out; POLE_R hung it 21 under and tucked; 10 under turned the aiming step's left forearm 0.36 of its peak speed, the gate 0.35)
POLE_L = (0.15, -1.0, 0.1)      # left elbow: down under the handguard
WRIST_MAX = 45.0  # a held weapon's grip keeps the shooting wrist within this bend, degrees
# The pistol's magazine base (the baseplate's middle) in its frame.
PISTOL_MAG = np.array([0.0, -0.128, -0.066])
# The support hand's turn in the pistol's frame (`--fit-pistol-support`: the left
# wrist straightest in the aim and the carry, its wrist on `foregrip_l`).
PISTOL_SUPPORT = (-0.97, -47.48, -157.42)
# The aim's posture limits (TC 3-22.9 figure 6-7: the head nearly upright, the
# rifle brought up to the eye, the chest not folded).
# A8: the neck and the clavicles keep their natural range (body.py NECK_*_MAX, CLAVICLE_*_MAX; A7 let the neck bend
# 45 to the side to keep the head level over the stock: the user saw the neck stretched). Move the body, not the neck.
SHOULDER_TOP = 0.065  # the right shoulder's skin top at least this far under the eye, m
FOLD_MAX = 35.0      # the chest's forward bend from the pelvis at every grid pose, degrees
ARCH_MAX = 30.0     # the chest's backward bend from the pelvis at every grid pose, degrees (A7: without the hips' roll the top row arched it 38)
FAILS = []
# Full-body poses for the renders: name -> [(time, Pose)].
PREVIEW = {}


def preview_set(sk):
    from body import full_keys
    clips = []
    for name, frames in PREVIEW.items():
        tracks = {}
        dur = max(t for t, _ in frames) or 1.0
        for t, p in frames:
            eul, off = full_keys(p)
            for b, e in eul.items():
                k = {"time": round(t, 4), "rotation": [round(float(v), 4) for v in e]}
                if b in off:
                    k["offset"] = [round(float(v), 5) for v in off[b]]
                tracks.setdefault(b, []).append(k)
        if len(frames) == 1:
            for b in tracks:
                tracks[b].append(dict(tracks[b][0], time=1.0))
        clips.append({"name": name, "duration": dur, "tracks": [{"bone": b, "keys": k} for b, k in tracks.items()]})
    return {"format": "genos-clip-set", "version": 1, "clips": clips}


def gate(ok, text):
    print(("PASS " if ok else "FAIL ") + text)
    if not ok:
        FAILS.append(text)


SK = None
WEAR = "body"  # the outermost worn layer that gives `shoulder_pocket_r` (--wear)


def twist_gate(name, w):
    """The torso's twist in a pose: spine and chest each at most TWIST_MAX on
    their parent, the chest at most WAIST_MAX on the pelvis."""
    t = twists(SK, w)
    gate(max(abs(t["spine"]), abs(t["chest"])) <= TWIST_MAX and abs(t["waist"]) <= WAIST_MAX,
         f"{name}: twist spine {t['spine']:+.1f} chest {t['chest']:+.1f} deg (at most {TWIST_MAX:.0f}), waist {t['waist']:+.1f} (at most {WAIST_MAX:.0f}); neck {t['neck']:+.1f}")
    return t


def stance_gate(name, w, yaw=0.0, lean=True, centre=False):
    """The bladed upright stance (body.py `stance`): the spine and chest's side
    bend summed at most LATERAL_MAX, the head's roll at most HEAD_ROLL_MAX,
    with `lean` the torso's forward lean at most LEAN_MAX, and at the
    `centre` aim the shoulder line, the feet and the knees."""
    s = stance(SK, w, yaw)
    if centre:
        print(f"INFO {name} stance: " + ", ".join(f"{k} {v:+.3f}" if k in ("stagger", "width") else f"{k} {v:+.1f}" for k, v in s.items()))
        face = w["head"][0] @ np.array([0.0, 0.0, 1.0])
        print(f"INFO {name} head: faces {np.degrees(np.arctan2(face[0], face[2])) - yaw:+.1f} deg off the aim heading (+ left), {np.degrees(np.arcsin(np.clip(face[1], -1, 1))):+.1f} up")
    gate(abs(s["lateral"]) <= LATERAL_MAX, f"{name}: spine and chest side bend {s['lateral']:+.1f} deg summed (at most {LATERAL_MAX:.0f})")
    gate(abs(s["head_roll"]) <= HEAD_ROLL_MAX, f"{name}: head roll {s['head_roll']:+.1f} deg (at most {HEAD_ROLL_MAX:.0f})")
    if lean:
        gate(s["lean"] <= LEAN_MAX, f"{name}: torso lean {s['lean']:+.1f} deg forward (at most {LEAN_MAX:.0f})")
    else:
        print(f"INFO {name}: torso lean {s['lean']:+.1f} deg forward (not gated off the centre row)")
    if centre:
        lo, hi = SHOULDER_LINE
        gate(lo <= s["shoulders"] <= hi, f"{name}: shoulder line {s['shoulders']:+.1f} deg, left forward ({lo:.0f} to {hi:.0f})")
        gate(abs(s["front_foot"]) <= FRONT_FOOT_MAX and REAR_FOOT[0] <= s["rear_foot"] <= REAR_FOOT[1],
             f"{name}: front foot {s['front_foot']:+.1f} deg off the target line (at most {FRONT_FOOT_MAX:.0f}), rear foot out {s['rear_foot']:+.1f} ({REAR_FOOT[0]:.0f} to {REAR_FOOT[1]:.0f})")
        gate(STAGGER[0] <= s["stagger"] <= STAGGER[1] and WIDTH[0] <= s["width"] <= WIDTH[1],
             f"{name}: feet stagger {s['stagger'] * 100:.1f} cm ({STAGGER[0] * 100:.0f} to {STAGGER[1] * 100:.0f}), width {s['width'] * 100:.1f} cm ({WIDTH[0] * 100:.0f} to {WIDTH[1] * 100:.0f})")
        gate(all(KNEE_SOFT[0] <= s[k] <= KNEE_SOFT[1] for k in ("knee_l", "knee_r")),
             f"{name}: knees bent l {s['knee_l']:.1f} r {s['knee_r']:.1f} deg ({KNEE_SOFT[0]:.0f} to {KNEE_SOFT[1]:.0f})")
        gate(ELBOW_DROP[0] <= s["elbow_drop"] <= ELBOW_DROP[1] and s["elbow_out"] >= ELBOW_OUT,
             f"{name}: right elbow {s['elbow_drop'] * 100:.1f} cm under the shoulder ({ELBOW_DROP[0] * 100:.0f} to {ELBOW_DROP[1] * 100:.0f}), {s['elbow_out'] * 100:+.1f} cm out (at least {ELBOW_OUT * 100:.0f})")
    return s


def rom_gate(name, w):
    """The neck's and the clavicles' range (body.py `neck_rom`, `clavicles`)."""
    n, c, past = neck_rom(SK, w), clavicles(SK, w), past_limits(SK, w)
    gate(rom_ok(n, c, past), f"{name}: {rom_text(n, c, past)}")
    return n, c


def clear_gate(name, worst):
    """The arms against the kit: `worst` is ((bone, box), the margin over the
    box's rule in metres): a "clear" box at least CLEAR_MIN away, a "contact"
    box (the front pouches, the cummerbund) the sleeve at most CONTACT_MAX in."""
    (bone, box), c = worst
    rule = KIT[box][3]
    raw = c + NEED[rule]
    limit = f"at least {CLEAR_MIN * 100:.0f}" if rule == "clear" else f"contact, at most {CONTACT_MAX * 1000:.0f} mm in"
    if WEAR != "carrier":
        # The kit's boxes still keep the elbows where they clear a carrier, but none is worn here.
        print(f"INFO {name}: arm {raw * 100:+.1f} cm from the carrier's boxes ({bone} to {box}); no carrier worn ({WEAR}), not gated")
        return
    gate(c >= 0.0, f"{name}: arm {raw * 100:+.1f} cm from the kit ({bone} to {box}, {rule}: {limit}; margin {c * 100:+.1f})")


def worst_clear(sk, w, skip=()):
    return min(clearance(sk, w, skip).items(), key=lambda kv: kv[1])


def face_points(body, mesh_do, work):
    path = os.path.join(work, "face_points.json")
    if os.path.exists(path):
        return np.array(json.load(open(path)))
    os.makedirs(work, exist_ok=True)
    tmp = os.path.join(work, "face.gmesh")
    subprocess.run(["cp", body, tmp], check=True)
    subprocess.run([mesh_do, tmp, json.dumps([{"command": "save", "path": os.path.join(work, "face.json")}])], check=True, capture_output=True)
    doc = json.load(open(os.path.join(work, "face.json")))["mesh"]
    v = {x[0]: x[1:4] for x in doc["vertices"]}
    ids = [i for p in doc["parts"] if p["name"] in ("head", "jaw") for i in p["vertices"]]
    pts = np.array([v[i] for i in ids])
    keep = pts[(pts[:, 0] < 0.01) & (pts[:, 1] > 1.55) & (pts[:, 1] < 1.69) & (pts[:, 2] > 0.0)]
    json.dump(np.round(keep, 5).tolist(), open(path, "w"))
    for f in ("face.gmesh", "face.json", "face.json.history.json"):
        if os.path.exists(os.path.join(work, f)):
            os.remove(os.path.join(work, f))
    return keep


def stock_gap(face_world, r_rifle, at0):
    """Signed distance (m) from the face to the stock box: < 0 is into the stock."""
    q = (face_world - at0) @ r_rifle  # rifle-frame points, at0 = the rifle's origin in the world
    lo, hi = STOCK
    out = np.maximum(np.maximum(lo - q, q - hi), 0.0)
    outside = np.linalg.norm(out, axis=1)
    inside = np.min(np.minimum(q - lo, hi - q), axis=1)
    d = np.where(np.all((q > lo) & (q < hi), axis=1), -inside, outside)
    return float(d.min())


def base_pose(sk, clip, weapon_key, cancel=False):
    r, o = first_keys(clip)
    p = Pose(sk, r, o, weapon_key)
    if cancel:
        # The aim stance turns the pelvis; the spine turns back, so the chest's base is square.
        w = sk.pose({b: r.get(b, (0, 0, 0)) for b in sk.order}, o)
        p.base["spine"] = w["pelvis"][0].T
    return p


def place(sk, pose, weapon, r_frame, at, q, left_q, r_left, pole_r=POLE_R, pole_l=POLE_L):
    """Both hands on the weapon: its frame `r_frame` with point `q` at `at`; the left wrist on `left_q`."""
    r_h, wrist = hold(sk, pose, pose.world(), weapon, r_frame, at, q)
    miss_r, bend_r = solve_arm(sk, pose, "r", wrist, r_h, pole_r)
    w = pose.world()
    rr, at_ = weapon_frame(sk, w, weapon)
    target = at_(left_q)
    miss_l, bend_l = solve_arm(sk, pose, "l", target, rr @ r_left, pole_l)
    return miss_r, miss_l, bend_r, bend_l


def hinge(r_pelvis, r_thighs, deg):
    """The hip bend: the pelvis turned `deg` forward about its own x, each thigh turned back so it keeps its turn."""
    h = rot((deg, 0.0, 0.0))
    return r_pelvis @ h, [h.T @ t for t in r_thighs]


def yaw_of(r):
    """The heading (degrees, + left) of a turn's forward axis."""
    f = r @ np.array([0.0, 0.0, 1.0])
    return float(np.degrees(np.arctan2(f[0], f[2])))


def stance_base(sk, clip, weapon_key, chest_yaw=None):
    """The aim stance: the clip's first key with the hip bend, and the spine at
    SPINE_LEAN in the model, turned half way from the hips' heading to
    `chest_yaw` (the stance's own hips when None), so the spine and the chest
    share the waist's twist. The layer keys the same spine (the aim layer's
    30 % spine blend then changes nothing)."""
    p = base_pose(sk, clip, weapon_key)
    p.base = dict(p.base)
    p.base["pelvis"], (p.base["thigh_l"], p.base["thigh_r"]) = hinge(p.base["pelvis"], [p.base["thigh_l"], p.base["thigh_r"]], HIP)
    w = sk.pose({b: matrix_euler(m) for b, m in p.base.items()}, p.off)
    hips = yaw_of(w["pelvis"][0])
    yaw = hips if chest_yaw is None else hips + 0.5 * (chest_yaw - hips)
    p.base["spine"] = w["pelvis"][0].T @ rot((0.0, yaw, 0.0)) @ rot((SPINE_LEAN, 0.0, 0.0))
    p.layer["spine"] = p.base["spine"]
    return p


def neck_keys(sk, flex, side, twist):
    """The neck's and the head's local turns for the head's turn on the chest
    (body.py `neck_rom`): the swing (`flex` forward about x, `side` about the
    axis across the rest neck) after the `twist` about the rest neck (C7 to
    C1), split by the skeleton's head_turn share rule: the neck (neck_1 and
    neck_2, rig.py splits it again) takes their parts, the head the rest."""
    axes = jl.axes_of(sk.head("head") - sk.head("neck"))
    rule = LIMITS.share("head_turn")
    turn = {"flex": flex, "side": side, "twist": twist}
    d = jl.qmatrix(jl.compose(turn, axes))
    neck = jl.qmatrix(jl.compose({k: turn[k] * (rule[k][0] + rule[k][1]) for k in turn}, axes))
    return neck, neck.T @ d


def solve_aim(sk, base, rifle, face, skin=None, d=(0, 0, 1.0), chest=None, lean=(-LEAN_MAX, LEAN_MAX), start=None, pole_turn=None):
    """The rifle aim along `d` by least squares: the chest (fixed when
    `chest`, its model turn, is given), the head's turn on the chest (its
    flexion, side bend and twist inside the neck's range, body.py
    `neck_rom`), the right clavicle, the cheek's place along the stock, the
    butt's height in the pocket and the rifle's cant (A8: move the body, not
    the neck: the butt rides up the pocket, the rifle cants, the torso
    leans from the hips and the head comes forward over the stock; the
    neck stays inside NECK_FLEX_MAX, NECK_SIDE_MAX, NECK_TWIST_MAX and the
    clavicles inside CLAVICLE_FWD_MAX, CLAVICLE_UP_MAX). `lean`: the torso's
    lean band (body.py `stance`). `pole_turn`: the elbows' pole directions
    turned with the chest (skel3: a steep row's chest is pitched off the centre's)."""
    d = np.asarray(d, float) / np.linalg.norm(d)
    fixed = chest is not None

    def build(x):
        r_rifle = look(d, roll=x[11])
        p = base.copy()
        p.chest = chest if fixed else rot((x[0], x[1], x[2]))
        p.layer["neck"], p.layer["head"] = neck_keys(sk, x[3], x[4], x[5])
        # skel3: the neck's curve (rig.py CURVE): the lower neck forward or to the side, the upper neck and the head back.
        p.layer["neck_curve"] = rot((x[12], 0.0, x[13]))
        p.layer["clavicle_r"] = rot((0.0, x[6], x[7]))
        p.layer["clavicle_l"] = rot((0.0, -6.0, 0.0))
        w = p.world()
        eye = point(sk, w, "head", EYE_R)
        origin = eye - r_rifle @ np.array([0.0, SIGHT_Y, x[8]])
        return p, w, eye, origin, r_rifle

    lim = 0.5
    cl_fwd, cl_up, eye_lo, butt_up, cant = (STEEP_CLAVICLE_FWD, STEEP_CLAVICLE_UP, STEEP_EYE_Z_MIN, STEEP_BUTT_UP, STEEP_CANT) if fixed else (AIM_CLAVICLE_FWD, AIM_CLAVICLE_UP, EYE_Z_RANGE[0], BUTT_UP, CANT_MAX)
    aim_yaw = float(np.degrees(np.arctan2(d[0], d[2])))
    aim_pitch = float(np.degrees(np.arcsin(np.clip(d[1], -1.0, 1.0))))

    def resid(x):
        p, w, eye, origin, r_rifle = build(x)
        butt = origin + r_rifle @ (BUTT + np.array([0.0, x[9], 0.0]))
        pocket = point(sk, w, "clavicle_r", pocket_of(WEAR)) + w["chest"][0] @ np.array([x[10], 0.0, 0.0])
        hw = w["head"]
        gap = stock_gap(face @ hw[0].T + hw[1], r_rifle, origin)
        r = list((butt - pocket) / 0.002)
        if not fixed:
            r += [(x[0] - LEAN) / 4, (x[1] - BLADE) / 10, x[2] / 6]
        # The head: forward over the stock a little, square on the shoulders, facing the target as far as the twist lets it.
        r += [(x[3] - 8.0) / 12, x[4] / 6, x[6] / 12, x[7] / 12, (x[8] + 0.11) / 0.3, x[9] / 0.04, x[10] / 0.03, x[11] / 4]
        # skel3: the face's heading on the target (HEAD_YAW_GOAL), its pitch free by FACE_PITCH_FREE (the eyes turn in their sockets).
        f = w["head"][0] @ np.array([0.0, 0.0, 1.0])
        yaw_off = (float(np.degrees(np.arctan2(f[0], f[2]))) - aim_yaw + 180.0) % 360.0 - 180.0
        pitch_off = float(np.degrees(np.arcsin(np.clip(f[1], -1.0, 1.0)))) - aim_pitch
        # skel4: the face within HEAD_YAW_GOAL of the target is a hard band (the lead: a larger head turn is fine, the neck correctives take the stretch).
        if not fixed:  # the centre and side rows; on the steep rows (r1: the up rows' butt went 0.5 -> 1.5 cm) the soft term below
            r.append(max(0.0, abs(yaw_off) - HEAD_YAW_GOAL + 0.5) / FACE_YAW_BAND)
        r += [np.radians(yaw_off) / HEAD_FACE,
              np.radians(max(0.0, abs(pitch_off) - FACE_PITCH_FREE)) / HEAD_FACE, x[12] / 6.0, x[13] / 6.0]  # skel3: the curve only as far as it must go (20 and 14 stretched the neck skin 1.36)
        r.append((gap + 0.008) / 0.004)
        st = stance(sk, w, float(np.degrees(np.arctan2(d[0], d[2]))))
        r += [st["lateral"] / 0.3, max(0.0, st["lean"] - lean[1] + lim) / 0.2, max(0.0, lean[0] + lim - st["lean"]) / 0.2,
              max(0.0, abs(st["head_roll"]) - HEAD_ROLL_MAX + 2.5) / 0.2]  # 2.5: the shot rolls the head 1.5 more
        if not fixed:
            r.append((st["shoulders"] - SHOULDER_AIM) / 1.0)  # skel3 tried 4.0 for the face: the shoulder line fell to 18.6 (gate 20)
        n, c = neck_rom(sk, w), clavicles(sk, w)
        r += [max(0.0, abs(n["flexion"]) - NECK_FLEX_MAX + lim) / 0.2, max(0.0, abs(n["side"]) - NECK_SIDE_MAX + lim) / 0.2,
              max(0.0, abs(n["twist"]) - NECK_TWIST_MAX + lim) / 0.2]
        # Every neck bone and the right clavicle inside its skeleton limit.
        past = past_limits(sk, w, ("neck_1", "neck_2", "head", "clavicle_r", "clavicle_l"))
        r += [past.get(b, 0.0) / 0.02 for b in ("neck_1", "neck_2", "head", "clavicle_r", "clavicle_l")]
        r += [max(0.0, abs(c[k]) - cl_fwd + lim) / 0.2 for k in ("fwd_l", "fwd_r")]
        r += [max(0.0, c[k] - cl_up + lim) / 0.2 for k in ("up_l", "up_r")]
        if skin is not None:
            r.append(max(0.0, ((STEEP_SHOULDER_TOP if aim_pitch < 0 else STEEP_UP_SHOULDER_TOP) if fixed else SHOULDER_TOP) + 0.003 - skin_mod.shoulder_top(skin, sk, w)) / 0.002)
        return r

    fl, sd, tw = NECK_FLEX_MAX - lim, NECK_SIDE_MAX - lim, NECK_TWIST_MAX - lim
    lo = [-10, BLADE - 15, -20, -fl, -sd, -tw, lim - cl_fwd, -cl_up, eye_lo, -butt_up, 0.0, -cant] + [-NECK_CURVE_MAX, -NECK_CURVE_SIDE_MAX]
    hi = [40, 10, 20, fl, sd, tw, cl_fwd - lim, cl_up, EYE_Z_RANGE[1], 0.0, INBOARD, cant] + [NECK_CURVE_MAX, NECK_CURVE_SIDE_MAX]
    starts = [np.array([LEAN, BLADE, 0, 8.0, 0.0, tw * 0.8, 0, 0, z, -0.02, 0.0, 0.0, c, 0.0]) for z in (-0.11, -0.15, -0.18) for c in (0.0, 10.0)]
    if start is not None:
        # Over a fixed chest (the steep rows): the centre's answer and the head flexed or extended from it.
        start = np.concatenate([start, np.zeros(max(0, 14 - len(start)))])
        starts = [np.concatenate([start[:3], [f], start[4:7], [u], start[8:]]) for f in (start[3], -25.0, -12.0, 15.0) for u in (start[7], 15.0)]
    sol = min((least_squares(resid, np.clip(s, np.add(lo, 1e-6), np.subtract(hi, 1e-6)), diff_step=1e-3, bounds=(lo, hi)) for s in starts), key=lambda s: s.cost)
    p, w, eye, origin, r_rifle = build(sol.x)
    butt = origin + r_rifle @ (BUTT + np.array([0.0, sol.x[9], 0.0]))
    pocket = point(sk, w, "clavicle_r", pocket_of(WEAR)) + w["chest"][0] @ np.array([sol.x[10], 0.0, 0.0])
    gap = stock_gap(face @ w["head"][0].T + w["head"][1], r_rifle, origin)
    info = {"x": np.round(sol.x[:8], 2).tolist(), "eye_z": float(sol.x[8]), "butt_up": float(-sol.x[9]), "sol": sol.x.copy(),
            "butt_miss": float(np.linalg.norm(butt - pocket)), "cheek": gap, "inboard": float(sol.x[10]), "cant": float(sol.x[11]),
            "neck": neck_rom(sk, w), "clavicles": clavicles(sk, w), "curve": np.round(sol.x[12:14], 1).tolist()}
    f = w["head"][0] @ np.array([0.0, 0.0, 1.0])
    info["face_yaw"] = (float(np.degrees(np.arctan2(f[0], f[2]))) - aim_yaw + 180.0) % 360.0 - 180.0
    info["face_pitch"] = float(np.degrees(np.arcsin(np.clip(f[1], -1.0, 1.0)))) - aim_pitch
    left = rifle.sockets["foregrip_l"]
    turn = np.eye(3) if pole_turn is None else pole_turn
    m = place(sk, p, rifle, r_rifle, origin, np.zeros(3), left, rot(SUPPORT_L), pole_r=turn @ np.asarray(AIM_POLE_R, float), pole_l=turn @ np.asarray(POLE_L, float))
    info.update(miss_r=m[0], miss_l=m[1], wrist_r=m[2], wrist_l=m[3])
    return p, info


def clear_pole(sk, pose, side, pole, margin=0.003, skip=()):
    """Re-solve one arm (its wrist and hand turn kept) with the elbow turned
    round the shoulder-wrist line: the lowest elbow whose arm clears the kit
    (`clearance`) by `margin`, the clearest when none does. The pose's own
    elbow (from `pole`) stays when it clears. Returns the pole used and the
    clearance."""
    w = pose.world()
    hd = f"hand_{side}"
    wrist = point(sk, w, hd, sk.head(hd))
    r_hand = w[hd][0]
    s = point(sk, w, f"upper_arm_{side}", sk.head(f"upper_arm_{side}"))
    axis = (wrist - s) / np.linalg.norm(wrist - s)
    clear, low = None, None
    for a in np.arange(-180.0, 180.0, 5.0):
        q = Rotation.from_rotvec(np.radians(a) * axis).as_matrix() @ np.asarray(pole, float)
        trial = pose.copy()
        solve_arm(sk, trial, side, wrist, r_hand, q)
        tw = trial.world()
        c = min(v for (b, k), v in clearance(sk, tw, skip).items() if b.endswith(side))
        # skel3: an elbow that puts the arm past its limits clears nothing (aim_d's upper arm went 98 degrees past).
        c -= 0.01 * sum(past_limits(sk, tw, (f"upper_arm_{side}", f"forearm_{side}", f"hand_{side}")).values())
        # Low and in: the elbow's height plus half its reach out past the shoulder.
        e = (point(sk, tw, f"forearm_{side}", sk.head(f"forearm_{side}")) - s) @ tw["chest"][0]
        y = e[1] + 0.5 * abs(e[0]) + 0.002 * abs(a) / 5.0
        if clear is None or c > clear[1]:
            clear = (q, c)
        if c >= margin and (a == 0.0 or low is None or y < low[2]) and not (low is not None and low[3] == 0.0):
            low = (q, c, y, a)
    best = low[:2] if low is not None else clear
    solve_arm(sk, pose, side, wrist, r_hand, best[0])
    return best


INDEX = ("index_1_r", "index_2_r", "index_3_r")
INDEX_UP = 22.0  # the indexed finger's turn up from the bore, degrees (its tip lies on the receiver over the trigger guard; at 8 it ran 1.8 cm under the trigger's pivot)


def indexed_grip(sk, pose, weapon, grip_clip, up=INDEX_UP):
    """`grip_clip` (a right-hand grip pose) with the index finger indexed
    (soldier A6): straight, along the weapon's bore and `up` degrees over it,
    so it lies along the receiver above the trigger guard, off the trigger.
    The weapon rides the hand, so the keys hold in every pose; `pose` is any
    pose that holds `weapon`."""
    loc = pose.locals()
    w0 = pose.world()
    eul = {b: matrix_euler(m) for b, m in loc.items()}
    eul["chest"] = matrix_euler(w0["spine"][0].T @ pose.chest)
    keys = first_keys(grip_clip)[0]
    for b in INDEX:
        if b in keys:
            eul[b] = keys[b]
    w = sk.pose(eul, pose.off)
    rr, _ = weapon_frame(sk, w, weapon)
    target = rr @ np.array([0.0, np.sin(np.radians(up)), np.cos(np.radians(up))])
    parent_new = w["hand_r"][0]
    parent_old = w["hand_r"][0]
    made = {}
    for i, b in enumerate(INDEX):
        seg = sk.head(INDEX[i + 1]) - sk.head(b) if i + 1 < len(INDEX) else sk.head(b) - sk.head(INDEX[i - 1])
        r = parent_new @ (parent_old.T @ w[b][0])
        d = r @ seg
        d /= np.linalg.norm(d)
        axis = np.cross(d, target)
        s = np.linalg.norm(axis)
        turn = Rotation.from_rotvec(axis / s * np.arctan2(s, d @ target)).as_matrix() if s > 1e-9 else np.eye(3)
        r_new = turn @ r
        made[b] = [round(float(v), 4) for v in matrix_euler(parent_new.T @ r_new)]
        parent_old, parent_new = w[b][0], r_new
    out = json.loads(json.dumps(grip_clip))
    tracks = {t["bone"]: t for t in out["tracks"]}
    for b, e in made.items():
        if b in tracks:
            for k in tracks[b]["keys"]:
                k["rotation"] = e
        else:
            out["tracks"].append({"bone": b, "keys": [{"time": 0.0, "rotation": e}]})
    return out


def carry_pose(sk, base, rifle, down=CARRY_DOWN, across=CARRY_ACROSS, butt_drop=CARRY_BUTT_DROP, ahead=None, chest_yaw=CARRY_CHEST, butt_out=CARRY_BUTT_OUT, cant=CARRY_CANT,
               clav_l=CARRY_CLAV_L, chest_lean=3.0, spine_yaw=0.0, pole_r=(-0.6, -1.0, -0.3), pole_l=(0.5, -1.0, -0.2), head_down=0.0, twist_cap=NECK_TWIST_MAX - 5.0):
    """The diagonal low ready (soldier A6): the rifle across the front of the
    body, against the outermost worn layer. The butt high on the right side
    of the chest (`butt_drop` under the shoulder pocket, `butt_out` outboard
    of it), the muzzle `down` degrees under the horizontal and `across`
    degrees to the left, ending by the left hip; the right hand on the pistol
    grip at the stomach, the left hand under the handguard (or on the fitted
    foregrip) by the left hip, both elbows close in. The chest upright, the
    head up; the elbows as low as the carrier and its pouches let them be
    (`clear_pole`). A8 (the user: "the carry shoves the shoulder bones
    forward instead of twisting the body; the gun should be against the
    vest, not floating"): the torso turns right (`chest_yaw`, the spine
    takes about half), the clavicles stay near rest (`clav_l`), the head
    looks ahead as far as the neck's twist goes, and the rifle lies on the
    vest (`ahead`: the butt this far off the worn face, the receiver on the
    pouches)."""
    p = base.copy()
    p.chest = rot((chest_lean, chest_yaw, 0.0))
    if spine_yaw:
        # The spine takes about half the chest's turn (the layer blends it 30 % toward this key).
        p.layer["spine"] = rot((0.0, spine_yaw, 0.0))
    p.layer["clavicle_r"] = rot((0.0, 4.0, -3.0))
    p.layer["clavicle_l"] = rot((0.0, clav_l, 0.0))
    # The head level and ahead, its twist on the turned chest inside the neck's range.
    p.layer["neck"], p.layer["head"] = neck_keys(sk, head_down - chest_lean, 0.0, float(np.clip(-chest_yaw, -twist_cap, twist_cap)))
    w = p.world()
    r_rifle = look(aim_dir(across, -down), roll=cant)
    # The butt rests on the outermost worn layer's face (WEAR), under and outboard of the pocket.
    ahead = CARRY_AHEAD[WEAR] + CARRY_OFF_VEST if ahead is None else ahead
    pocket = point(sk, w, "clavicle_r", POCKET_R) + np.array([0.0, -butt_drop, 0.0]) + w["chest"][0] @ np.array([-butt_out, 0.0, ahead])
    origin = pocket - r_rifle @ BUTT
    m = place(sk, p, rifle, r_rifle, origin, np.zeros(3), rifle.sockets["foregrip_l"], rot(SUPPORT_L), pole_r=pole_r, pole_l=pole_l)
    if WEAR == "carrier":
        # Only the carrier stands out from the body: elsewhere the arms keep their poles (the bare-body low ready).
        clear_pole(sk, p, "r", pole_r)
        clear_pole(sk, p, "l", pole_l, margin=0.016)  # skel4: 0.012 left the engine's still carry 0.3 cm past the front pouch's contact. A8: on the engine's path the left forearm sits 1.5 cm nearer the kit than here (0.003: 0.6 cm into the plate's clear zone; 0.012: 0.8 cm into the front pouch)
    return p, {"miss_r": m[0], "miss_l": m[1], "wrist_r": m[2], "wrist_l": m[3]}


def crouch_carry_pose(sk, base, rifle, chest_yaw=CARRY_CHEST + 1.5, **kw):  # A8: crouched the look turned the neck 15.3 on the 14 degree chest
    """The low ready, crouched: the carry layer's anchor gives way to the
    crouch, so the chest is the crouch's (its lean, the carry's yaw) and the
    arms hold the muzzle `down` (35) degrees in the world, not 35 more than
    the lean. Returns the pose, the hold info and the clip's chest key: the
    layer blends the chest 70 % toward its key over the crouch's own, so the
    key is past the wanted turn by that share."""
    p = base.copy()
    loc = p.locals()
    w = p._fk(loc)
    lean = float(np.degrees(np.arcsin(-(w["chest"][0] @ [0, 0, 1])[1])))
    want = rot((lean, chest_yaw, 0.0))
    # Crouched the left arm is short of the standing carry's foregrip (it hung straight, 1.1 cm off): the butt higher and closer, the muzzle less across.
    for k, v in CROUCH_CARRY.items():
        kw.setdefault(k, v)
    if "ahead" not in kw:
        kw["ahead"] = CARRY_AHEAD[WEAR] + CROUCH_OFF_VEST
    held, info = carry_pose(sk, base, rifle, chest_lean=lean, chest_yaw=chest_yaw, head_down=0.5 * lean, twist_cap=NECK_TWIST_MAX - 10.0, **kw)  # crouched the chest blends 70 % to its key: the engine read 5 more twist
    local_b = loc["chest"]
    local_t = w["spine"][0].T @ want
    key = local_b @ Rotation.from_rotvec(Rotation.from_matrix(local_b.T @ local_t).as_rotvec() / MASK["chest"]).as_matrix()
    return held, info, key, lean


def grid_pose(sk, center, yaw, pitch, spine_share=0.5):
    """The aim turned by (yaw, pitch) about the chest; the spine takes `spine_share` of the turn."""
    turn = rot((0, yaw, 0)) @ rot((-pitch, 0, 0))
    rv = Rotation.from_matrix(turn).as_rotvec()
    s = Rotation.from_rotvec(rv * spine_share).as_matrix()
    p = center.copy()
    p.chest = turn @ center.chest
    return p, s


def grid_clip(sk, center, name, yaw, pitch, spine_share=0.5, upper=None):
    """An aim offset pose as the engine plays it: each key is added (local,
    after the base) to the aim stance under the aim layer. A7: one least
    squares per pose over the hips' turn over the planted feet (the legs
    re-solved), the feet's pivot on their balls (past HIP_MAX, at most
    FOOT_PIVOT_MAX), the upper body's roll
    about the bore (the head and the rifle with it, the head's roll at most
    HEAD_ROLL_MAX) and the spine's share of the turn: the spine and the chest
    bend no more than LATERAL_MAX to the side (body.py `stance`), the waist's
    twist at most WAIST_GOAL, the spine and the chest share it evenly, the
    chest at most FOLD_MAX forward of the pelvis and ARCH_MAX back. The low row bends the hips
    by up to HIP_DOWN about the aim's pitch axis and the knees (the pelvis
    KNEE_DROP lower and SIT_BACK back); the top row tilts them back HIP_UP.
    The chest's model turn is the aim turned by (yaw, pitch) and rolled about
    the bore. Returns the clip and the composed world pose.

    A8, `upper` (the rifle: {"rifle", "face", "skin", "start"}): the steep
    rows use the body, not the neck. The chest takes only part of the
    pitch (`k`, least squares: as much as the torso's lean band lets it,
    LEAN_DOWN_MAX forward aimed down with the knees bent, LEAN_BACK_MAX back
    aimed up), the hips bend STEEP_HIP_DOWN or STEEP_HIP_UP, and the rest of
    the pitch is the rifle's turn in the shoulder: the neck, the head, the
    right clavicle, the cheek and the butt are solved again (`solve_aim`
    with the chest fixed) inside the neck's and the clavicles' range."""
    if yaw == 0 and pitch == 0:
        # The reference pose is the centre itself: the engine stores each pose
        # minus it, so a solved centre off the stance (A7: the hips 4.7 degrees)
        # put every engine pose 4.4 degrees off this script's.
        return _grid_pose(sk, center, name, 0.0, 0.0, spine_share, 0.0, 0.0, 0.0)
    w0 = center.world()
    pelvis0 = yaw_of(w0["pelvis"][0])
    roll0 = stance(sk, w0)["head_roll"]
    balls0 = [point(sk, w0, f"toes_{s}", sk.head(f"toes_{s}")) for s in "lr"]

    steep = upper is not None and pitch != 0

    def resid(v):
        hip_yaw, pivot, phi, share, k, hb = v
        clip_v, w = _grid_pose(sk, center, name, yaw, pitch, share, hip_yaw, pivot, phi, k=k, steep=steep, hip_bend=hb if steep else None)
        fold_max = FOLD_STEEP if steep and pitch < 0 else FOLD_MAX
        t, s = twists(sk, w), stance(sk, w, yaw)
        hips = yaw_of(w["pelvis"][0]) - pelvis0 - pivot
        # The balls stay planted: a rolled hip out of the leg's reach lifts one.
        balls = max(np.linalg.norm(point(sk, w, f"toes_{x}", sk.head(f"toes_{x}")) - b0) for x, b0 in zip("lr", balls0))
        return [s["lateral"] / 0.3, max(0.0, abs(s["head_roll"]) - HEAD_ROLL_MAX + 3.0) / 0.2,  # A7: the engine read 12.0 at aim_dl over 9.5 here
                max(0.0, abs(t["waist"]) - WAIST_GOAL) / 0.2, t["waist"] / 15.0, (t["spine"] - t["chest"]) / 2.0, max(0.0, max(abs(t["spine"]), abs(t["chest"])) - TWIST_MAX + 1.0) / 0.2,
                max(0.0, abs(hips) - HIP_MAX + 0.3) / 0.1, pivot / 4.0, (s["head_roll"] - roll0) / 6.0,
                max(0.0, posture(sk, w)["fold"] - fold_max + 2.0) / 0.2, max(0.0, -posture(sk, w)["fold"] - (ARCH_STEEP if steep else ARCH_MAX)) / 0.2, max(0.0, balls - 0.003) / 0.0005,
                # A8: the torso's lean band on the steep rows; the chest takes as much of the pitch as it allows.
                (max(0.0, s["lean"] - LEAN_DOWN_MAX + 2.0) if steep else 0.0) / 0.2, (max(0.0, -LEAN_BACK_MAX + 1.0 - s["lean"]) if steep else 0.0) / 0.2, (k - 1.0) / 0.5, (hb - h0) / 20.0,
                # skel3: the body first: the hips take the lean to the band's end before the rifle turns in the shoulder.
                ((s["lean"] - (LEAN_DOWN_MAX - 1.0 if pitch < 0 else 1.0 - LEAN_BACK_MAX)) / 1.0 if steep else 0.0)] + \
            [past_limits(sk, w, TORSO + LEGS).get(b, 0.0) / 0.02 for b in TORSO + LEGS] + \
            [key_past(clip_v, b) / 0.02 for b in LEGS]  # skel4: the stored leg keys (added over the stance) inside the limits too: genos-assets checks them
    best = None
    k_lo = min(STEEP_K_MIN, 1.0 - 1e-6) if steep else 1.0 - 1e-6
    h0 = STEEP_HIP_DOWN * max(0.0, -pitch) / 45.0 - STEEP_HIP_UP * max(0.0, pitch) / 45.0
    hb_lo, hb_hi = (STEEP_HIP_RANGE if steep else (h0 - 1e-6, h0 + 1e-6))
    lo_b, hi_b = [yaw - 70.0, -FOOT_PIVOT_MAX, -30.0, 0.15, k_lo, hb_lo], [yaw + 70.0, FOOT_PIVOT_MAX, 30.0, 0.95, 1.0, hb_hi]
    for start in ((yaw, 0.0, 0.0, spine_share, 1.0, h0), (0.6 * yaw, 0.0, 0.0, spine_share, 0.7 if steep else 1.0, h0)):
        sol = least_squares(resid, np.clip(np.array(start, float), np.add(lo_b, 1e-7), np.subtract(hi_b, 1e-7)), diff_step=1e-3, bounds=(lo_b, hi_b))
        if best is None or sol.cost < best.cost:
            best = sol
    hip_yaw, pivot, phi, share, k, hb = best.x
    print(f"INFO {name}: chest takes {k:.2f} of the pitch, hips bend {hb:+.1f} deg" if steep else f"INFO {name}: square grid pose")
    return _grid_pose(sk, center, name, yaw, pitch, share, hip_yaw, pivot, phi, k=k, steep=steep, upper=upper if steep and k < 0.995 else None, hip_bend=hb if steep else None)


def key_past(clip, bone):
    """How far `clip`'s key of `bone` (its first) is past the bone's limit, degrees (0 when it has none)."""
    for t in clip["tracks"]:
        if t["bone"] == bone and LIMITS.limit(bone):
            return max(0.0, LIMITS.excess(bone, jl.qeuler(t["keys"][0]["rotation"])) - 0.02)
    return 0.0


def _grid_pose(sk, center, name, yaw, pitch, spine_share, hip_yaw, pivot=0.0, phi=0.0, k=1.0, steep=False, upper=None, hip_bend=None):
    turn = rot((0, yaw, 0)) @ rot((-pitch * k, 0, 0))
    # The upper body rolled `phi` about the bore (the rifle, the head and the chest together: the eye stays on the sight line).
    target = Rotation.from_rotvec(np.radians(phi) * aim_dir(yaw, pitch)).as_matrix() @ turn @ center.chest
    hip_down, hip_up, knee_drop, sit_back = (STEEP_HIP_DOWN, STEEP_HIP_UP, STEEP_KNEE_DROP, STEEP_SIT_BACK) if steep else (HIP_DOWN, HIP_UP, KNEE_DROP, SIT_BACK)
    h = hip_down * max(0.0, -pitch) / 45.0 - hip_up * max(0.0, pitch) / 45.0 if hip_bend is None else hip_bend
    loc = center.locals()
    w0 = center._fk(loc)
    loc["chest"] = w0["spine"][0].T @ center.chest
    w0 = center._fk(loc)
    # The low row: the hips bend, the knees bend and the pelvis sits back.
    low = max(0.0, -pitch) / 45.0
    # A7: the top row lowers the pelvis a little too, so the legs reach the planted balls under the hips' tilt.
    drop = np.array([0.0, -knee_drop, -sit_back]) * low + np.array([0.0, -KNEE_DROP_UP, 0.0]) * max(0.0, pitch) / 45.0
    out = dict(loc)
    off = dict(center.off)
    r_root = w0["root"][0]
    # The hip turn on the root: the root's turn is the same in every base, so
    # a walking aim turns as the stance does (a turn keyed on the pelvis is
    # in the stance pelvis's frame, 32 degrees and a hip bend off the walk's:
    # the walking aim missed by 2.2 degrees). The bend on the pelvis, about
    # the aim's pitch axis.
    out["root"] = rot((0.0, hip_yaw, 0.0)) @ r_root
    pel_w = rot((0.0, yaw, 0.0)) @ rot((h, 0.0, 0.0)) @ rot((0.0, hip_yaw - yaw, 0.0)) @ w0["pelvis"][0]
    out["pelvis"] = out["root"].T @ pel_w
    if np.any(drop):
        off["pelvis"] = np.asarray(off.get("pelvis", np.zeros(3)), float) + drop
    # Past the hips' cap the feet pivot on their balls by `pivot` (the start
    # of a turn in place): each ankle turns about its ball, the ball stays.
    r_pivot = rot((0.0, pivot, 0.0))
    for s in "lr":
        knee = point(sk, w0, f"shin_{s}", sk.head(f"shin_{s}"))
        ankle = point(sk, w0, f"foot_{s}", sk.head(f"foot_{s}"))
        ball = point(sk, w0, f"toes_{s}", sk.head(f"toes_{s}"))
        ankle = ball + r_pivot @ (ankle - ball)
        knee = ball + r_pivot @ (knee - ball)
        solve_leg(sk, out, off, s, ankle, r_pivot @ w0[f"foot_{s}"][0], knee + (w0["pelvis"][0] @ np.array([0.0, 0.0, 0.2])))
    keys = {b: loc[b].T @ out[b] for b in ("root", "pelvis", "thigh_l", "thigh_r", "shin_l", "shin_r", "foot_l", "foot_r")}
    w = sk.pose({b: matrix_euler(m) for b, m in out.items()}, off)
    # The spine: its model turn moves `spine_share` of the way from the stance's to the chest's target turn (less the hips').
    sw0 = w0["spine"][0]
    hips = w["pelvis"][0] @ w0["pelvis"][0].T
    left = Rotation.from_matrix(target @ center.chest.T @ hips.T)
    sw = Rotation.from_rotvec(left.as_rotvec() * spine_share).as_matrix() @ hips @ sw0
    keys["spine"] = loc["spine"].T @ (w["pelvis"][0].T @ sw)
    out["spine"] = loc["spine"] @ keys["spine"]
    w = sk.pose({b: matrix_euler(m) for b, m in out.items()}, off)
    keys["chest"] = loc["chest"].T @ (w["spine"][0].T @ target)
    out["chest"] = loc["chest"] @ keys["chest"]
    w = sk.pose({b: matrix_euler(m) for b, m in out.items()}, off)
    src = center
    if upper is not None:
        # A8: the rest of the pitch in the shoulder: the upper body solved again over this pose's chest.
        p2 = center.copy()
        p2.base = dict(out)
        p2.off = off
        p2.layer["spine"] = out["spine"]
        p2.chest = w["chest"][0]
        turn = w["chest"][0] @ center.chest.T
        p3, info = solve_aim(sk, p2, upper["rifle"], upper["face"], upper["skin"], d=aim_dir(yaw, pitch), chest=w["chest"][0], start=upper["start"], pole_turn=turn)
        # skel3: every wear, so an elbow that puts a wrist past its limit turns round too.
        clear_pole(sk, p3, "r", turn @ np.asarray(AIM_POLE_R, float))
        clear_pole(sk, p3, "l", turn @ np.asarray(POLE_L, float))
        upper.setdefault("info", {})[name] = info
        src = center.copy()
        for b in UPPER:
            if b != "chest" and b in p3.layer:
                src.layer[b] = p3.layer[b]
        w = p3.world()
    # The clip: the centre's keys (as `aim_c`, with the stance's spine) each turned by its difference; the engine adds the difference from `aim_c`.
    clip = clip_from(name, [(0.0, src.keys())], 0, spine=[(0.0, center.layer["spine"])], pelvis=center.world()["pelvis"][0])
    for t in clip["tracks"]:
        if t["bone"] in keys:
            t["keys"][0]["rotation"] = [round(float(v), 4) for v in matrix_euler(rot(t["keys"][0]["rotation"]) @ keys.pop(t["bone"]))]
    clip["tracks"] += [{"bone": b, "keys": [{"time": 0.0, "rotation": [round(float(v), 4) for v in matrix_euler(k)]}]} for b, k in keys.items()]
    if np.any(drop):
        # The offset adds (the reference has no pelvis track).
        pk = next(t for t in clip["tracks"] if t["bone"] == "pelvis")["keys"][0]
        pk["offset"] = [round(float(v), 5) for v in drop]
    return clip, w


def clip_from(name, keyframes, duration, spine=None, pelvis=None):
    """`keyframes`: [(time, Pose.keys())]; `spine`: optional [(time, matrix)];
    `pelvis`: an optional constant matrix. With them the clip keys the stance
    the layer plays over (the masks leave those bones to the base) and its
    chest key is local under them: the chest's local key and the anchor's
    model turn then agree, and a layer's blend turns nothing on the way (the
    fire layer twisted the chest 9 degrees for a tick at each end when its
    chest key was the model turn over a turned pelvis)."""
    tracks = {}
    for t, keys in keyframes:
        for b, e in keys.items():
            tracks.setdefault(b, []).append({"time": round(t, 4), "rotation": [round(float(v), 4) for v in e]})
    if spine:
        tracks["spine"] = [{"time": round(t, 4), "rotation": [round(float(v), 4) for v in matrix_euler(m)]} for t, m in spine]
        p = np.eye(3) if pelvis is None else pelvis
        if pelvis is not None:
            tracks["pelvis"] = [{"time": k["time"], "rotation": [round(float(v), 4) for v in matrix_euler(pelvis)]} for k in tracks["spine"]]
        # The chest key is local: under the pelvis's and the spine's turn.
        sp = dict((round(t, 4), m) for t, m in spine)
        for k in tracks["chest"]:
            k["rotation"] = [round(float(v), 4) for v in matrix_euler((p @ sp[k["time"]]).T @ rot(k["rotation"]))]
    for keys in tracks.values():
        unwrap(keys)
    return {"name": name, "duration": duration, "tracks": [{"bone": b, "keys": k} for b, k in tracks.items()]}


def unwrap(keys):
    """Each key's Euler angles as the equivalent triple nearest the key before:
    the kernel interpolates each angle linearly, so a jump to the other triple
    (x + 180, 180 - y, z + 180) or across 360 turns the bone the long way."""
    prev = None
    for k in keys:
        x, y, z = k["rotation"]
        if prev is not None:
            best = None
            for cand in ((x, y, z), (x + 180.0, 180.0 - y, z + 180.0)):
                c = [v + 360.0 * round((p - v) / 360.0) for v, p in zip(cand, prev)]
                d = sum((a - b) ** 2 for a, b in zip(c, prev))
                if best is None or d < best[0]:
                    best = (d, c)
            x, y, z = best[1]
            k["rotation"] = [round(float(v), 4) for v in (x, y, z)]
        prev = k["rotation"]


def eye_line(sk, pose, weapon, sight):
    """The right eye's distance (m) from the sight line, and its place along the bore from the sight point."""
    w = pose.world()
    r, at = weapon_frame(sk, w, weapon)
    eye = point(sk, w, "head", EYE_R)
    o = at(sight)
    d = r @ np.array([0.0, 0.0, 1.0])
    v = eye - o
    along = float(v @ d)
    return float(np.linalg.norm(v - d * along)), along


def lerp_pose(sk, a, b, t):
    """Each layer key slerped from `a` to `b` (chest by its model turn)."""
    from body import quat_slerp
    p = a.copy()
    p.chest = quat_slerp(a.chest, b.chest, t)
    for k in set(a.layer) | set(b.layer):
        p.layer[k] = quat_slerp(a.layer.get(k, np.eye(3)), b.layer.get(k, np.eye(3)), t)
    return p


def smooth(x):
    x = min(max(x, 0.0), 1.0)
    return x * x * (3 - 2 * x)


# The rifle reload's workspace in the chest's rest frame, per worn layer (A7):
# the round 5 aim's (the muzzle 20 down, canted 35 right, 3 cm left, 12 down
# and 10 forward of the aim), kept in the chest's frame. Over the A7 aim (the
# chest 15 degrees squarer and upright) the aim-relative workspace put the
# left upper arm 3.5 cm into the front plate and left the wrist 1.6 cm short.
RELOAD_WS = {"carrier": ((-21.242, 20.835, -64.003), (0.0892, 1.4566, 0.4596)),
             "coat": ((-21.87, 21.389, -62.286), (0.0798, 1.4542, 0.4403)),
             "body": ((-28.804, 15.866, -59.03), (0.0492, 1.4777, 0.3719))}
# The rifle reload's workspace moved in the chest's rest frame, per worn layer:
# with the carrier 1.5 cm to the right, so the right upper arm clears the
# front plate on the way down (-0.1 cm at the round 5 place). The hand
# actions' magazine change (actions.py) keeps the round 5 place: moved, its
# left forearm's speed changed 5.5 degrees a tick at the seat (round 5: 3.0).
RELOAD_SHIFT = {"carrier": (-0.015, 0.0, 0.0), "coat": (0.0, 0.0, 0.0), "body": (0.0, 0.0, 0.0)}


def reload_clip(sk, aim, rifle, step=1 / 120, name="reload", mag=None, ws_turn=(20.0, -35.0), ws_off=(0.03, -0.12, 0.10), support=None,
                scale=1.0, seat=(0.04, 0.02, 0.02), pole_r=POLE_R, pole_l=POLE_L, strip=(0.14, -0.14, 0.04), ws_chest=None):
    """The magazine change (2.2 s times `scale`): the weapon comes off the
    aim into the workspace (`ws_turn`: muzzle down and cant, degrees;
    `ws_off`: the move in the chest's frame), canted so the magazine well
    faces the left hand; the left hand strips the magazine (at `mag` in the
    weapon's frame), goes to the pouch, brings a new one, seats it, hits the
    bolt or slide catch (`seat`), and goes back to the support grip as the
    weapon returns. `ws_chest` (Euler turn, point), when given, is the
    workspace in the chest's rest frame instead (the rifle: RELOAD_WS)."""
    w = aim.world()
    r0, at0 = weapon_frame(sk, w, rifle)
    origin0 = at0(np.zeros(3))
    chest0 = w["chest"]
    # The workspace, in the chest's frame: muzzle down, canted to the right, the butt (the arms) off the aim.
    r_ws = r0 @ rot((ws_turn[0], 0.0, 0.0)) @ rot((0.0, 0.0, ws_turn[1]))
    origin_ws = origin0 + chest0[0] @ np.array(ws_off)
    if ws_chest is not None:
        r_ws = chest0[0] @ rot(ws_chest[0])
        origin_ws = point(sk, w, "chest", np.array(ws_chest[1]))
    support = rot(SUPPORT_L) if support is None else support
    # The hand keeps the support turn (in the canted rifle's frame) at the pouch: a turn to a world grip pose spun it 10 degrees a tick.
    mag = rifle.sockets["magazine"] if mag is None else np.asarray(mag, float)
    # (time, rifle share toward the workspace, left wrist: ("rifle", point) or ("chest", point), hand turn: ("rifle"|"world", matrix))
    plan = [
        (0.0, 0.0, ("rifle", rifle.sockets["foregrip_l"]), ("rifle", support)),
        (0.35, 1.0, ("rifle", mag + np.array([0.05, -0.08, 0.0])), ("rifle", support @ rot((0, 0, 40)))),
        (0.55, 1.0, ("rifle", mag + np.array(strip)), ("rifle", support @ rot((0, 0, 40)))),
        (0.9, 1.0, ("chest", MAG_POUCH_L), ("rifle", support @ rot((0, 0, 40)))),
        (1.05, 1.0, ("chest", MAG_POUCH_L), ("rifle", support @ rot((0, 0, 40)))),
        (1.45, 1.0, ("rifle", mag + np.array(strip) + np.array([-0.01, 0.02, 0.0])), ("rifle", support @ rot((0, 0, 40)))),
        (1.65, 1.0, ("rifle", mag + np.array([0.05, -0.09, 0.0])), ("rifle", support @ rot((0, 0, 40)))),
        (1.85, 1.0, ("rifle", np.array(seat)), ("rifle", support)),
        (2.2, 0.0, ("rifle", rifle.sockets["foregrip_l"]), ("rifle", support)),
    ]
    plan = [(t * scale, *rest) for t, *rest in plan]
    end = 2.2 * scale
    # skel3: the head turns toward the target at most RELOAD_LOOK_TWIST (21 stretched the jaw skin 1.19 between neck_1 and neck_2).
    neck_up, head_up = neck_keys(sk, 0.0, 0.0, float(np.clip(-yaw_of(aim.chest), -RELOAD_LOOK_TWIST, RELOAD_LOOK_TWIST)))
    frames, pouch_miss, misses = [], [], []
    times = np.round(np.arange(0.0, end + 1e-6, step), 4)
    for t in times:
        i = max(j for j in range(len(plan)) if plan[j][0] <= t + 1e-9)
        a, b = plan[i], plan[min(i + 1, len(plan) - 1)]
        s = smooth((t - a[0]) / (b[0] - a[0])) if b[0] > a[0] else 0.0
        share = a[1] + (b[1] - a[1]) * s
        from body import quat_slerp
        p = aim.copy()
        r_frame = quat_slerp(r0, r_ws, share)
        org = origin0 + (origin_ws - origin0) * share
        # The head leaves the stock and comes up while the rifle is down, turned toward the target as far as the neck's twist goes
        # (A8: the head set level and square in the world twisted the neck 23 degrees on the bladed chest).
        p.layer["neck"] = quat_slerp(aim.layer.get("neck", np.eye(3)), neck_up, share)
        p.layer["head"] = quat_slerp(aim.layer.get("head", np.eye(3)), head_up, share)
        r_h, wrist = hold(sk, p, p.world(), rifle, r_frame, org, np.zeros(3))
        mr, _ = solve_arm(sk, p, "r", wrist, r_h, pole_r)
        w = p.world()
        rr, at = weapon_frame(sk, w, rifle)

        def where(spec):
            return at(spec[1]) if spec[0] == "rifle" else point(sk, w, "chest", spec[1])

        def turn(spec):
            return rr @ spec[1] if spec[0] == "rifle" else w["chest"][0] @ spec[1]
        target = where(a[2]) + (where(b[2]) - where(a[2])) * s
        hand = quat_slerp(turn(a[3]), turn(b[3]), s)
        ml, _ = solve_arm(sk, p, "l", target, hand, pole_l, clamp_hand=0.0 < t < end)
        misses.append(max(mr, ml))
        if 0.89 * scale <= t <= 1.06 * scale:
            w = p.world()
            pouch_miss.append(float(np.linalg.norm(point(sk, w, "hand_l", sk.head("hand_l")) - point(sk, w, "chest", MAG_POUCH_L))))
        frames.append((float(t), p))
        PREVIEW.setdefault(name if name != "reload" or rifle.sockets.get("magazine") is not None else name, []).append((float(t), p))
    fix_gimbal(sk, frames)
    frames = [(t, p.keys()) for t, p in frames]
    return clip_from("reload", frames, end, spine=[(t, aim.layer["spine"]) for t, _ in frames], pelvis=aim.world()["pelvis"][0]), min(pouch_miss), max(misses)


def fix_gimbal(sk, frames, near=80.0, width=0.08):
    """Keep each upper arm's key at most `near` degrees about y (the mesh
    kernel blends Euler keys, and an arm passing within a degree of 90 there
    blended 0.6 mm off the engine between keys): roll the upper arm about its
    own length by a bump round the times it comes close, and the forearm back
    (the forearm's head is on that line, so the elbow, the forearm and the hand
    keep their place). `frames`: [(time, Pose)], changed in place."""
    for side in "lr":
        ua, fa = f"upper_arm_{side}", f"forearm_{side}"
        axis = sk.head(fa) - sk.head(ua)
        axis /= np.linalg.norm(axis)
        near_t = [t for t, p in frames if abs(matrix_euler(p.layer[ua])[1]) > near]
        if not near_t:
            continue
        bump = np.array([max(np.exp(-((t - c) / width) ** 2) for c in near_t) for t, _ in frames])
        base = [(p.layer[ua], p.layer[fa]) for _, p in frames]
        def apply(deg):
            worst = 0.0
            for (t, p), b, (u0, f0) in zip(frames, bump, base):
                roll = Rotation.from_rotvec(np.radians(deg * b) * axis).as_matrix()
                p.layer[ua], p.layer[fa] = u0 @ roll, roll.T @ f0
                worst = max(worst, abs(matrix_euler(p.layer[ua])[1]))
            return worst
        # The smallest roll that keeps the arm off 90 about y; the best one when none does.
        tried = []
        for deg in (8.0, -8.0, 15.0, -15.0, 25.0, -25.0, 35.0, -35.0, 45.0, -45.0, 60.0, -60.0, 80.0, -80.0):
            tried.append((apply(deg), abs(deg), deg))
            if tried[-1][0] <= near:
                break
        else:
            apply(min(tried)[2])


def fire_clip(sk, aim, name="fire", kick=3.0, back=1.0, duration=0.25):
    """Recoil and return: the chest turns `kick` degrees up and `back` to the
    right about its head in 0.03 s, and eases back to the aim by `duration`."""
    frames = []
    times = [0.0, 0.03, 0.06, 0.1, 0.15, 0.2, duration]
    shape = [0.0, 1.0, 0.75, 0.42, 0.16, 0.04, 0.0]
    for t, a in zip(times, shape):
        p = aim.copy()
        p.chest = rot((-kick * a, -back * a, 0.0)) @ aim.chest
        frames.append((t, p.keys()))
        PREVIEW.setdefault(name, []).append((t, p))
    return clip_from(name, frames, duration, spine=[(t, aim.layer["spine"]) for t, _ in frames], pelvis=aim.world()["pelvis"][0])


def regrip_clip(sk, relaxed, carry, rifle, name="regrip", duration=0.45, step=1 / 240):
    """From the relaxed arms (the rifle in the right hand, the left arm down) to the carry."""
    frames = []
    w_c = carry.world()
    r_c, at_c = weapon_frame(sk, w_c, rifle)
    for t in np.round(np.arange(0.0, duration + 1e-6, step), 4):
        s = smooth(t / duration)
        p = lerp_pose(sk, relaxed, carry, s)
        # The left hand comes to the handguard by 80 % of the time.
        s_l = smooth(t / (0.8 * duration))
        p.layer["upper_arm_l"] = lerp_pose(sk, relaxed, carry, s_l).layer["upper_arm_l"]
        p.layer["forearm_l"] = lerp_pose(sk, relaxed, carry, s_l).layer["forearm_l"]
        p.layer["hand_l"] = lerp_pose(sk, relaxed, carry, s_l).layer["hand_l"]
        frames.append((float(t), p))
    fix_gimbal(sk, frames)
    spine = [(t, p.layer["spine"]) for t, p in frames] if "spine" in carry.layer else None
    return clip_from(name, [(t, p.keys()) for t, p in frames], duration, spine=spine)


def relaxed_pose(sk, base, weapon_key):
    """The base's own arms as a layer pose (idle arms, rifle in the right hand)."""
    p = base.copy()
    for b in ("neck", "head", "clavicle_l", "clavicle_r", "upper_arm_l", "upper_arm_r", "upper_arm_twist_l", "upper_arm_twist_r",
              "forearm_l", "forearm_r", "forearm_twist_l", "forearm_twist_r", "hand_l", "hand_r"):
        p.layer[b] = base.base[b]
    p.layer["weapon"] = rot(weapon_key)
    w = p.world()
    # The chest's model turn as the base has it.
    loc = p.locals()
    p.chest = w["spine"][0] @ loc["chest"]
    return p


def scaled(clip, name, share):
    """A hand pose with each key's turn scaled by `share` (axis-angle)."""
    tracks = []
    for t in clip["tracks"]:
        keys = []
        for k in t["keys"]:
            rv = Rotation.from_matrix(rot(k["rotation"])).as_rotvec() * share
            keys.append({"time": k["time"], "rotation": [round(float(v), 4) for v in matrix_euler(Rotation.from_rotvec(rv).as_matrix())]})
        tracks.append({"bone": t["bone"], "keys": keys})
    return {"name": name, "duration": clip.get("duration", 0), "tracks": tracks}


def mix(a, b, name, share_b, bones=None):
    """`a` with the bones in `bones` (default all) slerped toward `b` by `share_b`."""
    from body import quat_slerp
    kb = {t["bone"]: t["keys"][0]["rotation"] for t in b["tracks"]}
    tracks = []
    for t in a["tracks"]:
        e = t["keys"][0]["rotation"]
        if t["bone"] in kb and (bones is None or t["bone"] in bones):
            e = matrix_euler(quat_slerp(rot(e), rot(kb[t["bone"]]), share_b))
        tracks.append({"bone": t["bone"], "keys": [{"time": 0, "rotation": [round(float(v), 4) for v in e]}]})
    return {"name": name, "duration": 0, "tracks": tracks}


def pistol_aim(sk, base, pistol):
    """Isosceles: chest square with a lean, head up, arms out, the sight line through the right eye."""
    p = base.copy()
    p.chest = rot((10.0, 0.0, 0.0))
    p.layer["neck"] = rot((4.0, 0.0, 0.0))
    p.layer["clavicle_r"] = rot((0.0, 10.0, 0.0))
    p.layer["clavicle_l"] = rot((0.0, -16.0, 0.0))
    w = p.world()
    p.set_world(w, "head", look((0, 0, 1.0)))
    w = p.world()
    eye = point(sk, w, "head", EYE_R)
    r_frame = look((0, 0, 1.0))
    shoulder = point(sk, w, "upper_arm_r", sk.head("upper_arm_r"))
    shoulder_l = point(sk, w, "upper_arm_l", sk.head("upper_arm_l"))
    reach = np.linalg.norm(sk.head("forearm_r") - sk.head("upper_arm_r")) + np.linalg.norm(sk.head("hand_r") - sk.head("forearm_r"))
    lo, hi = 0.2, 0.9
    for _ in range(40):
        mid = (lo + hi) / 2
        origin = eye + np.array([0, 0, mid]) - r_frame @ PISTOL_SIGHT
        _, wrist = hold(sk, p, w, pistol, r_frame, origin, np.zeros(3))
        left = origin + r_frame @ pistol.sockets["foregrip_l"]
        # The support arm keeps a bend (the off-hand IK reaches it while walking).
        if np.linalg.norm(wrist - shoulder) > 0.97 * reach or np.linalg.norm(left - shoulder_l) > 0.92 * reach:
            hi = mid
        else:
            lo = mid
    origin = eye + np.array([0, 0, lo]) - r_frame @ PISTOL_SIGHT
    m = place(sk, p, pistol, r_frame, origin, np.zeros(3), pistol.sockets["foregrip_l"], rot(PISTOL_SUPPORT), pole_r=(-0.6, -1.0, 0.0), pole_l=(0.6, -1.0, 0.0))
    return p, {"miss_r": m[0], "miss_l": m[1], "wrist_r": m[2], "wrist_l": m[3], "eye_to_sight": lo}


def pistol_carry(sk, base, pistol):
    """Compressed ready: the pistol at the chest, both hands, muzzle 45 degrees down and forward."""
    p = base.copy()
    p.chest = rot((5.0, 0.0, 0.0))
    p.layer["clavicle_r"] = rot((0.0, 4.0, 0.0))
    p.layer["clavicle_l"] = rot((0.0, -4.0, 0.0))
    w = p.world()
    p.set_world(w, "head", look((0, 0, 1.0)))
    w = p.world()
    r_frame = look(aim_dir(0.0, -15.0))
    at = point(sk, w, "chest", np.array([-0.02, 1.22, 0.30]))
    m = place(sk, p, pistol, r_frame, at, pistol.grip, pistol.sockets["foregrip_l"], rot(PISTOL_SUPPORT), pole_r=(-0.5, -1.0, -0.3), pole_l=(0.5, -1.0, -0.3))
    return p, {"miss_r": m[0], "miss_l": m[1], "wrist_r": m[2], "wrist_l": m[3]}


SIDE_DOWN = 68.0  # the one-handed carry's muzzle under the horizontal, degrees
SIDE_WRIST = (-0.10, -0.46, 0.24)  # its right wrist from the right shoulder in the hips' frame (x: - is outward), m
SIDE_POLE = (-0.8, -0.5, -0.3)  # its elbow: out, down and a little back (the arm clears the radio pouch and the side panel)


def side_carry(sk, base, pistol, down=SIDE_DOWN, wrist_at=SIDE_WRIST, pole=SIDE_POLE):
    """The one-handed carry (soldier A6, `hands.carry: one_hand`): the
    handgun in the right hand at the side, the elbow a little bent, the muzzle
    `down` degrees under the horizontal; only the right arm is keyed (the
    `arm_r` layer), so the body keeps its own idle, walk and run."""
    p = base.copy()
    w = p.world()
    r_frame = look(aim_dir(0.0, -down))
    r_h, wrist0 = hold(sk, p, w, pistol, r_frame, np.zeros(3), pistol.grip)
    shoulder = point(sk, w, "upper_arm_r", sk.head("upper_arm_r"))
    target = shoulder + w["pelvis"][0] @ np.array(wrist_at)
    miss, bend = solve_arm(sk, p, "r", target, r_h, pole)
    return p, {"miss_r": miss, "wrist_r": bend}


def hinged(track, clip):
    """A pelvis or thigh track of the aim stance with the hip bend (HIP) at every key."""
    if track["bone"] not in ("pelvis", "thigh_l", "thigh_r"):
        return track
    pel = {k["time"]: rot(k["rotation"]) for k in next(t for t in clip["tracks"] if t["bone"] == "pelvis")["keys"]}
    keys = []
    for k in track["keys"]:
        r = rot(k["rotation"])
        if track["bone"] == "pelvis":
            r = hinge(r, [], HIP)[0]
        else:
            r = hinge(pel[k["time"]], [r], HIP)[1][0]
        keys.append(dict(k, rotation=[round(float(v), 4) for v in matrix_euler(r)]))
    unwrap(keys)
    return dict(track, keys=keys)


def stance_clip(src, pose, name, bend=True):
    """A stance clip: `src`'s legs (with the hip bend when `bend`: a walk keeps its own, or its feet slide), and `pose`'s spine and
    upper body (the chest keyed in the spine's frame, so the stance alone
    shows the aim's chest)."""
    keys = pose.keys()
    kept = [hinged(t, src) if bend else t for t in src["tracks"] if t["bone"] not in keys and t["bone"] != "spine"]
    w = pose.world()
    keys["chest"] = matrix_euler(w["spine"][0].T @ pose.chest)
    keys["spine"] = matrix_euler(pose.layer["spine"])
    upper = []
    for b, e in keys.items():
        k = {"time": 0.0, "rotation": [round(float(v), 4) for v in e]}
        upper.append({"bone": b, "keys": [k, dict(k, time=src["duration"])]})
    return dict(src, name=name, tracks=kept + upper)


def walk_twist(sk, clip, chest):
    """The worst torso twist over a walking stance clip's keys with the chest
    held at `chest` in the root's frame (the aim layer's anchor)."""
    tracks = {t["bone"]: t["keys"] for t in clip["tracks"]}
    worst = {"spine": 0.0, "chest": 0.0, "waist": 0.0}
    for i in range(len(tracks["pelvis"])):
        w = sk.pose({b: k[min(i, len(k) - 1)]["rotation"] for b, k in tracks.items()},
                    {b: k[min(i, len(k) - 1)]["offset"] for b, k in tracks.items() if "offset" in k[min(i, len(k) - 1)]})
        w["chest"] = (chest, w["chest"][1])
        t = twists(sk, w)
        for k in worst:
            worst[k] = t[k] if abs(t[k]) > abs(worst[k]) else worst[k]
    return worst


def composed(center, clip):
    """A Pose that is `center` with the additive grid `clip` added (for the previews)."""
    loc = center.locals()
    w = center._fk(loc)
    loc["chest"] = w["spine"][0].T @ center.chest
    ref = {t["bone"]: rot(t["keys"][0]["rotation"]) for t in clip_from("aim_c", [(0.0, center.keys())], 0, spine=[(0.0, center.layer["spine"])], pelvis=center.world()["pelvis"][0])["tracks"]}
    for t in clip["tracks"]:
        loc[t["bone"]] = loc[t["bone"]] @ ref.get(t["bone"], np.eye(3)).T @ rot(t["keys"][0]["rotation"])
    q = center.copy()
    q.base = dict(loc)
    q.layer = {b: loc[b] for b in ("spine",) + UPPER if b != "chest"}
    q.chest = center._fk(loc)["chest"][0]
    q.off = dict(center.off)
    for t in clip["tracks"]:
        if "offset" in t["keys"][0]:
            q.off[t["bone"]] = np.asarray(q.off.get(t["bone"], np.zeros(3)), float) + t["keys"][0]["offset"]
    return q


def foregrip_target(rifle_path):
    """The default foregrip option's name and its foregrip_l in the rifle's frame (its origin on the rifle's `foregrip` socket), or None."""
    doc = json.load(open(rifle_path))
    slot = next((x for x in doc["mesh"].get("slots") or [] if x["name"] == "foregrip"), None)
    option = next((o for o in (slot or {}).get("options", []) if o["name"] == (slot or {}).get("default")), None)
    if option is None or "mesh" not in option:
        return None
    att = json.load(open(option["mesh"]["path"]))
    at = next((x["position"] for x in att["sockets"] if x["name"] == "foregrip_l"), None)
    if at is None:
        return None
    sock = next(x["position"] for x in doc["sockets"] if x["name"] == "foregrip")
    return option["name"], np.array(sock, float) + np.array(at, float)


def fit_grip(sk, base, carry_base, pistol):
    """The pistol's grip_r turn (Euler degrees) that keeps the right wrist
    straightest in the aim and the carry: the hand holds a pistol grip at
    another angle than a rifle's."""
    def resid(g):
        pistol.grip_rot = np.array(g, float)
        pistol.rs = rot(SOCKET[3:]) @ rot(pistol.grip_rot).T
        a = pistol_aim(sk, base, pistol)[1]
        c = pistol_carry(sk, carry_base, pistol)[1]
        return [a["wrist_r"] / 10, c["wrist_r"] / 10, a["wrist_l"] / 30, c["wrist_l"] / 30] + [x / 60 for x in g]
    sol = least_squares(resid, np.zeros(3), diff_step=1e-2)
    resid(sol.x)
    return np.round(sol.x, 2)


def fit_support(sk, base, carry_base, pistol):
    """The support hand's turn in the pistol's frame (Euler degrees) that
    keeps the left wrist straightest in the aim and the carry."""
    global PISTOL_SUPPORT
    start = rot(PISTOL_SUPPORT)

    def resid(d):
        global PISTOL_SUPPORT
        PISTOL_SUPPORT = tuple(matrix_euler(start @ rot(d)))
        a = pistol_aim(sk, base, pistol)[1]
        c = pistol_carry(sk, carry_base, pistol)[1]
        return [a["wrist_l"] / 10, c["wrist_l"] / 10] + [x / 90 for x in d]
    sol = least_squares(resid, np.zeros(3), diff_step=1e-2)
    resid(sol.x)
    return np.round(PISTOL_SUPPORT, 2)


def existing_key(path):
    try:
        return json.load(open(path))["key"]
    except (OSError, KeyError, ValueError):
        return secrets.token_hex(8)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--out", default="genos-debug/soldier/a3/clips")
    ap.add_argument("--rifle", default="assets/meshes/m4_rifle.json")
    ap.add_argument("--pistol", default="assets/meshes/pistol.json")
    ap.add_argument("--body", default="assets/source/soldier/body_cage.gmesh")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--skin", default="genos-debug/soldier/a3/render/bound.gmesh")
    ap.add_argument("--fit-pistol-grip", action="store_true")
    ap.add_argument("--fit-pistol-support", action="store_true")
    ap.add_argument("--wear", choices=sorted(WEAR_POCKET), default="body",
                    help="the outermost worn layer that gives the shoulder pocket; body writes the character's own sets, coat and carrier write humanoid_<wear>.clips (that option's set)")
    args = ap.parse_args()
    global SK, WEAR
    WEAR = args.wear
    sk = SK = Skeleton(args.skeleton)
    rifle, pistol = Weapon(args.rifle), Weapon(args.pistol)
    # The left wrist goes where the default foregrip's foregrip_l puts it (held.rs: the attachment's socket wins).
    fitted = foregrip_target(args.rifle)
    if fitted is not None:
        print(f"rifle: the left wrist on the {fitted[0]} foregrip's foregrip_l {np.round(fitted[1], 4).tolist()} "
              f"({np.linalg.norm(fitted[1] - rifle.sockets['foregrip_l']) * 100:.1f} cm from the handguard's)")
        handguard_l = rifle.sockets["foregrip_l"].copy()
        rifle.sockets["foregrip_l"] = fitted[1]
    face = face_points(args.body, args.mesh_do, os.path.join(args.out, "work"))
    skin = skin_mod.load(args.skin, args.mesh_do, os.path.join(args.out, "work")) if os.path.exists(args.skin) else None
    loco_path = "assets/anims/humanoid_locomotion.clips"
    loco = json.load(open(loco_path))
    clips = {c["name"]: c for c in loco["clips"]}
    weapon_key = first_keys(clips["idle"])[0]["weapon"]

    # The rifle aim.
    guard = os.path.join(args.out, "aim_idle_pelvis.json")
    if os.path.exists(guard) and json.load(open(guard)) == next(t for t in clips["aim_idle"]["tracks"] if t["bone"] == "pelvis")["keys"][:3]:
        print("FAIL aim_idle already has this script's hip bend: run tools/character/soldier_a1/locomotion.py --write first")
        return 1
    if "aim_idle_square" not in clips:
        print("FAIL no aim_idle_square (the pistol's stance): run tools/character/soldier_a1/locomotion.py --write first")
        return 1
    aim_base = stance_base(sk, clips["aim_idle"], weapon_key)
    aim, info = solve_aim(sk, aim_base, rifle, face, skin)
    # The spine takes half of the waist's turn: solve again over it (the spine moves the chest's place a little).
    aim_base = stance_base(sk, clips["aim_idle"], weapon_key, chest_yaw=yaw_of(aim.chest))
    aim, info = solve_aim(sk, aim_base, rifle, face, skin)
    # The right elbow out of the carrier's front (the left arm clears it already).
    aim_clear = clear_pole(sk, aim, "r", AIM_POLE_R) if WEAR == "carrier" else (np.asarray(AIM_POLE_R, float), None)
    if WEAR == "carrier":
        # A7: the upright aim brought the left upper arm 0.1 cm off the front plate: its elbow round to the lowest place that clears.
        clear_pole(sk, aim, "l", POLE_L)
    tw = twists(sk, aim.world())
    print(f"aim stance: hips {yaw_of(aim.world()['pelvis'][0]):.1f}, chest {yaw_of(aim.chest):.1f} deg heading; twist spine {tw['spine']:+.1f} chest {tw['chest']:+.1f} waist {tw['waist']:+.1f} neck {tw['neck']:+.1f}")
    dist, along = eye_line(sk, aim, rifle, np.array([0.0, SIGHT_Y, 0.0]))
    print(f"aim: chest/neck/cant/clavicle/tilt {info['x']}; cheek {-info['eye_z'] * 100:.1f} cm behind the rifle's origin, butt middle {info['butt_up'] * 100:.1f} cm over the pocket; wrists miss r {info['miss_r'] * 100:.2f} l {info['miss_l'] * 100:.2f} cm, bend r {info['wrist_r']:.0f} l {info['wrist_l']:.0f} deg")
    gate(dist < 0.01, f"aim_c: eye {dist * 100:.2f} cm from the sight line, {-along * 100:.1f} cm behind the grip")
    gate(info["butt_miss"] < 0.01, f"aim_c: butt {info['butt_miss'] * 100:.2f} cm from the shoulder pocket")
    gate(-0.016 <= info["cheek"] <= 0.005, f"aim_c: cheek weld, face {info['cheek'] * 100:+.2f} cm from the stock (- is pressed in)")
    gate(max(info["miss_r"], info["miss_l"]) < 0.005, "aim_c: both wrists on the rifle")
    rom_gate("aim_c", aim.world())
    if skin is None:
        print(f"UNSURE aim_c: no bound body at {args.skin} for the shoulder hump gate")
    else:
        top = skin_mod.shoulder_top(skin, sk, aim.world())
        gate(top >= SHOULDER_TOP, f"aim_c: right shoulder skin top {top * 100:.1f} cm under the eye (at least {SHOULDER_TOP * 100:.1f}: no hump)")
    PREVIEW["aim_c"] = [(0.0, aim)]
    stance_gate("aim_c", aim.world(), centre=True)

    # The carry.
    carry_base = base_pose(sk, clips["idle"], weapon_key)
    carry, cinfo = carry_pose(sk, carry_base, rifle, spine_yaw=CARRY_SPINE)
    w = carry.world()
    rr, at = weapon_frame(sk, w, rifle)
    muzzle = np.degrees(np.arcsin(-(rr @ [0, 0, 1])[1]))
    pocket = point(sk, w, "clavicle_r", POCKET_R)
    butt = at(BUTT)
    chest_lean = np.degrees(np.arcsin(-(w["chest"][0] @ [0, 0, 1])[1]))
    head_pitch = np.degrees(np.arcsin(-(w["head"][0] @ [0, 0, 1])[1]))
    elbows = [point(sk, w, f"forearm_{s}", sk.head(f"forearm_{s}")) for s in "rl"]
    across = yaw_of(rr)
    gate(30 <= muzzle <= 50 and 15 <= across <= 80, f"carry: muzzle {muzzle:.1f} deg down (30 to 50), {across:.1f} deg across to the left (15 to 80)")
    ahead = (w["chest"][0].T @ (butt - pocket))[2]
    want = CARRY_AHEAD[WEAR] + CARRY_OFF_VEST
    gate(0.95 <= butt[1] <= 1.42 and butt[0] < -0.05 and abs(ahead - want) < 0.01,
         f"carry: butt {butt[1]:.2f} m high (0.95 to 1.42), {butt[0]:+.2f} m (right side: under -0.05), {ahead * 100:+.1f} cm ahead of the skin (on the {WEAR}: {want * 100:.1f})")
    gate(0 <= chest_lean <= 12, f"carry: chest lean {chest_lean:.1f} deg forward")
    gate(abs(head_pitch) <= 5, f"carry: head pitch {head_pitch:.1f} deg (looking forward)")
    gate(max(cinfo["miss_r"], cinfo["miss_l"]) < 0.005, f"carry: wrists on the rifle (r {cinfo['miss_r'] * 100:.2f}, l {cinfo['miss_l'] * 100:.2f} cm); wrist bend r {cinfo['wrist_r']:.0f} l {cinfo['wrist_l']:.0f} deg")
    bend_l = elbow_bend(sk, carry, "l")
    gate(bend_l >= 20, f"carry: left elbow bent {bend_l:.0f} deg (at least 20: a straight arm leaves the off-hand IK no bend plane)")
    PREVIEW["carry"] = [(0.0, carry)]
    clear_gate("carry", worst_clear(sk, w))
    twist_gate("carry", w)
    rom_gate("carry", w)
    print("carry clearance: " + ", ".join(f"{b}/{k} {c * 100:+.1f}" for (b, k), c in sorted(clearance(sk, w).items(), key=lambda kv: kv[1])[:6]))
    if os.environ.get("A3_DEBUG"):
        for lab, pose in (("carry", carry), ("aim", aim)):
            ww = pose.world()
            print(lab, {b: np.round((point(sk, ww, b, sk.head(b)) - ww["chest"][1]) @ ww["chest"][0], 3).tolist() for b in ("upper_arm_r", "forearm_r", "hand_r", "upper_arm_l", "forearm_l", "hand_l")})
    print(f"carry: elbows r x {elbows[0][0]:+.3f} l x {elbows[1][0]:+.3f} m (shoulders at -/+0.207), heights {elbows[0][1]:.2f} {elbows[1][1]:.2f}")
    # The crouched carry: its own clip, the muzzle 35 degrees down in the world.
    crouch, crinfo, crouch_key, crouch_lean = crouch_carry_pose(sk, base_pose(sk, clips["crouch_idle"], weapon_key), rifle)
    w = crouch.world()
    rr, _ = weapon_frame(sk, w, rifle)
    cmuzzle = np.degrees(np.arcsin(-(rr @ [0, 0, 1])[1]))
    gate(30 <= cmuzzle <= 45, f"carry_crouch: muzzle {cmuzzle:.1f} deg down (the chest leans {crouch_lean:.1f} with the crouch)")
    gate(max(crinfo["miss_r"], crinfo["miss_l"]) < 0.005 and elbow_bend(sk, crouch, "l") >= 20,
         f"carry_crouch: wrists r {crinfo['miss_r'] * 100:.2f} l {crinfo['miss_l'] * 100:.2f} cm, left elbow bent {elbow_bend(sk, crouch, 'l'):.0f} deg")
    clear_gate("carry_crouch", worst_clear(sk, w))
    rom_gate("carry_crouch", w)
    PREVIEW["carry_crouch"] = [(0.0, crouch)]

    # The aim grid.
    grid = {}
    info_grid = {"rifle": rifle, "face": face, "skin": skin, "start": info["sol"]}
    print(f"INFO aim_c: face {info['face_yaw']:+.1f} yaw {info['face_pitch']:+.1f} pitch off the aim, neck curve {info['curve']}")
    gate(abs(info["face_yaw"]) <= HEAD_YAW_GOAL, f"aim_c: face {info['face_yaw']:+.1f} deg off the target's heading (at most {HEAD_YAW_GOAL:.0f})")
    for name, (yaw, pitch) in {"aim_c": (0, 0), "aim_u": (0, 45), "aim_d": (0, -45), "aim_l": (45, 0), "aim_r": (-45, 0),
                               "aim_ul": (45, 45), "aim_ur": (-45, 45), "aim_dl": (45, -45), "aim_dr": (-45, -45)}.items():
        clip, wp = grid_clip(sk, aim, name, yaw, pitch, upper=info_grid)
        # The check, on the pose the engine composes: the rifle's bore on the aim, the eye on the sight line, the chest not folded.
        rr, at = weapon_frame(sk, wp, rifle)
        err = np.degrees(np.arccos(np.clip(rr @ [0, 0, 1] @ aim_dir(yaw, pitch), -1, 1)))
        eye = point(sk, wp, "head", EYE_R)
        v = eye - at(np.array([0.0, SIGHT_Y, 0.0]))
        dist = float(np.linalg.norm(v - (rr @ [0, 0, 1]) * (v @ (rr @ [0, 0, 1]))))
        gate(err < 1.0 and dist < 0.01, f"{name}: bore {err:.2f} deg off the aim, eye {dist * 100:.2f} cm from the sight line")
        # The butt pad's back face on the worn pocket (the engine gate's measure: the pocket clamped onto the pad's height).
        q = rr.T @ (point(sk, wp, "clavicle_r", pocket_of(WEAR)) - at(np.zeros(3)))
        miss = float(np.linalg.norm(q - np.array([0.0, np.clip(q[1], -0.066, 0.065), BUTT[2]])))
        gate(miss <= 0.008, f"{name}: butt pad {miss * 100:.2f} cm from the worn pocket (at most 0.8 here, 1 in the engine)")
        fold = posture(sk, wp)["fold"]
        fmax = FOLD_STEEP if pitch < 0 else FOLD_MAX
        gate(fold <= fmax, f"{name}: chest {fold:.1f} deg forward of the pelvis (at most {fmax:.0f})")
        if pitch > 0:
            gate(-fold <= ARCH_STEEP + 0.05, f"{name}: chest arched {-fold:.1f} deg back of the pelvis (at most {ARCH_STEEP:.0f})")
        if pitch != 0 and name in (upper_info := info_grid.get("info", {})):
            gi = upper_info[name]
            print(f"INFO {name}: face {gi['face_yaw']:+.1f} yaw {gi['face_pitch']:+.1f} pitch off the aim, neck curve {gi['curve']}, butt {gi['butt_miss'] * 100:.2f} cm, wrists bend r {gi['wrist_r']:.0f} l {gi['wrist_l']:.0f}")
        # The balls stay planted; the feet may pivot on them (FOOT_PIVOT_MAX); the hips turn over the feet's heading.
        feet = max(np.linalg.norm(point(sk, wp, f"toes_{s}", sk.head(f"toes_{s}")) - point(sk, aim.world(), f"toes_{s}", sk.head(f"toes_{s}"))) for s in "lr")
        pivot = np.mean([yaw_of(wp[f"foot_{s}"][0]) - yaw_of(aim.world()[f"foot_{s}"][0]) for s in "lr"])
        hips = yaw_of(wp["pelvis"][0]) - yaw_of(aim.world()["pelvis"][0]) - pivot
        gate(feet < 0.005 and abs(hips) <= HIP_MAX + 0.05 and abs(pivot) <= FOOT_PIVOT_MAX + 0.05,
             f"{name}: hips turn {hips:+.1f} deg over the feet (at most {HIP_MAX:.0f}), the feet pivot {pivot:+.1f} on their balls (at most {FOOT_PIVOT_MAX:.0f}; balls move {feet * 100:.2f} cm)")
        twist_gate(name, wp)
        s_ = stance_gate(name, wp, yaw, lean=(pitch == 0))
        if pitch < 0:
            gate(s_["lean"] <= LEAN_DOWN_MAX, f"{name}: torso lean {s_['lean']:+.1f} deg forward aimed down (at most {LEAN_DOWN_MAX:.0f}: the knees bend)")
        elif pitch > 0:
            gate(s_["lean"] >= -LEAN_BACK_MAX, f"{name}: torso lean {s_['lean']:+.1f} deg aimed up (at most {LEAN_BACK_MAX:.0f} back)")
        rom_gate(name, wp)
        grid[name] = clip
        if name in ("aim_ul", "aim_dr", "aim_d"):
            PREVIEW[name] = [(0.0, composed(aim, clip))]

    # Fire, reload, re-grip.
    fire = fire_clip(sk, aim)
    reload, pouch, reload_miss = reload_clip(sk, aim, rifle, step=1 / 360, pole_r=aim_clear[0], pole_l=(0.4, -1.0, 0.6), ws_chest=(RELOAD_WS[WEAR][0], np.add(RELOAD_WS[WEAR][1], RELOAD_SHIFT[WEAR])))
    PREVIEW["reload_rifle"] = PREVIEW.pop("reload")
    gate(pouch <= 0.01, f"reload: left wrist {pouch * 100:.2f} cm from the magazine pouch")
    gate(reload_miss < 0.01, f"reload: hands on their targets within {reload_miss * 100:.2f} cm")
    for label, frames in (("fire", PREVIEW["fire"]), ("reload", PREVIEW["reload_rifle"])):
        ws = [p.world() for _, p in frames]
        worst = max((twists(sk, w) for w in ws), key=lambda t: max(abs(t["spine"]), abs(t["chest"]), abs(t["waist"]) * TWIST_MAX / WAIST_MAX))
        gate(max(abs(worst["spine"]), abs(worst["chest"])) <= TWIST_MAX and abs(worst["waist"]) <= WAIST_MAX,
             f"{label}: twist at most spine {worst['spine']:+.1f} chest {worst['chest']:+.1f} waist {worst['waist']:+.1f} deg")
        st = [stance(sk, w) for w in ws]
        bend, roll, lean = max(abs(s["lateral"]) for s in st), max(abs(s["head_roll"]) for s in st), max(s["lean"] for s in st)
        gate(bend <= LATERAL_MAX and roll <= HEAD_ROLL_MAX and lean <= LEAN_MAX,
             f"{label}: at most side bend {bend:.1f} (at most {LATERAL_MAX:.0f}), head roll {roll:.1f} (at most {HEAD_ROLL_MAX:.0f}), torso lean {lean:+.1f} deg (at most {LEAN_MAX:.0f})")
        roms = [(neck_rom(sk, w), clavicles(sk, w), past_limits(sk, w)) for w in ws]
        bad = [r for r in roms if not rom_ok(*r)]
        worst_rom = bad[0] if bad else max(roms, key=lambda r: abs(r[0]["side"]) + abs(r[0]["twist"]) + abs(r[0]["flexion"]))
        gate(not bad, f"{label}: {len(bad)} of {len(roms)} frames out of range; worst {rom_text(*worst_rom)}")
    # The left hand takes a magazine from the front pouch: its forearm may meet those pouches.
    skip = {("forearm_l", b) for b in FRONT_POUCHES} | {("forearm_l", "plate_front")}
    clear_gate("reload", min((worst_clear(sk, p.world(), skip) for _, p in PREVIEW["reload_rifle"]), key=lambda kv: kv[1]))
    clear_gate("aim_c (reference)", worst_clear(sk, aim.world()))
    relaxed = relaxed_pose(sk, carry_base, weapon_key)
    regrip = regrip_clip(sk, relaxed, carry, rifle)

    # aim_idle: A1's legs, the new upper body, the spine square over the turned pelvis.
    aim_idle = clips["aim_idle"]
    aim_idle = stance_clip(aim_idle, aim, "aim_idle")
    # The aim walk: A1's aim_walk_* legs (the hips turned with the stance), the aim's upper body.
    direc = json.load(open("assets/anims/humanoid_directional.clips"))
    aim_walks = {c["name"]: c for c in direc["clips"] if c["name"].startswith("aim_walk_")}
    if not aim_walks:
        print("FAIL no aim_walk_* clips: run tools/character/soldier_a1/locomotion.py --write first")
        return 1
    direc["clips"] = [stance_clip(c, aim, c["name"], bend=False) if c["name"] in aim_walks else c for c in direc["clips"]]
    walk_worst = max(((n, walk_twist(sk, c, aim.chest)) for n, c in ((c["name"], c) for c in direc["clips"] if c["name"] in aim_walks)),
                     key=lambda kv: abs(kv[1]["waist"]))
    t = walk_worst[1]
    gate(max(abs(t["spine"]), abs(t["chest"])) <= TWIST_MAX and abs(t["waist"]) <= WAIST_MAX,
         f"aim walk (worst {walk_worst[0]}): the aimed chest over the walking hips, twist spine {t['spine']:+.1f} chest {t['chest']:+.1f} (at most {TWIST_MAX:.0f}), waist {t['waist']:+.1f} (at most {WAIST_MAX:.0f})")

    def layer_clip(name, pose, duration=1.0):
        spine = [(0.0, pose.layer["spine"]), (duration, pose.layer["spine"])] if "spine" in pose.layer else None
        c = clip_from(name, [(0.0, pose.keys()), (duration, pose.keys())], duration, spine=spine)
        return c

    carry_clip = layer_clip("carry", carry)
    # Under the aim the carry keeps the spine square: the aim layer blends the spine only 30 %, so the carry's spine key would stay 21 % in the aim.
    square = carry.copy()
    square.layer.pop("spine", None)
    carry_aim_clip = layer_clip("carry_aim", square)
    crouch_clip = layer_clip("carry_crouch", crouch)
    for t in crouch_clip["tracks"]:
        if t["bone"] == "chest":
            for k in t["keys"]:
                k["rotation"] = [round(float(v), 4) for v in matrix_euler(crouch_key)]

    # Hands: the test fixture's curls are the source (made per ANIMATION.md, "Hand poses").
    th = {c["name"]: c for c in json.load(open("assets/test/anims/test_humanoid_hands.clips"))["clips"]}
    tr = {c["name"]: c for c in json.load(open("assets/test/anims/test_humanoid_rifle.clips"))["clips"]}
    tp = {c["name"]: c for c in json.load(open("assets/test/anims/test_humanoid_pistol.clips"))["clips"]}
    hands = [dict(th[n], name=n) for n in ("relaxed_l", "relaxed_r", "fist_l", "fist_r")]
    support = dict(tr["support_l"], name="support_l")
    m4 = [indexed_grip(sk, carry, rifle, dict(tr["grip_r"], name="grip_r")), support]
    # A fitted foregrip's own set: its support hand pose, played in place of the handguard's.
    m4_vertical = [mix(support, th["fist_l"], "support_l", 0.85)]
    m4_angled = [mix(support, th["fist_l"], "support_l", 0.35)]

    if WEAR != "body":
        # A worn layer's own set: its option lists it, and the outermost worn set's clips come first.
        crouch_set = [c for c in (carry_clip, carry_aim_clip, crouch_clip, regrip)]
        clips_out = [aim_idle, *crouch_set, *grid.values(), fire, reload]
        folder = "assets/anims" if args.write else args.out
        os.makedirs(folder, exist_ok=True)
        path = os.path.join(folder, f"humanoid_{WEAR}.clips")
        doc = {"format": "genos-clip-set", "version": 1, "key": existing_key(os.path.join("assets/anims", f"humanoid_{WEAR}.clips")),
               "skeleton": {"path": "assets/rigs/humanoid.skeleton", "key": sk.key}, "clips": clips_out}
        with open(path, "w") as fh:
            json.dump(doc, fh, separators=(",", ":"))
        print(f"wrote {path}")
        os.makedirs(args.out, exist_ok=True)
        json.dump(preview_set(sk), open(os.path.join(args.out, f"preview_{WEAR}.clips"), "w"), separators=(",", ":"))
        print(f"SUMMARY {'PASS' if not FAILS else 'FAIL'}: {len(FAILS)} gate(s) failed")
        return 1 if FAILS else 0

    # The pistol set.
    # Isosceles: the pistol's own square stance (its feet and hips face the target).
    pa_base = stance_base(sk, clips["aim_idle_square"], weapon_key, chest_yaw=0.0)
    if args.fit_pistol_support:
        print(f"pistol support turn {fit_support(sk, pa_base, carry_base, pistol).tolist()}")
        return 0
    if args.fit_pistol_grip:
        print(f"pistol grip_r rotation {fit_grip(sk, pa_base, carry_base, pistol).tolist()}")
        return 0
    paim, pinfo = pistol_aim(sk, pa_base, pistol)
    dist, along = eye_line(sk, paim, pistol, PISTOL_SIGHT)
    gate(dist < 0.01, f"pistol aim: eye {dist * 100:.2f} cm from the sight line, {-along * 100:.0f} cm behind the rear sight")
    gate(max(pinfo["miss_r"], pinfo["miss_l"]) < 0.01, f"pistol aim: wrists r {pinfo['miss_r'] * 100:.2f} l {pinfo['miss_l'] * 100:.2f} cm; bend r {pinfo['wrist_r']:.0f} l {pinfo['wrist_l']:.0f}")
    PREVIEW["pistol_aim"] = [(0.0, paim)]
    ww = paim.world()
    rr, at = weapon_frame(sk, ww, pistol)
    held = [rr.T @ (point(sk, ww, f"hand_{s}", sk.head(f"hand_{s}")) - at(np.zeros(3))) for s in "rl"]
    gate(np.linalg.norm(held[0] - held[1]) <= 0.14 and held[1][1] < -0.05,
         f"pistol aim: support wrist {np.linalg.norm(held[0] - held[1]) * 100:.1f} cm from the firing wrist (at most 14), {-held[1][1] * 100:.1f} cm under the bore (at least 5)")
    if os.environ.get("A3_DEBUG"):
        ww = paim.world()
        rr, at = weapon_frame(sk, ww, pistol)
        o = at(np.zeros(3))
        print("pistol aim, hands in the pistol frame:", {b: np.round(rr.T @ (point(sk, ww, b, sk.head(b)) - o), 3).tolist() for b in ("hand_r", "hand_l", "forearm_l")}, "eye", np.round(rr.T @ (point(sk, ww, "head", EYE_R) - o), 3).tolist())
    pcarry, pcinfo = pistol_carry(sk, carry_base, pistol)
    PREVIEW["pistol_carry"] = [(0.0, pcarry)]
    # The one-handed carry (`hands.carry: one_hand`): the right arm alone, over the shared cycles.
    side, sinfo = side_carry(sk, carry_base, pistol)
    w = side.world()
    rr, _ = weapon_frame(sk, w, pistol)
    sdown = np.degrees(np.arcsin(-(rr @ [0, 0, 1])[1]))
    (sbone, sbox), sclear = min(((k, x) for k, x in clearance(sk, w).items() if k[0].endswith("_r")), key=lambda kv: kv[1])
    gate(sdown >= 55 and sinfo["miss_r"] < 0.005 and sinfo["wrist_r"] <= WRIST_MAX,
         f"side_carry: muzzle {sdown:.1f} deg down (at least 55), wrist {sinfo['miss_r'] * 100:.2f} cm off, wrist bend {sinfo['wrist_r']:.0f} (at most {WRIST_MAX:.0f}), elbow bent {elbow_bend(sk, side, 'r'):.0f}")
    gate(sclear >= 0.0, f"side_carry: right arm margin {sclear * 100:+.1f} cm over the kit ({sbone} to {sbox}; at least 0)")
    PREVIEW["side_carry"] = [(0.0, side)]
    side_clip = layer_clip("side_carry", side)
    gate(max(pcinfo["miss_r"], pcinfo["miss_l"]) < 0.01, f"pistol carry: wrists r {pcinfo['miss_r'] * 100:.2f} l {pcinfo['miss_l'] * 100:.2f} cm; bend r {pcinfo['wrist_r']:.0f} l {pcinfo['wrist_l']:.0f}")
    pgrid = []
    for name, (yaw, pitch) in {"aim_c": (0, 0), "aim_u": (0, 45), "aim_d": (0, -45), "aim_l": (45, 0), "aim_r": (-45, 0),
                               "aim_ul": (45, 45), "aim_ur": (-45, 45), "aim_dl": (45, -45), "aim_dr": (-45, -45)}.items():
        pclip, pw = grid_clip(sk, paim, name, yaw, pitch)
        twist_gate(f"pistol {name}", pw)
        pgrid.append(pclip)
    pistol_set = [indexed_grip(sk, pcarry, pistol, dict(tp["grip_r"], name="grip_r")), dict(tp["support_l"], name="support_l"), layer_clip("carry", pcarry), layer_clip("carry_aim", pcarry),
                  regrip_clip(sk, relaxed, pcarry, pistol), stance_clip(clips["aim_idle_square"], paim, "aim_idle"), *pgrid,
                  fire_clip(sk, paim, kick=5.0, back=0.5, duration=0.22)]
    # The pistol walks aimed on the square walk (its stance is square): the walk_* legs, the pistol aim's upper body.
    pistol_set += [stance_clip(c, paim, "aim_" + c["name"], bend=False) for c in direc["clips"] if "aim_" + c["name"] in aim_walks]
    # The pistol's reload: the pistol comes back to the chest, muzzle forward and canted, the left hand to the pouch.
    preload, ppouch, pmiss = reload_clip(sk, paim, pistol, mag=PISTOL_MAG, ws_turn=(-10.0, -25.0), ws_off=(0.0, -0.10, -0.24),
                                         support=rot(PISTOL_SUPPORT), scale=0.8, seat=(0.03, -0.02, 0.0),
                                         pole_r=(-0.6, -1.0, 0.0), pole_l=(0.6, -1.0, 0.0))
    PREVIEW["pistol_reload"] = PREVIEW.pop("reload")
    gate(ppouch <= 0.01, f"pistol reload: left wrist {ppouch * 100:.2f} cm from the magazine pouch")
    gate(pmiss < 0.01, f"pistol reload: hands on their targets within {pmiss * 100:.2f} cm")
    pistol_set.append(preload)
    gate(pinfo["wrist_r"] <= WRIST_MAX and pcinfo["wrist_r"] <= WRIST_MAX, f"pistol: right wrist bend aim {pinfo['wrist_r']:.0f}, carry {pcinfo['wrist_r']:.0f} deg (at most {WRIST_MAX:.0f}; the pistol's grip_r turn {pistol.grip_rot.tolist()})")

    # Write.
    loco["clips"] = [c for c in loco["clips"] if c["name"] not in ("aim_idle", "aim_idle_square", "carry", "carry_aim", "carry_crouch", "regrip", "side_carry")] + [aim_idle, carry_clip, carry_aim_clip, crouch_clip, regrip, side_clip]
    skel = {"path": "assets/rigs/humanoid.skeleton", "key": sk.key}
    sets = {
        "humanoid_locomotion.clips": loco["clips"],
        "humanoid_directional.clips": direc["clips"],
        "humanoid_aim.clips": list(grid.values()),
        "humanoid_combat.clips": [fire, reload],
        "humanoid_hands.clips": hands,
        "humanoid_m4.clips": m4,
        "humanoid_m4_vertical.clips": m4_vertical,
        "humanoid_m4_angled.clips": m4_angled,
        "humanoid_pistol.clips": pistol_set,
    }
    folder = "assets/anims" if args.write else args.out
    os.makedirs(folder, exist_ok=True)
    for name, cl in sets.items():
        key = existing_key(os.path.join("assets/anims", name))
        doc = {"format": "genos-clip-set", "version": 1, "key": key, "skeleton": skel, "clips": cl}
        with open(os.path.join(folder, name), "w") as fh:
            json.dump(doc, fh, separators=(",", ":"))
    print(f"wrote {len(sets)} clip sets to {folder}")
    if args.write:
        json.dump(next(t for t in aim_idle["tracks"] if t["bone"] == "pelvis")["keys"][:3], open(guard, "w"))
    os.makedirs(args.out, exist_ok=True)
    json.dump(preview_set(sk), open(os.path.join(args.out, "preview.clips"), "w"), separators=(",", ":"))
    print(f"wrote {os.path.join(args.out, 'preview.clips')}")
    print(f"SUMMARY {'PASS' if not FAILS else 'FAIL'}: {len(FAILS)} gate(s) failed")
    return 1 if FAILS else 0


if __name__ == "__main__":
    sys.exit(main())
