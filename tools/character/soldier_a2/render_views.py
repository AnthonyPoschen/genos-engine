#!/usr/bin/env python3
"""A contact sheet of baked animator clips on the armed body, whole figure and rifle in each cell.

Usage (from the repository root, after tools/character/soldier_a2/render.sh):
  python3 -I tools/character/soldier_a2/render_views.py [--body GMESH] [--clips PATH] [--out DIR] [--tag TAG]
      [--only NAMES] [--times SHARES] [--yaws DEGREES] [--mesh-do PATH]

--body     the body with the rifle (default ./genos-debug/soldier/a2/armed.gmesh)
--clips    the baked clips (default ./genos-debug/soldier/a2/baked/humanoid_baked.clips)
--out      where the frames and the sheet go (default ./genos-debug/soldier/a2/sheets)
--tag      a name for this round, so a new round never reuses a file name (default v1)
--only     comma-separated clip names (default every clip)
--times    comma-separated shares of each clip's length (default 0,0.5)
--yaws     comma-separated camera yaws in degrees (default 90,150: the side, and the front three-quarter)
--mesh-do  the mesh_do binary (default target/release/examples/mesh_do)

Each row is one clip; each cell one time and one view. Cells are 190 px, so a
row of four is 760 px wide.
"""
import argparse
import json
import os
import shutil
import subprocess

from PIL import Image, ImageDraw

SIZE = 190
CENTER = [0.0, 1.0, 0.2]
RADIUS = 0.85


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--body", default="genos-debug/soldier/a2/armed.gmesh")
    ap.add_argument("--clips", default="genos-debug/soldier/a2/baked/humanoid_baked.clips")
    ap.add_argument("--out", default="genos-debug/soldier/a2/sheets")
    ap.add_argument("--tag", default="v1")
    ap.add_argument("--only", default="")
    ap.add_argument("--times", default="0,0.5")
    ap.add_argument("--yaws", default="90,150")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    args = ap.parse_args()
    clips = json.load(open(args.clips))["clips"]
    if args.only:
        keep = args.only.split(",")
        clips = sorted((c for c in clips if c["name"] in keep), key=lambda c: keep.index(c["name"]))
    times = [float(t) for t in args.times.split(",")]
    yaws = [float(y) for y in args.yaws.split(",")]
    frames = os.path.join(args.out, f"frames_{args.tag}")
    os.makedirs(frames, exist_ok=True)
    work = os.path.join(args.out, "work.gmesh")
    shutil.copy(args.body, work)
    cmds, cells = [], []
    for c in clips:
        cmds.append({"command": "set_clip", "name": c["name"], "duration": c["duration"], "tracks": c["tracks"]})
        row = []
        for share in times:
            for yaw in yaws:
                png = os.path.join(frames, f"{c['name']}_{share}_{yaw}.png")
                cmds.append({"command": "render_view", "clip": c["name"], "time": min(share * c["duration"], c["duration"] - 1 / 60), "yaw": yaw, "pitch": 8,
                             "frame": "feature", "center": CENTER, "radius": RADIUS, "size": SIZE, "png": png})
                row.append((png, f"t {share:.2f}  yaw {yaw:.0f}"))
        cells.append((c["name"], row))
    path = os.path.join(args.out, f"views_{args.tag}.json")
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([args.mesh_do, work, path, "--no-save"], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(r.stderr[-2000:])
    for f in (work, work + ".history.json"):
        if os.path.exists(f):
            os.remove(f)
    label = 14
    width = SIZE * len(times) * len(yaws)
    sheet = Image.new("RGB", (width, (SIZE + label) * len(cells)), (255, 255, 255))
    draw = ImageDraw.Draw(sheet)
    for i, (name, row) in enumerate(cells):
        y0 = i * (SIZE + label)
        draw.text((2, y0 + 1), name + "   " + "  |  ".join(t for _, t in row), fill=(0, 0, 0))
        for k, (png, _) in enumerate(row):
            sheet.paste(Image.open(png).convert("RGB").resize((SIZE, SIZE)), (k * SIZE, y0 + label))
    out = os.path.abspath(os.path.join(args.out, f"sheet_views_{args.tag}.png"))
    sheet.save(out)
    print(out)


if __name__ == "__main__":
    main()
