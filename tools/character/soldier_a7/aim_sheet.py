#!/usr/bin/env python3
"""The editor's rifle aim, before and after, as one labelled sheet (soldier A7), at most 768 px wide.

Usage (from the repository root):
  python3 -I tools/character/soldier_a7/aim_sheet.py --row LABEL=CLIPS[:LOG] [--row ...] --out PNG
      [--work DIR] [--mesh-do PATH]

--row      one row: its label, the posed clips the aim gate writes
           (genos-debug/soldier/a7/editor_aim.clips, from
           `the_rifle_aim_is_bladed_upright_and_planted` in crates/scene-program)
           and optionally that run's log: the row's label then carries the
           centre aim's side bend, head roll, shoulder line and feet
--out      the sheet (PNG)
--work     work folder for the armed copy and the frames (default
           ./genos-debug/soldier/a7/render)
--mesh-do  the mesh_do binary (default target/release/examples/mesh_do)

Per row two strips: the centre aim from the front, the right side and the
top (256 px each), then the grid's corners (up left, up right, down left,
down right) from the front (192 px each).
"""
import argparse
import json
import os
import re
import subprocess
import sys

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a6"))
from carry_sheet import armed  # noqa: E402

WIDTH, LABEL = 768, 12
VIEWS = [("aim_c", "front", 0.0, 8.0), ("aim_c", "side", -90.0, 8.0), ("aim_c", "top", 0.0, 85.0),
         ("aim_ul", "up left", 0.0, 8.0), ("aim_ur", "up right", 0.0, 8.0), ("aim_dl", "down left", 0.0, 8.0), ("aim_dr", "down right", 0.0, 8.0)]


def numbers(log):
    """The centre aim's measures from a gate log, one short line."""
    text = open(log).read()

    def grab(pattern):
        m = re.search(pattern, text)
        return m.group(1) if m else "?"
    return (f"side {grab(r'aim_c: spine and chest side bend ([-+0-9.]+)')}, roll {grab(r'aim_c: head roll ([-+0-9.]+)')}, "
            f"shoulders {grab(r'aim_c: shoulder line ([-+0-9.]+)')}, lean {grab(r'aim_c: torso lean ([-+0-9.]+)')}, "
            f"feet {grab(r'aim_c: front foot ([-+0-9.]+)')}/{grab(r'rear foot out ([-+0-9.]+)')} deg, width {grab(r'width ([0-9.]+) cm')} cm")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--row", action="append", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--work", default="genos-debug/soldier/a7/render")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    args = ap.parse_args()
    os.makedirs(args.work, exist_ok=True)
    body = armed(args.mesh_do, args.work, "m4_rifle")
    rows = []
    for r, spec in enumerate(args.row):
        label, rest = spec.split("=", 1)
        clips_path, _, log = rest.partition(":")
        clips = {c["name"]: c for c in json.load(open(clips_path))["clips"]}
        work = os.path.join(args.work, f"work_{r}.gmesh")
        with open(body, "rb") as src, open(work, "wb") as dst:
            dst.write(src.read())
        cmds, pngs = [], []
        for name in sorted({v[0] for v in VIEWS}):
            c = clips[f"m4_rifle_{name}"]
            cmds.append({"command": "set_clip", "name": name, "duration": max(c["duration"], 0.01), "tracks": c["tracks"]})
        for i, (name, _, yaw, pitch) in enumerate(VIEWS):
            png = os.path.join(args.work, f"row{r}_{i}.png")
            cmds.append({"command": "render_view", "clip": name, "time": 0.0, "yaw": yaw, "pitch": pitch, "frame": "feature",
                         "center": [0.0, 1.0, 0.1], "radius": 1.0, "size": 384, "png": png})
            pngs.append(png)
        path = os.path.join(args.work, f"cmds_{r}.json")
        json.dump(cmds, open(path, "w"))
        subprocess.run([args.mesh_do, work, path, "--no-save"], check=True, capture_output=True)
        os.remove(work)
        rows.append((label + (": " + numbers(log) if log else ""), pngs))
    big, small = WIDTH // 3, WIDTH // 4
    step = 3 * LABEL + big + small
    sheet = Image.new("RGB", (WIDTH, len(rows) * step), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    for r, (label, pngs) in enumerate(rows):
        y = r * step
        d.text((2, y), label[:150], fill=(0, 0, 0))
        for c, png in enumerate(pngs):
            size, x, top = (big, c * big, y + 2 * LABEL) if c < 3 else (small, (c - 3) * small, y + 3 * LABEL + big)
            sheet.paste(Image.open(png).convert("RGB").resize((size, size)), (x, top))
            d.text((x + 3, top + 2), VIEWS[c][1], fill=(230, 230, 230))
    sheet.save(args.out)
    print(os.path.abspath(args.out))


if __name__ == "__main__":
    main()
