#!/usr/bin/env python3
"""Contact sheets of the bound soldier body playing the locomotion clips.

Usage (from the repository root, after tools/character/soldier_a1/bind.sh):
  python3 -I tools/character/soldier_a1/render_sheets.py [CLIPS ...] [--body GMESH] [--out DIR] [--tag TAG] [--frames N] [--only NAMES]

CLIPS     clip sets (default assets/anims/humanoid_locomotion.clips and
          assets/anims/humanoid_directional.clips)
--body    the bound body (default ./genos-debug/soldier/a1/bound.gmesh)
--out     where the frames and sheets go (default ./genos-debug/soldier/a1/sheets)
--tag     a name for this round, so a new round never reuses a file name (default r1)
--frames  frames per cycle (default 8)
--only    comma-separated clip names (default every clip)
--group   put the clips on one sheet of this name, in --only order (default:
          one sheet per gait)
--mesh-do the mesh_do binary (default target/release/examples/mesh_do)

Each row is one clip, seen from the side of its movement (the camera looks
across the direction of travel), frames at equal shares of the cycle from the
left foot's contact. The body plays in place; the ground slides back at the
clip's speed, so a tick on the floor line marks where the planted foot should
stay. A sheet is at most 768 px wide.
"""
import argparse
import json
import os
import shutil
import subprocess

from PIL import Image, ImageDraw

SIZE = 220
CENTER = [0.0, 0.88, 0.0]
EXTENT = 1.0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("clips", nargs="*", default=["assets/anims/humanoid_locomotion.clips", "assets/anims/humanoid_directional.clips"])
    ap.add_argument("--body", default="genos-debug/soldier/a1/bound.gmesh")
    ap.add_argument("--out", default="genos-debug/soldier/a1/sheets")
    ap.add_argument("--tag", default="r1")
    ap.add_argument("--frames", type=int, default=8)
    ap.add_argument("--only", default="")
    ap.add_argument("--group", default="")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    args = ap.parse_args()
    clips = [c for p in args.clips for c in json.load(open(p))["clips"]]
    if args.only:
        keep = args.only.split(",")
        clips = sorted((c for c in clips if c["name"] in keep), key=lambda c: keep.index(c["name"]))
    frames_dir = os.path.join(args.out, f"frames_{args.tag}")
    os.makedirs(frames_dir, exist_ok=True)
    work = os.path.join(args.out, "work.gmesh")
    shutil.copy(args.body, work)
    cmds = []
    import math
    for c in clips:
        cmds.append({"command": "set_clip", "name": c["name"], "duration": c["duration"], "tracks": c["tracks"]})
        v = c.get("velocity", [0, 0, 1])
        angle = math.degrees(math.atan2(v[0], v[2])) if any(v) else 0.0
        for k in range(args.frames):
            t = c["duration"] * k / args.frames
            cmds.append({"command": "render_view", "clip": c["name"], "time": t, "yaw": angle + 90, "pitch": 0, "frame": "feature", "center": CENTER, "radius": EXTENT,
                         "size": SIZE, "png": os.path.join(frames_dir, f"{c['name']}_{k}.png")})
    path = os.path.join(args.out, f"render_{args.tag}.json")
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([args.mesh_do, work, path, "--no-save"], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(r.stderr[-2000:])
    for f in (work, work + ".history.json"):
        if os.path.exists(f):
            os.remove(f)
    # sheets: rows of frames, cropped to the figure's middle, at most 768 px wide
    cell_w = min(SIZE, 768 // args.frames)
    left = (SIZE - cell_w) // 2
    rows_per_sheet = 8 if not args.group else len(clips)
    groups = {}
    for c in clips:
        g = args.group or (c["name"].rsplit("_", 1)[0] if c["name"].split("_")[-1] in ("f", "fl", "l", "bl", "b", "br", "r", "fr") else "single")
        groups.setdefault(g, []).append(c)
    out = []
    for g, cs in groups.items():
        for start in range(0, len(cs), rows_per_sheet):
            part = cs[start:start + rows_per_sheet]
            label_h = 14
            sheet = Image.new("RGB", (cell_w * args.frames, (SIZE + label_h) * len(part)), (255, 255, 255))
            draw = ImageDraw.Draw(sheet)
            for row, c in enumerate(part):
                y0 = row * (SIZE + label_h)
                speed = math.hypot(*c.get("velocity", [0, 0, 0]))
                draw.text((2, y0 + 1), f"{c['name']}  {c['duration']} s  {speed:.1f} m/s  (frames at k/{args.frames} of the cycle; L contact = 0)", fill=(0, 0, 0))
                for k in range(args.frames):
                    im = Image.open(os.path.join(frames_dir, f"{c['name']}_{k}.png")).convert("RGB")
                    sheet.paste(im.crop((left, 0, left + cell_w, SIZE)), (k * cell_w, y0 + label_h))
                    draw.line([(k * cell_w, y0 + label_h), (k * cell_w, y0 + label_h + SIZE)], fill=(200, 200, 200))
            name = os.path.join(args.out, f"sheet_{g}_{start // rows_per_sheet}_{args.tag}.png")
            sheet.save(name)
            out.append(os.path.abspath(name))
    print("\n".join(out))


if __name__ == "__main__":
    main()
