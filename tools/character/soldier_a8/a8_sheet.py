#!/usr/bin/env python3
"""The soldier's neck, aim and carry before and after (soldier A8), as labelled sheets at most 768 px wide.

Usage (from the repository root):
  python3 -I tools/character/soldier_a8/a8_sheet.py --kind aim|carry|look --row LABEL=CLIPS[:LOG] [--row ...] --out PNG
      [--work DIR] [--mesh-do PATH]

--kind     aim: the posed clips `the_rifle_aim_is_bladed_upright_and_planted`
           writes (genos-debug/soldier/a7/editor_aim.clips); per row the
           centre aim from the front, the right side and three-quarter, the
           neck close up from the side and the front, and the grid's four
           corners. carry: the clips `the_held_weapon_is_carried_two_handed_low_or_one_handed_at_the_side`
           writes (genos-debug/soldier/a6/editor_carry.clips); per row the
           rifle carry standing and walking, each from the front, the side
           and the top. look (skel3): the neck close up from the side and
           the front, ahead, turned left and right, up and down
           (tools/character/soldier_skel3/look_clips.py writes the clips)
--row      one row: its label, the clips, and optionally that run's gate log
           (the label then carries the row's measured numbers)
--out      the sheet (PNG)
--work     work folder for the armed copy and the frames (default
           ./genos-debug/soldier/a8/render)
--mesh-do  the mesh_do binary (default target/release/examples/mesh_do)
--soldier  the dressed soldier to pose (default assets/source/soldier/dressed_cage.gmesh)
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
import carry_sheet  # noqa: E402
from carry_sheet import armed  # noqa: E402

WIDTH, LABEL = 768, 12
BODY = ([0.0, 1.0, 0.1], 1.0)
NECK = ([0.0, 1.5, 0.05], 0.32)
# (clip, time, label, yaw, pitch, frame (centre, radius), strip)
VIEWS = {
    "aim": [("m4_rifle_aim_c", 0.0, "front", 0.0, 8.0, BODY, 0), ("m4_rifle_aim_c", 0.0, "right side", -90.0, 8.0, BODY, 0),
            ("m4_rifle_aim_c", 0.0, "three-quarter", -40.0, 12.0, BODY, 0),
            ("m4_rifle_aim_c", 0.0, "neck, side", -90.0, 5.0, NECK, 1), ("m4_rifle_aim_c", 0.0, "neck, front", 0.0, 5.0, NECK, 1),
            ("m4_rifle_aim_c", 0.0, "neck, back", 160.0, 10.0, NECK, 1),
            ("m4_rifle_aim_ul", 0.0, "up left", 0.0, 8.0, BODY, 2), ("m4_rifle_aim_ur", 0.0, "up right", 0.0, 8.0, BODY, 2),
            ("m4_rifle_aim_dl", 0.0, "down left", 0.0, 8.0, BODY, 2), ("m4_rifle_aim_dr", 0.0, "down right", -90.0, 8.0, BODY, 2)],
    "carry": [("m4_rifle_idle", 0.0, "idle front", 0.0, 8.0, BODY, 0), ("m4_rifle_idle", 0.0, "idle side", -90.0, 8.0, BODY, 0),
              ("m4_rifle_idle", 0.0, "idle top", 0.0, 80.0, BODY, 0),
              ("m4_rifle_walk", 0.25, "walk front", 0.0, 8.0, BODY, 1), ("m4_rifle_walk", 0.25, "walk side", -90.0, 8.0, BODY, 1),
              ("m4_rifle_walk", 0.25, "walk top", 0.0, 80.0, BODY, 1)],
    # skel3: the head turn and the look up and down (tools/character/soldier_skel3/look_clips.py), the neck close up.
    "look": [(c, 0.0, f"{c[5:]} side", -90.0, 5.0, NECK, 0) for c in ("look_ahead", "look_left", "look_right", "look_up", "look_down")]
    + [(c, 0.0, f"{c[5:]} front", 0.0, 5.0, NECK, 1) for c in ("look_ahead", "look_left", "look_right", "look_up", "look_down")],
}


def numbers(kind, log):
    """The row's measures from a gate log, one short line."""
    text = open(log).read()

    def grab(pattern):
        m = re.search(pattern, text)
        return m.group(1) if m else "?"
    if kind == "aim":
        return (f"aim_c neck flex {grab(r'm4 aim_c: neck flexion ([-+0-9.]+)')} side {grab(r'm4 aim_c: neck flexion [-+0-9.]+ \(at most 20\), side bend ([-+0-9.]+)')} "
                f"twist {grab(r'm4 aim_c: neck flexion .*?twist ([-+0-9.]+)')}; skin stretch {grab(r'STRETCH m4 aim_c: neck skin ([0-9.]+)')}; "
                f"lean down {grab(r'm4 aim_d: torso lean ([-+0-9.]+)')} up {grab(r'm4 aim_u: torso lean ([-+0-9.]+)')}")
    return (f"idle clavicle l {grab(r'm4_rifle idle: worst clavicles forward l ([-+0-9.]+)')}, chest right {grab(r'm4_rifle idle: chest turned ([-+0-9.]+)')}, "
            f"vest gap {grab(r'm4_rifle idle: rifle on the vest: least gap ([-+0-9.]+)')} cm over {grab(r'm4_rifle idle: rifle on the vest: .*?of it over ([0-9.]+)')} cm, "
            f"skin {grab(r'STRETCH m4_rifle idle, worst: neck skin ([0-9.]+)')}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--kind", choices=sorted(VIEWS), required=True)
    ap.add_argument("--row", action="append", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--work", default="genos-debug/soldier/a8/render")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--soldier", default=carry_sheet.SOLDIER, help="the dressed soldier to pose (default the asset; a before row can take an older copy)")
    args = ap.parse_args()
    carry_sheet.SOLDIER = args.soldier
    os.makedirs(args.work, exist_ok=True)
    body = armed(args.mesh_do, args.work, "m4_rifle")
    views = VIEWS[args.kind]
    rows = []
    for r, spec in enumerate(args.row):
        label, rest = spec.split("=", 1)
        clips_path, _, log = rest.partition(":")
        clips = {c["name"]: c for c in json.load(open(clips_path))["clips"]}
        work = os.path.join(args.work, f"work_{args.kind}_{r}.gmesh")
        with open(body, "rb") as src, open(work, "wb") as dst:
            dst.write(src.read())
        cmds, pngs = [], []
        for name in sorted({v[0] for v in views}):
            c = clips[name]
            cmds.append({"command": "set_clip", "name": name, "duration": max(c["duration"], 0.01), "tracks": c["tracks"]})
        for i, (name, time, _, yaw, pitch, (centre, radius), _) in enumerate(views):
            png = os.path.join(args.work, f"{args.kind}_row{r}_{i}.png")
            cmds.append({"command": "render_view", "clip": name, "time": time, "yaw": yaw, "pitch": pitch, "frame": "feature",
                         "center": centre, "radius": radius, "size": 384, "png": png})
            pngs.append(png)
        path = os.path.join(args.work, f"cmds_{args.kind}_{r}.json")
        json.dump(cmds, open(path, "w"))
        subprocess.run([args.mesh_do, work, path, "--no-save"], check=True, capture_output=True)
        os.remove(work)
        rows.append((label + (": " + numbers(args.kind, log) if log else ""), pngs))
    strips = sorted({v[6] for v in views})
    per = {s: [i for i, v in enumerate(views) if v[6] == s] for s in strips}
    size = {s: WIDTH // len(per[s]) for s in strips}
    step = LABEL * 2 + sum(size[s] for s in strips)
    sheet = Image.new("RGB", (WIDTH, len(rows) * step), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    for r, (label, pngs) in enumerate(rows):
        y = r * step
        d.text((2, y), label[:150], fill=(0, 0, 0))
        top = y + 2 * LABEL
        for s in strips:
            for c, i in enumerate(per[s]):
                x = c * size[s]
                sheet.paste(Image.open(pngs[i]).convert("RGB").resize((size[s], size[s])), (x, top))
                d.text((x + 3, top + 2), views[i][2], fill=(230, 230, 230))
            top += size[s]
    sheet.save(args.out)
    print(os.path.abspath(args.out))


if __name__ == "__main__":
    main()
