#!/usr/bin/env python3
"""Render the bound, dressed soldier in poses and put the views in one
labelled contact sheet (at most 768 px wide).

Usage (from the repository root, after posed_check.py --clips-only):
  python3 -I tools/character/soldier_s3b/renders.py DOC.gmesh SHEET.png
      [--clips genos-debug/soldier/s3b/posed/pose_clips.json]
      [--views NAME:POSE:YAW:CX,CY,CZ:EXTENT ...] [--cols 4] [--tile 192]
      [--mesh-do target/release/examples/mesh_do] [--test-aim CLIPS]
      [--arm OPTION] [--work DIR]

Without --views it renders the full figure at a three-quarter view in eight
poses (rest, shoulder raise, arms overhead, elbow 140, hip flexion 90, crouch,
deep squat, head turn). A view's POSE is a clip name from the pose clips (normal, extreme and
production, as NAME@KEY), the test aim clips, or
`rest`. The tiles are written beside SHEET as SHEET_<name>.png.
--arm OPTION puts the weapon slot's option (m4_rifle, ak_rifle) in the
soldier's hand for the render (tools/character/soldier_a6/carry_sheet.py
`armed`: the weapon document and its default attachments on the `weapon`
bone); a view whose pose starts with `pistol` holds the pistol. --work is
the folder for the armed copies (default ./genos-debug/soldier/s3b/armed).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys

from PIL import Image, ImageDraw

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "soldier_a6"))
import carry_sheet  # noqa: E402

FULL = [
    ("rest", "rest", 35), ("shoulder raise 90", "pose_shoulder_raise", 35), ("arms overhead 127", "pose_arms_overhead", 35),
    ("elbow 140", "pose_elbow_140", 35), ("hip flexion 90", "pose_hip_flexion_90", 60), ("crouch", "pose_crouch", 60),
    ("deep squat", "pose_deep_squat", 60), ("head turn 60", "pose_head_turn_60", 35),
]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("sheet")
    ap.add_argument("--clips", default="genos-debug/soldier/s3b/posed/pose_clips.json")
    ap.add_argument("--views", nargs="*")
    ap.add_argument("--cols", type=int, default=4)
    ap.add_argument("--tile", type=int, default=192)
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--test-aim", default="assets/test/anims/test_humanoid_aim.clips", help="more pose clips; \"\" for none (skel3: the test aim set still keys the one neck bone)")
    ap.add_argument("--arm", default="", help="the weapon slot option to hold (m4_rifle, ak_rifle); a pistol pose holds the pistol")
    ap.add_argument("--work", default="genos-debug/soldier/s3b/armed")
    args = ap.parse_args()
    clips = json.load(open(args.clips))
    cmds = clips["normal"] + clips["extreme"] + clips.get("production", [])
    # The aim clips (aim_c, aim_d, aim_dl, ...) are poses too.
    if args.test_aim:
        cmds += [dict(c, command="set_clip") for c in json.load(open(args.test_aim))["clips"]]
    views = []
    if args.views:
        for v in args.views:
            name, pose, yaw, c, ext = v.split(":")
            views.append((name, pose, float(yaw), [float(x) for x in c.split(",")], float(ext)))
    else:
        views = [(n, p, y, [0, 0.9, 0.05], 0.95) for n, p, y in FULL]
    base = os.path.splitext(args.sheet)[0]
    tiles = []
    groups = {}
    for name, pose, yaw, centre, extent in views:
        png = f"{base}_{name.replace(' ', '_')}.png"
        c = {"command": "render_view", "size": args.tile * 2, "yaw": yaw, "pitch": 8, "center": centre, "extent": extent, "png": png}
        if pose != "rest":
            c["clip"], c["time"] = pose, 0
        arm = ("pistol" if pose.startswith("pistol") else args.arm) if args.arm else ""
        groups.setdefault(arm, []).append(c)
        tiles.append((name, png))
    for arm, renders in groups.items():
        doc = args.doc
        if arm:
            os.makedirs(args.work, exist_ok=True)
            carry_sheet.SOLDIER = args.doc
            doc = carry_sheet.armed(args.mesh_do, args.work, arm)
        work = f"{base}_work_{arm or 'bare'}.gmesh"
        shutil.copyfile(doc, work)
        path = f"{base}_commands_{arm or 'bare'}.json"
        json.dump(cmds + renders, open(path, "w"))
        r = subprocess.run([args.mesh_do, work, path, "--no-save"], capture_output=True, text=True)
        os.remove(work)
        os.remove(path)
        if r.returncode != 0:
            print(r.stderr[-2000:])
            sys.exit(2)
    t = args.tile
    rows = (len(tiles) + args.cols - 1) // args.cols
    sheet = Image.new("RGB", (t * args.cols, rows * (t + 16)), "white")
    draw = ImageDraw.Draw(sheet)
    for n, (name, png) in enumerate(tiles):
        im = Image.open(png).convert("RGB")
        im.thumbnail((t, t))
        x, y = (n % args.cols) * t, (n // args.cols) * (t + 16)
        sheet.paste(im, (x + (t - im.width) // 2, y + 16))
        draw.text((x + 4, y + 2), name, fill="black")
    sheet.save(args.sheet)
    print(f"sheet {sheet.width}x{sheet.height}: {os.path.abspath(args.sheet)}")


if __name__ == "__main__":
    main()
