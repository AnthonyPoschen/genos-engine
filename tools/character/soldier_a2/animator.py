#!/usr/bin/env python3
"""Write the soldier's production animator, assets/anims/humanoid.anim (soldier v2 A2, A3).

Usage (from the repository root):
  python3 -I tools/character/soldier_a2/animator.py [--out PATH] [--clips DIR]

--out PATH   the animator to write (default assets/anims/humanoid.anim)
--clips DIR  the folder of humanoid_locomotion.clips and
             humanoid_directional.clips (default assets/anims)

Each directional sample takes its clip's own speed (the length of the clip's
`velocity`), so a slow side-step blends at its speed. The base is the stand,
walk, run and sprint; the `aim` stance stands in `aim_idle` (it walks with the
base); the `crouch` stance is `crouch_idle` and the crouch walk in 8
directions. The upper body carries the rifle (`carry`, at `hold`: both hands on the rifle), and the aim,
aim offset, reload and fire layers go over it; the hand layers and the
off-hand IK come last. The document key is kept when the file exists.

A3: the walk and crouch walk have samples at 67.5 and 112.5 degrees too. The
upper-body layers hold the chest in the root's frame (`anchor`), ease in and
out (`ease: smooth`; the aim comes up in 0.25 s), and the carry layer plays
`regrip` once (0.45 s) before `carry` each time `hold` comes back from 0. The
aim offset comes after reload and fire, so a shot or a reload at any aim keeps
the aim. The carry layer cross-fades to `carry_crouch` (CROUCH_FADE) when `crouch` passes 0.5: the
crouched carry keeps the muzzle 35 degrees down in the world while the chest
leans with the crouch.

A3 round 4: the aim stance walks on its own samples (`aim_walk_*`, the hips
turned with the stance; no run samples, which dragged its cadence), and the
carry layer cross-fades to `carry_aim` (the carry with its spine square)
over AIM_FADE while `aiming` is past 0.5.

The hand-action layer (`action`, one-shot, the clips in ACTIONS from
actions.py), the `reach` parameter and the `action_hand` IK are written too,
so a regenerated animator keeps them.

A6: the held weapon's `hands.carry` picks the carry: `hold` (two hands: the
`carry` layer and the off hand's IK) or `side_hold`
(one hand: `side_carry`, masked to the right arm, `arm_r`, over the shared
idle, walk and run).
"""
import argparse
import json
import math
import os
import secrets

DIRS = (("f", 0), ("fl", 45), ("l", 90), ("bl", 135), ("b", 180), ("br", -135), ("r", -90), ("fr", -45))
# The A3 samples between the diagonals and the side-steps (walk and crouch walk).
EXTRA = (("l67", 67.5), ("l78", 78.75), ("l112", 112.5), ("r112", -112.5), ("r78", -78.75), ("r67", -67.5),
         ("l22", 22.5), ("r22", -22.5), ("l157", 157.5), ("r157", -157.5))
