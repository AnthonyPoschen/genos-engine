#!/usr/bin/env python3
"""Write mesh_do command lists for stage S3a of the soldier v2 plan.

Usage (from the repository root):
  python3 -I tools/character/soldier_s3a/commands.py bones SKELETON OUT.json
  python3 -I tools/character/soldier_s3a/commands.py renders PNG_DIR OUT.json [--clip NAME --time T --tag TAG]

bones: add_bone for every bone of the skeleton (parents first, dqs_blend 1),
then set_skeleton to it. renders: the skeleton-over-body views (front, side,
back, both hands close up, the feet, the shoulder), with `bones: true`.
"""
import argparse
import json


def bones(args):
    doc = json.load(open(args.src))
    out = []
    for b in doc["bones"]:
        out.append({"command": "add_bone", "name": b["name"], "parent": b["parent"], "position": b["position"], "tail": b["tail"], "dqs_blend": 1})
    return out


VIEWS = [
    ("front", {"yaw": 0, "center": [0, 0.89, 0.05], "extent": 0.93}),
    ("side", {"yaw": 90, "center": [0, 0.89, 0.05], "extent": 0.93}),
    ("back", {"yaw": 180, "center": [0, 0.89, 0.05], "extent": 0.93}),
    ("three_quarter", {"yaw": 35, "center": [0, 0.89, 0.05], "extent": 0.93}),
    ("hand_l_back", {"yaw": 90, "center": [0.60, 0.96, 0.15], "extent": 0.085, "part": "hand_l"}),
    ("hand_l_palm", {"yaw": -90, "center": [0.60, 0.96, 0.15], "extent": 0.085, "part": "hand_l"}),
    ("hand_l_front", {"yaw": 0, "center": [0.60, 0.96, 0.15], "extent": 0.085, "part": "hand_l"}),
    ("hand_r_palm", {"yaw": 90, "center": [-0.60, 0.96, 0.15], "extent": 0.085, "part": "hand_r"}),
    ("shoulder_l_front", {"yaw": 0, "center": [0.15, 1.38, 0.05], "extent": 0.16}),
    ("shoulder_l_side", {"yaw": 90, "center": [0.15, 1.38, 0.05], "extent": 0.16}),
    ("head_side", {"yaw": 90, "center": [0, 1.58, 0.05], "extent": 0.2}),
    ("hips_front", {"yaw": 0, "center": [0, 0.85, 0.02], "extent": 0.25}),
    ("legs_side", {"yaw": 90, "center": [0.1, 0.45, 0.05], "extent": 0.47}),
    ("foot_l_side", {"yaw": 90, "center": [0.1, 0.07, 0.07], "extent": 0.13}),
]


def renders(args):
    out = []
    for name, v in VIEWS:
        if args.only and name not in args.only.split(","):
            continue
        c = {"command": "render_view", "size": 1024, "bones": True, "png": f"{args.src}/{args.tag}{name}.png", **v}
        if name.startswith("hand_"):
            side = name[5]
            c["bones"] = [f"{f}_{k}_{side}" for f in ("thumb", "index", "middle", "ring", "pinky") for k in (1, 2, 3)] + [f"hand_{side}", f"forearm_twist_{side}"] + (["weapon"] if side == "r" else [])
        if args.clip:
            c["clip"] = args.clip
            c["time"] = args.time
        out.append(c)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("what", choices=["bones", "renders"])
    ap.add_argument("src", help="the skeleton (bones) or the PNG folder (renders)")
    ap.add_argument("out")
    ap.add_argument("--clip")
    ap.add_argument("--time", type=float, default=0.0)
    ap.add_argument("--tag", default="skel_")
    ap.add_argument("--only", help="comma-separated view names")
    args = ap.parse_args()
    cmds = bones(args) if args.what == "bones" else renders(args)
    json.dump(cmds, open(args.out, "w"), indent=1)
    print(f"{len(cmds)} commands -> {args.out}")


if __name__ == "__main__":
    main()
