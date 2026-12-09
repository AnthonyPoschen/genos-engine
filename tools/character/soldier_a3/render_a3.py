#!/usr/bin/env python3
"""The A3 review sheets (soldier v2 A3), each at most 768 px wide.

Usage (from the repository root):
  python3 -I tools/character/soldier_a3/render_a3.py [--work DIR] [--clips PATH] [--tag TAG] [--refs DIR] [--mesh-do PATH]

--work    the folder with armed.gmesh (the rifle) and pistol_armed.gmesh
          (default ./genos-debug/soldier/a3/render; tools/character/soldier_a2/render.sh
          --out DIR makes armed.gmesh, and the pistol body is the same with
          assets/meshes/pistol.json)
--clips   the baked clips (default ./genos-debug/soldier/a3/baked/humanoid_baked.clips,
          from the bake test in crates/scene-program/src/mesh_snapshot_gates.rs)
--tag     a name for this round (default r1)
--refs    the reference figure crops (default ./genos-debug/soldier/a3/ref_dl:
          c_low.png from TC 3-22.9 figure 6-5, c_ready.png from figure 6-7)
--mesh-do the mesh_do binary (default target/release/examples/mesh_do)

Sheets, under ./genos-debug/soldier/a3/sheets: carry_<tag> (crouched still,
crouch walk and walk: side, front, front three-quarter), aim_<tag> (the aim,
standing and walking: side, front, two three-quarters), grid_<tag> (the 3 by
3 aim grid), fire_<tag>, reload_<tag>, pistol_<tag> (carry, aim and reload),
and overlay_<tag> (the carry on figure 6-5 and the aim on
figure 6-7, at the same scale). It prints each sheet's absolute path.
"""
import argparse
import json
import os
import subprocess

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
VIEWS = os.path.join(HERE, "..", "soldier_a2", "render_views.py")


def views(body, clips, out, tag, only, times, yaws, mesh_do):
    r = subprocess.run(["python3", "-I", VIEWS, "--body", body, "--clips", clips, "--out", out, "--tag", tag, "--only", only, "--times", times, "--yaws", yaws,
                        "--mesh-do", mesh_do], capture_output=True, text=True, check=True)
    return r.stdout.strip().splitlines()[-1]


def frame(out, tag, clip, share, yaw):
    return os.path.join(out, f"frames_{tag}", f"{clip}_{share}_{yaw}.png")


def grid(cells, cols, path, size=250, title=""):
    rows = (len(cells) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * size, rows * (size + 14) + 14), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    d.text((2, 1), title, fill=(0, 0, 0))
    for i, (png, label) in enumerate(cells):
        x, y = (i % cols) * size, 14 + (i // cols) * (size + 14)
        d.text((x + 2, y + 1), label, fill=(0, 0, 0))
        sheet.paste(Image.open(png).convert("RGB").resize((size, size)), (x, y + 14))
    sheet.thumbnail((768, 2000))
    sheet.save(path)
    return os.path.abspath(path)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--work", default="genos-debug/soldier/a3/render")
    ap.add_argument("--clips", default="genos-debug/soldier/a3/baked/humanoid_baked.clips")
    ap.add_argument("--tag", default="r1")
    ap.add_argument("--refs", default="genos-debug/soldier/a3/ref_dl")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    args = ap.parse_args()
    out = "genos-debug/soldier/a3/sheets"
    rifle, pistol = os.path.join(args.work, "armed.gmesh"), os.path.join(args.work, "pistol_armed.gmesh")
    t = args.tag
    made = []
    made.append(views(rifle, args.clips, out, f"carry_{t}", "carry_crouch_idle,carry_crouch_walk,carry_walk", "0.5", "90,0,40", args.mesh_do))
    made.append(views(rifle, args.clips, out, f"aim_{t}", "idle_to_aim,walk_to_aim", "0.99", "90,0,30,150", args.mesh_do))
    # The grid: 9 one-tick poses (centre, then up and round), seen from the front three-quarter.
    shares = [round(k / 9, 4) for k in range(9)]
    views(rifle, args.clips, out, f"gridf_{t}", "aim_grid", ",".join(str(s) for s in shares), "25", args.mesh_do)
    order = [8, 1, 2, 7, 0, 3, 6, 5, 4]  # up-right, up, up-left / right, centre, left / down-right, down, down-left
    names = ["centre", "up", "up left", "left", "down left", "down", "down right", "right", "up right"]
    made.append(grid([(frame(out, f"gridf_{t}", "aim_grid", shares[k], 25.0), names[k]) for k in order], 3, os.path.join(out, f"grid_{t}.png"), title="aim grid, 45 degree steps (camera 25 degrees left of front)"))
    made.append(views(rifle, args.clips, out, f"fire_{t}", "fire", "0.1,0.2,0.27,0.45", "90", args.mesh_do))
    views(rifle, args.clips, out, f"reloadf_{t}", "reload", "0.03,0.2,0.33,0.45,0.6,0.72,0.86,0.99", "40", args.mesh_do)
    rl = [0.03, 0.2, 0.33, 0.45, 0.6, 0.72, 0.86, 0.99]
    made.append(grid([(frame(out, f"reloadf_{t}", "reload", s, 40.0), f"{s * 2.5:.2f} s") for s in rl], 4, os.path.join(out, f"reload_{t}.png"), size=190, title="reload (2.2 s from 0.08 s), camera 40 degrees left of front"))
    made.append(views(pistol, args.clips, out, f"pistol_{t}", "pistol_carry_walk,pistol_idle_to_aim,pistol_reload", "0.0,0.5,0.99", "90,30", args.mesh_do))
    # Overlays on the TC 3-22.9 figures: rows and columns of the crown, soles and head in the crops.
    views(rifle, args.clips, out, f"ovr_{t}", "carry_walk,idle_to_aim", "0,0.99", "70", args.mesh_do)
    ovl = []
    for clip, share, ref, crown, sole, col, label in [
        ("carry_walk", 0.0, "c_low.png", 154, 584, 170, "carry (walking) on TC 3-22.9 fig 6-5, low ready"),
        ("idle_to_aim", 0.99, "c_ready.png", 114, 516, 198, "aim on TC 3-22.9 fig 6-7, ready"),
    ]:
        o = os.path.join(out, f"overlay_{clip}_{t}.png")
        subprocess.run(["python3", "-I", os.path.join(HERE, "ref_overlay.py"), "--render", frame(out, f"ovr_{t}", clip, share, 70.0), "--ref", os.path.join(args.refs, ref),
                        "--crown", str(crown), "--sole", str(sole), "--head-col", str(col), "--mirror", "--label", label, "--out", o], check=True, capture_output=True)
        ovl.append(o)
    ims = [Image.open(p) for p in ovl]
    sheet = Image.new("RGB", (max(i.width for i in ims), sum(i.height for i in ims)), (255, 255, 255))
    y = 0
    for im in ims:
        sheet.paste(im, (0, y))
        y += im.height
    path = os.path.join(out, f"overlay_{t}.png")
    sheet.save(path)
    made.append(os.path.abspath(path))
    print("\n".join(made))
    json.dump(made, open(os.path.join(out, f"sheets_{t}.json"), "w"))


if __name__ == "__main__":
    main()