# The hand-action clips (actions.py), in the action layer.
ACTIONS = ("rack_handle", "charge_handle_r", "rack_slide", "bolt_catch_press", "slide_release", "mag_change_tactical", "mag_change_empty")
# The carry and the crouched carry cross-fade over this time (s) when `crouch` crosses 0.5.
CROUCH_FADE = 0.6
# The carry and carry_aim (the carry with its spine square, under the aim) cross-fade over the aim's blend.
AIM_FADE = 0.25


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", default="assets/anims/humanoid.anim")
    ap.add_argument("--clips", default="assets/anims")
    args = ap.parse_args()
    speed = {}
    for name in ("humanoid_locomotion.clips", "humanoid_directional.clips"):
        for c in json.load(open(os.path.join(args.clips, name)))["clips"]:
            if c.get("velocity"):
                speed[c["name"]] = round(math.sqrt(sum(v * v for v in c["velocity"])), 4)

    def gait(prefix):
        extra = EXTRA if f"{prefix}_l67" in speed else ()
        return [[a, speed[f"{prefix}_{d}"], f"{prefix}_{d}"] for d, a in DIRS + extra if f"{prefix}_{d}" in speed]

    try:
        key = json.load(open(args.out))["key"]
    except (OSError, KeyError, ValueError):
        key = secrets.token_hex(8)
    p = lambda name, default=0, lo=0, hi=1: {"name": name, "default": default, "min": lo, "max": hi}  # noqa: E731
    def over(name, mask, weight, clip, i, o, restart=False):
        layer = {"name": name, "mask": mask, "mode": "override", "weight": weight, "blend_in": i, "blend_out": o, "restart": restart, "graph": {"states": [{"name": name, "clip": clip}]}}
        if mask.startswith("upper_body"):
            layer.update(ease="smooth", anchor="chest")
        return layer
    doc = {
        "format": "genos-anim",
        "version": 1,
        "key": key,
        "skeleton": {"path": "assets/rigs/humanoid.skeleton", "key": json.load(open("assets/rigs/humanoid.skeleton"))["key"]},
        "params": [p("speed", 0, 0, 6.5), p("move_angle", 0, -180, 180), p("crouch"), p("aiming"), p("firing"), p("reloading"),
                   p("aim_pitch", 0, -45, 45), p("aim_yaw", 0, -45, 45), p("grip", 1), p("hold", 1), p("feet", 1), p("look", 1),
                   p("turn", 0, -180, 180), p("reach"), p("side_hold")],
        "base": {"directional": {
            "angle": "move_angle", "speed": "speed",
            "samples": [[0, 0, "idle"]] + gait("walk") + gait("run") + [[0, speed["sprint"], "sprint"]],
            "stances": [
                {"name": "aim", "weight": "aiming", "blend_in": 0.25, "blend_out": 0.25, "ease": "smooth",
                 "samples": [[0, 0, "aim_idle"]] + gait("aim_walk")},
                {"name": "crouch", "weight": "crouch", "blend_in": 0.45, "blend_out": 0.45, "samples": [[0, 0, "crouch_idle"]] + gait("crouch_walk")},
            ],
        }},
        "turn": {"angle": "turn", "speed": "speed", "threshold": 70, "still": 0.1, "left": "turn_l_90", "right": "turn_r_90", "yaw": 90, "blend_in": 0.15},
        "layers": [
            dict(over("carry", "upper_body", "hold", "carry", 0.3, 0.3, True), anchor_yield=["crouch"],
                 graph={"states": [{"name": "regrip", "clip": "regrip"}, {"name": "carry", "clip": "carry"}, {"name": "carry_aim", "clip": "carry_aim"},
                                   {"name": "carry_crouch", "clip": "carry_crouch"}],
                        "transitions": [{"from": "regrip", "to": "carry_crouch", "after": 0.45, "when": "crouch >= 0.5"},
                                        {"from": "regrip", "to": "carry_aim", "after": 0.45, "when": "aiming >= 0.5"}, {"from": "regrip", "to": "carry", "after": 0.45},
                                        {"from": "carry", "to": "carry_crouch", "when": "crouch >= 0.5", "duration": CROUCH_FADE},
                                        {"from": "carry", "to": "carry_aim", "when": "aiming >= 0.5", "duration": AIM_FADE},
                                        {"from": "carry_aim", "to": "carry_crouch", "when": "crouch >= 0.5", "duration": CROUCH_FADE},
                                        {"from": "carry_aim", "to": "carry", "when": "aiming < 0.5", "duration": AIM_FADE},
                                        {"from": "carry_crouch", "to": "carry", "when": "crouch < 0.5", "duration": CROUCH_FADE}]}),
            # A one-handed weapon (`hands.carry: one_hand`): the right arm holds it at the side over the shared idle, walk and run.
            over("side_carry", "arm_r", "side_hold", "side_carry", 0.3, 0.3),
            over("aim", "upper_body", "aiming", "aim_c", 0.25, 0.25),
            over("reload", "upper_body_chest", "reloading", "reload", 0.15, 0.25, True),
            # The held weapon's hand actions (actions.py): one-shot clips the weapon starts.
            {"name": "action", "mask": "upper_body_chest", "mode": "override", "weight": 1, "one_shot": True, "blend_in": 0.3, "blend_out": 0.3, "ease": "smooth", "anchor": "chest",
             "graph": {"states": [{"name": n, "clip": n} for n in ACTIONS]}},
            over("fire", "upper_body_chest", "firing", "fire", 0.05, 0.15, True),
            {"name": "aim_offset", "mode": "additive", "weight": "aiming", "blend_in": 0.25, "blend_out": 0.25, "ease": "smooth",
             "aim": {"pitch": "aim_pitch", "yaw": "aim_yaw", "pitch_steps": [-45.0, 0, 45.0], "yaw_steps": [-45.0, 0, 45.0], "reference": "aim_c",
                     "clips": [["aim_dr", "aim_d", "aim_dl"], ["aim_r", "aim_c", "aim_l"], ["aim_ur", "aim_u", "aim_ul"]]}},
            over("hand_r", "hand_r", "grip", "grip_r", 0.1, 0.2),
            over("hand_l", "hand_l", "grip", "support_l", 0.1, 0.2),
        ],
        "ik": [{"name": "off_hand", "chain": ["upper_arm_l", "forearm_l", "hand_l"], "target": "foregrip_l", "weight": "hold", "blend_in": 0.45, "blend_out": 0.3, "ease": "smooth", "yield_to": ["reload", "action"]},
               {"name": "action_hand", "chain": ["upper_arm_l", "forearm_l", "hand_l"], "target": "action_grip", "weight": "reach", "blend_in": 0, "blend_out": 0}],
        "feet": {"pelvis": "pelvis", "legs": [["thigh_l", "shin_l", "foot_l"], ["thigh_r", "shin_r", "foot_r"]], "weight": "feet",
                 "plant": ["foot_l_plant", "foot_r_plant"], "ease": 0.12, "align": True},
        # The look spreads its turn over the neck and the head by the skeleton's head_turn share rule, each bone inside its limit.
        "look": {"chain": "head_turn", "yaw": "aim_yaw", "pitch": "aim_pitch", "weight": "look", "yield_to": ["aim"]},
    }
    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    with open(args.out, "w") as fh:
        json.dump(doc, fh, indent=1)
        fh.write("\n")
    print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
