"""contact_pairs.py BEFORE.json AFTER.json OUTDIR TAG: before/after pairs of every
mounted item at grazing angles, labelled with the contact gate's numbers.
Run from genos-debug/s2. Writes OUTDIR/<TAG>_<view>.png."""
import json
import os
import subprocess
import sys

from PIL import Image, ImageDraw

MD = "../../target/release/examples/mesh_do"
GATE = "../../tools/character/soldier_s2/contact.py"

# view name: (render_view fields, items whose numbers go on the label)
VIEWS = {
    "front_pouches": ({"yaw": 80, "pitch": 35, "center": [0.0, 1.2, 0.2], "extent": 0.15}, ["pouch_front_c", "pouch_admin", "strap_pouch_front_c"]),
    "front_pouches_low": ({"yaw": 25, "pitch": -25, "center": [0.0, 1.13, 0.22], "extent": 0.1}, ["pouch_front_l", "strap_pouch_front_l"]),
    "side_l": ({"yaw": 0, "pitch": 0, "center": [0.25, 1.15, 0.02], "extent": 0.12}, ["pouch_side_l", "strap_pouch_side_l"]),
    "side_r": ({"yaw": 0, "pitch": 0, "center": [-0.25, 1.15, 0.02], "extent": 0.12}, ["pouch_side_r", "strap_pouch_side_r"]),
    "back": ({"yaw": 90, "pitch": 10, "center": [0.0, 1.25, -0.17], "extent": 0.16}, ["back", "strap_back"]),
    "dump": ({"yaw": 150, "pitch": 10, "center": [0.09, 1.01, -0.13], "extent": 0.1}, ["pouch_dump", "strap_pouch_dump"]),
    "holster": ({"yaw": -10, "pitch": 0, "center": [-0.21, 0.82, 0.03], "extent": 0.16}, ["holster", "strap_holster"]),
    "holster_side": ({"yaw": -95, "pitch": 5, "center": [-0.2, 0.88, 0.02], "extent": 0.2}, ["holster", "strap_holster"]),
    "helmet_side": ({"yaw": 90, "pitch": 0, "center": [0.0, 1.70, 0.03], "extent": 0.15}, ["rail_l", "counterweight"]),
    "helmet_back": ({"yaw": 160, "pitch": 30, "center": [0.0, 1.72, 0.0], "extent": 0.14}, ["counterweight", "rail_r"]),
    "helmet_front": ({"yaw": 0, "pitch": 10, "center": [0.0, 1.70, 0.1], "extent": 0.12}, ["nvg_shroud"]),
    "nvg_graze": ({"yaw": 85, "pitch": 20, "center": [0.0, 1.74, 0.12], "extent": 0.07}, ["nvg_shroud"]),
    "eyewear_low": ({"yaw": 20, "pitch": -15, "center": [0.0, 1.665, 0.12], "extent": 0.09}, ["eyewear_lens"]),
    "eyewear_side": ({"yaw": 90, "pitch": 0, "center": [0.0, 1.67, 0.07], "extent": 0.1, "hide_slots": ["helmet"]}, ["temple_l"]),
    "eyewear_top": ({"yaw": 0, "pitch": 85, "center": [0.0, 1.68, 0.08], "extent": 0.11, "hide_slots": ["helmet"]}, ["eyewear_lens", "temple_l", "temple_r"]),
    "eyewear_back": ({"yaw": 135, "pitch": 10, "center": [0.07, 1.68, 0.02], "extent": 0.07, "hide_slots": ["helmet"]}, ["temple_l"]),
}


def gate(doc):
    out = doc + ".contact.json"
    subprocess.run(["python3", "-I", GATE, doc, "--json", out], capture_output=True)
    return {r["item"]: r for r in json.load(open(out))}


def label(rows, items):
    parts = []
    for i in items:
        r = rows.get(i)
        if not r or r.get("missing"):
            parts.append(f"{i}: none")
        elif not r.get("facing"):
            parts.append(f"{i}: FAIL no mounting face")
        else:
            parts.append(f"{i}: {'ok' if r['pass'] else 'FAIL'} {r['share'] * 100:.0f}% <=2mm, max {r['max_mm']:.1f} mm")
    return "  |  ".join(parts)


def render(doc, prefix):
    cmds = []
    for name, (v, _) in VIEWS.items():
        cmds.append({"command": "render_view", "size": 384, "png": f"{prefix}_{name}.png", **v})
    r = subprocess.run([MD, doc, json.dumps(cmds), "--no-save"], capture_output=True, text=True)
    if r.returncode:
        # a document without slots cannot hide one: render those views whole
        for c in cmds:
            c.pop("hide_slots", None)
        subprocess.run([MD, doc, json.dumps(cmds), "--no-save"], check=True, capture_output=True)


def main():
    before, after, outdir, tag = sys.argv[1:5]
    os.makedirs(outdir, exist_ok=True)
    rb, ra = gate(before), gate(after)
    render(before, "pb")
    render(after, "pa")
    for name, (_, items) in VIEWS.items():
        a = Image.open(f"pb_{name}.png").convert("RGB").resize((384, 384))
        b = Image.open(f"pa_{name}.png").convert("RGB").resize((384, 384))
        w = Image.new("RGB", (768, 444))
        w.paste(a, (0, 60))
        w.paste(b, (384, 60))
        d = ImageDraw.Draw(w)
        d.text((8, 6), "BEFORE: " + label(rb, items), fill=(255, 110, 110))
        d.text((8, 30), "AFTER:  " + label(ra, items), fill=(120, 255, 120))
        w.save(os.path.join(outdir, f"{tag}_{name}.png"))
    # one sheet per decision: four pairs stacked, 768 px wide
    sheets = {"kit": ["front_pouches_low", "side_l", "back", "holster_side"],
              "straps": ["front_pouches", "side_r", "dump", "holster"],
              "helmet": ["helmet_side", "helmet_back", "helmet_front", "nvg_graze"],
              "eyewear": ["eyewear_low", "eyewear_side", "eyewear_top", "eyewear_back"]}
    for sheet, names in sheets.items():
        s = Image.new("RGB", (768, 444 * len(names)))
        for k, name in enumerate(names):
            s.paste(Image.open(os.path.join(outdir, f"{tag}_{name}.png")), (0, 444 * k))
        s.save(os.path.join(outdir, f"{tag}_sheet_{sheet}.png"))
    print(f"{len(VIEWS)} pairs and {len(sheets)} sheets in {outdir}")


if __name__ == "__main__":
    main()
