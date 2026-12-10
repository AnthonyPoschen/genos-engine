#!/usr/bin/env python3
"""Render views of the soldier in slot combinations and poses into one
labelled contact sheet (at most 768 px wide).

Usage (from the repository root):
  python3 -I tools/character/soldier_tops/sheet.py DOC.gmesh SHEET.png VIEW [VIEW ...]
      [--clips genos-debug/soldier/tops/posed/pose_clips.json] [--cols 4] [--tile 192]

VIEW is LABEL|WEAR|POSE|YAW|CX,CY,CZ|EXTENT[|PITCH]. WEAR is slot=option pairs
joined by '+' (armour=none also takes the vest's pouches and the hydration
carrier off; - for the defaults). POSE is rest or a pose clip name
(posed_check.py --clips-only writes them; production keys as NAME@KEY).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys

from PIL import Image, ImageDraw

ON_VEST = ["pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "back"]
DEFAULTS = {"top": "combat_shirt", "armour": "msv", **{p: None for p in ON_VEST}}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("sheet")
    ap.add_argument("views", nargs="+")
    ap.add_argument("--clips", default="genos-debug/soldier/tops/posed/pose_clips.json")
    ap.add_argument("--cols", type=int, default=4)
    ap.add_argument("--tile", type=int, default=192)
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--groups", default="", help="parts to colour (comma list); each becomes a vertex group drawn over the clay")
    a = ap.parse_args()
    clips = json.load(open(a.clips))
    cmds = clips["normal"] + clips["extreme"] + clips.get("production", [])
    out = subprocess.run([a.mesh_do, a.doc, '[{"command":"slots"}]', "--no-save", "--full"], capture_output=True, text=True).stdout
    doc_slots = json.JSONDecoder().raw_decode(out)[0]["replies"][0]
    default = {s["name"]: s.get("default") or "none" for s in doc_slots}
    base = os.path.splitext(a.sheet)[0]
    tiles = []
    for n, v in enumerate(a.views):
        f = v.split("|")
        label, wear, pose, yaw, centre, extent = f[:6]
        pitch = float(f[6]) if len(f) > 6 else 8.0
        choice = dict(default)
        if wear != "-":
            for kv in wear.split("+"):
                s, o = kv.split("=")
                choice[s] = o
                if s == "armour" and o == "none":
                    for p in ON_VEST:
                        choice[p] = "none"
        for s, o in choice.items():
            cmds.append({"command": "set_active", "slot": s, "option": o})
        png = f"{base}_{n:02d}.png"
        c = {"command": "render_view", "size": a.tile * 2, **({"groups": a.groups.split(",")} if a.groups else {}), "yaw": float(yaw), "pitch": pitch, "center": [float(x) for x in centre.split(",")], "extent": float(extent), "png": png, "worn": True}
        if pose != "rest":
            c["clip"], c["time"] = pose, 0
        cmds.append(c)
        tiles.append((label, png))
    work = base + "_work.gmesh"
    shutil.copyfile(a.doc, work)
    if a.groups:
        js = base + "_work.json"
        subprocess.run([a.mesh_do, work, json.dumps({"command": "save", "path": js}), "--no-save"], capture_output=True, check=True)
        os.remove(work)
        doc = json.load(open(js))
        parts = {p["name"]: p for p in doc["mesh"]["parts"]}
        kids = {}
        for p in doc["mesh"]["parts"]:
            kids.setdefault(p.get("parent"), []).append(p["name"])

        def under(n):
            out = set(parts[n]["vertices"])
            for k in kids.get(n, []):
                out |= under(k)
            return out
        names = a.groups.split(",")
        doc["mesh"]["groups"]["list"] = [g for g in doc["mesh"]["groups"]["list"] if g[0] not in names]
        doc["mesh"]["groups"]["list"] += [[n, [[v, 1] for v in sorted(under(n))], None] for n in names if n in parts]
        json.dump(doc, open(js, "w"))
        work = js
    path = base + "_commands.json"
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([a.mesh_do, work, path, "--no-save"], capture_output=True, text=True)
    os.remove(work)
    os.remove(path)
    if r.returncode != 0:
        print(r.stderr[-2000:], r.stdout[-2000:])
        sys.exit(2)
    t = a.tile
    rows = (len(tiles) + a.cols - 1) // a.cols
    sheet = Image.new("RGB", (t * a.cols, rows * (t + 14)), "white")
    draw = ImageDraw.Draw(sheet)
    for n, (label, png) in enumerate(tiles):
        im = Image.open(png).convert("RGB")
        im.thumbnail((t, t))
        x, y = (n % a.cols) * t, (n // a.cols) * (t + 14)
        sheet.paste(im, (x + (t - im.width) // 2, y + 14))
        draw.text((x + 3, y + 1), label, fill="black")
        os.remove(png)
    sheet.save(a.sheet)
    print(f"sheet {sheet.width}x{sheet.height}: {os.path.abspath(a.sheet)}")


if __name__ == "__main__":
    main()
