"""Soldier v2 S2: the body regions that clothing options hide, the ear_tuck
slot shape, and the option effects (skills/humanoid/SLOTS.md). Writes a
mesh_do step list; run it on the dressed document after slots.py.

Regions are child parts of the body (and `hair_top` of the hair), with the
standard names. Each stops one cage ring inside the garment's edge, so the
hidden faces end under the garment, not at its rim:

- `feet`: the leg skin 35 mm and more under the lowest point of the boot
  shaft's top rim (the boots option hides it).
- `hands`: each hand and its fingers, less the wrist ring under the glove
  cuff (gloves).
- `forearm_l`, `forearm_r`: the arm skin from 35 mm over the wrist ring to
  the elbow, 0.24 m along the forearm (the coat, long sleeves).
- `hair_top`: the hair 12 mm and more over the helmet rim (the helmet).

`ear_tuck`: from checkpoint `before_ear_tuck`, each ear vertex moves toward
the side of the head (its height over the ear root plane x = +-ROOT_X scaled
by --tuck over 1.68 m, fading to none at 1.66 m; where the hair sheet lies
over the helix top it stays), then `record_slot_shape` keeps the move as the shape and puts the
rest pose back. The helmet option drives it at 1. The body skin in the rest
pose does not move.
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import layer_gaps as L  # noqa: E402
from helmet import rim_height  # noqa: E402

ROOT_X = 0.075  # the ear root plane, |x| (head template v2: ear_root_l at x 0.075 to 0.077)
RING = 0.035    # one cage ring


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with its slots set")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--tuck", type=float, default=0.6, help="ear height over its root plane kept by ear_tuck (default 0.6: the high-cut shell clears the ears, and a deeper fold crossed the hair, the eyewear arms and the shell); not where the hair covers the ear")
    a = ap.parse_args()
    ids, pos, index, faces, parts = L.load(a.document)

    def vset(name):
        return {index[v] for v in L.tree(parts, name)} if name in parts else set()

    def vid(ks):
        return sorted(int(ids[k]) for k in ks)

    cmds = []
    regions = {}
    # feet: under the boot rim
    boots = pos[sorted(vset("boots"))]
    rim_y = boots[:, 1].max() - 0.02  # the shaft's top rim (it slopes about 2 cm)
    legs = vset("leg_l") | vset("leg_r")
    regions["feet"] = ("body", {k for k in legs if pos[k][1] < rim_y - RING})
    # hands, less the wrist rings
    hands = set()
    for side in ("l", "r"):
        hands |= vset(f"hand_{side}") - vset(f"hand_{side}_wrist_ring")
    regions["hands"] = ("body", hands)
    # forearms
    for side in ("l", "r"):
        ring = pos[sorted(vset(f"hand_{side}_wrist_ring"))].mean(axis=0)
        arm = vset(f"arm_{side}")
        dist = {k: np.linalg.norm(pos[k] - ring) for k in arm}
        regions[f"forearm_{side}"] = ("body", {k for k, d in dist.items() if RING <= d <= 0.24})
    # hair under the helmet shell
    hair = vset("hair")
    centre = np.array([0.0, 1.665, 0.060])
    top = set()
    for k in hair:
        d = pos[k] - centre
        d /= np.linalg.norm(d)
        if pos[k][1] > rim_height(d) + 0.012:
            top.add(k)
    regions["hair_top"] = ("hair", top)

    for name, (parent, ks) in regions.items():
        if name in parts:
            cmds.append({"command": "remove_part", "name": name})
        cmds.append({"command": "add_part", "name": name, "parent": parent, "vertices": vid(ks)})
        print(f"{name}: {len(ks)} vertices under {parent}")

    # ear_tuck: fold each ear toward the head
    cmds.append({"command": "checkpoint", "name": "before_ear_tuck"})
    moved = 0
    hair_t = pos[L.tris(L.part_faces(index, faces, parts, "hair")[0])]
    for side, sgn in (("ear_l", 1.0), ("ear_r", -1.0)):
        ks = sorted(vset(side))
        # where the hair sheet lies over the ear (the helix top) or under it
        # (the v2 ear's front top) the ear does not move: folded in or out it
        # crossed the hair layer
        o = np.array([[sgn * 0.3, pos[k][1], pos[k][2]] for k in ks])
        hit, _ = L.ray_hits(o, np.repeat(np.array([[-sgn, 0.0, 0.0]]), len(ks), 0), hair_t, 0.3)
        stays = {k for k, h in zip(ks, hit) if np.isfinite(h)}
        stay = pos[sorted(stays)]
        for k in ks:
            x = pos[k][0]
            h = sgn * x - ROOT_X
            if h <= 0 or k in stays:
                continue
            # the shell's edge and pads press the top of the ear: full fold over
            # 1.68 m, none under 1.66 m (folding the lobe flipped its back faces)
            wy = float(np.clip((pos[k][1] - 1.66) / 0.02, 0, 1))
            # and none next to an ear vertex that stays, fading in over 10 mm:
            # a fold beside it tilted its normal, and on head template v2
            # layer_check then saw the hair and the eyewear arm through it
            if len(stay):
                wy *= float(np.clip(np.min(np.linalg.norm(stay - pos[k], axis=1)) / 0.010, 0, 1))
            nh = h * (1 - wy * (1 - a.tuck))
            if nh >= h:
                continue
            nx = sgn * (ROOT_X + nh)
            cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[k])]})
            cmds.append({"command": "select_move", "delta": [round(float(nx - x), 7), 0.0, 0.0]})
            moved += 1
    cmds.append({"command": "record_slot_shape", "name": "ear_tuck", "base": "before_ear_tuck"})
    print(f"ear_tuck: {moved} ear vertices")

    effects = [("boots", "combat_boots", {"hides": ["feet"]}),
               ("gloves", "combat_gloves", {"hides": ["hands"]}),
               ("top", "ocp_coat", {"hides": ["forearm_l", "forearm_r"]}),
               ("helmet", "ihps_cover", {"hides": ["hair_top"], "shapes": {"ear_tuck": 1}})]
    for slot, option, eff in effects:
        cmds.append({"command": "set_option_effects", "slot": slot, "option": option, **eff})
    json.dump(cmds, open(a.out, "w"))


if __name__ == "__main__":
    main()
