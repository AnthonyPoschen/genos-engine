#!/usr/bin/env python3
"""The editor's carry as one labelled sheet (soldier A6), at most 768 px wide.

Usage (from the repository root):
  python3 -I tools/character/soldier_a6/carry_sheet.py --clips PATH --out PNG [--work DIR] [--title TEXT] [--mesh-do PATH] [--yaw DEG]

--clips    the posed clips the carry gate writes
           (genos-debug/soldier/a6/editor_carry.clips, from
           `held_carry_gates` in crates/scene-program)
--out      the sheet (PNG)
--work     work folder for the armed copies and frames (default
           ./genos-debug/soldier/a6/render); the armed copies are made once:
           the dressed soldier with the M4 (vertical grip, ACOG, magazine)
           or the pistol imported on its `weapon` bone, where the editor holds it
--title    a line on top of the sheet
--yaw      the camera's turn about the soldier (default 0: the front)
--mesh-do  the mesh_do binary (default target/release/examples/mesh_do)

Rows: each clip (weapon and state); columns: phases 0, 0.25, 0.5, 0.75 of
the recorded second, and a side view at phase 0.
"""
import argparse
import json
import os
import subprocess

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
PLACE = os.path.join(HERE, "..", "soldier_a2", "place_rifle.py")
SOLDIER = "assets/source/soldier/dressed_cage.gmesh"
WEAPONS = {"m4_rifle": ("assets/meshes/m4_rifle.json", ["foregrip", "optic", "magazine", "muzzle"]), "pistol": ("assets/meshes/pistol.json", []),
           "ak_rifle": ("assets/meshes/ak_rifle.json", ["stock", "handguard", "rear_sight", "magazine", "muzzle"])}
CELL, LABEL = 150, 14


def mesh_do(binary, doc, cmds):
    r = subprocess.run([binary, doc, cmds], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(r.stderr[-2000:])
    return r.stdout


def armed(binary, work, option):
    out = os.path.join(work, f"armed_{option}.gmesh")
    if os.path.exists(out):
        return out
    path, attachments = WEAPONS[option]
    cmds = []
    for i, slot in enumerate([""] + attachments):
        placed = os.path.join(work, f"placed_{option}_{i}.json")
        subprocess.run(["python3", "-I", PLACE, path, placed] + (["--attachment", slot] if slot else []), check=True, capture_output=True)
        cmds.append({"command": "import_document", "path": placed, "part": f"{option}_{slot or 'body'}", "bone": "weapon"})
    tmp = out + ".tmp.gmesh"
    with open(SOLDIER, "rb") as src, open(tmp, "wb") as dst:
        dst.write(src.read())
    path_cmds = os.path.join(work, f"arm_{option}.json")
    json.dump(cmds, open(path_cmds, "w"))
    mesh_do(binary, tmp, path_cmds)
    os.replace(tmp, out)
    for f in os.listdir(work):
        if f.startswith(f"placed_{option}_") or f == f"{os.path.basename(tmp)}.history.json":
            os.remove(os.path.join(work, f))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--clips", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--work", default="genos-debug/soldier/a6/render")
    ap.add_argument("--title", default="")
    ap.add_argument("--yaw", type=float, default=0.0)
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    args = ap.parse_args()
    os.makedirs(args.work, exist_ok=True)
    clips = json.load(open(args.clips))["clips"]
    phases = [0.0, 0.25, 0.5, 0.75]
    rows = []
    for option in WEAPONS:
        mine = [c for c in clips if c["name"].startswith(option + "_")]
        if not mine:
            continue
        body = armed(args.mesh_do, args.work, option)
        work = os.path.join(args.work, f"work_{option}.gmesh")
        with open(body, "rb") as src, open(work, "wb") as dst:
            dst.write(src.read())
        cmds = []
        for c in mine:
            cmds.append({"command": "set_clip", "name": c["name"], "duration": c["duration"], "tracks": c["tracks"]})
            pngs = []
            for i, (ph, yaw) in enumerate([(p, args.yaw) for p in phases] + [(0.0, 90.0)]):
                png = os.path.join(args.work, f"{c['name']}_{i}.png")
                center = [0.0, 0.75 if "crouch" in c["name"] else 1.0, 0.1]
                cmds.append({"command": "render_view", "clip": c["name"], "time": ph * c["duration"], "yaw": yaw, "pitch": 8, "frame": "feature",
                             "center": center, "radius": 0.9, "size": CELL, "png": png})
                pngs.append(png)
            rows.append((c["name"], pngs))
        path = os.path.join(args.work, f"cmds_{option}.json")
        json.dump(cmds, open(path, "w"))
        subprocess.run([args.mesh_do, work, path, "--no-save"], check=True, capture_output=True)
        os.remove(work)
    cols = len(phases) + 1
    top = LABEL if args.title else 0
    sheet = Image.new("RGB", (cols * CELL, top + len(rows) * (CELL + LABEL)), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    if args.title:
        d.text((3, 1), args.title, fill=(0, 0, 0))
    for r, (name, pngs) in enumerate(rows):
        y = top + r * (CELL + LABEL)
        for c, png in enumerate(pngs):
            label = f"{name} side" if c == len(phases) else f"{name} {phases[c]:.2f}"
            d.text((c * CELL + 2, y + 1), label, fill=(0, 0, 0))
            sheet.paste(Image.open(png).convert("RGB").resize((CELL, CELL)), (c * CELL, y + LABEL))
    sheet.thumbnail((768, 4000))
    sheet.save(args.out)
    print(os.path.abspath(args.out))


if __name__ == "__main__":
    main()
