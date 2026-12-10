"""pairs.py: rebuild the first tries of the revised cages on copies and render
before/after pairs into ../soldier/s2/. Run from genos-debug/s2."""
import json
import os
import shutil
import subprocess

from PIL import Image, ImageDraw

MD = "../../target/release/examples/mesh_do"
KIT = "../../tools/character/soldier_s2/kit.py"
OUT = "../soldier/s2"
os.makedirs(OUT, exist_ok=True)


def run(doc, cmds):
    for k in range(0, len(cmds), 1000):
        subprocess.run([MD, doc, json.dumps(cmds[k:k + 1000])], check=True, capture_output=True)


def views(doc, prefix, views_):
    cmds = [{"command": "render_view", "size": 700, "png": f"{prefix}_{i}.png", **v} for i, v in enumerate(views_)]
    subprocess.run([MD, doc, json.dumps(cmds), "--no-save"], check=True, capture_output=True)
    return [f"{prefix}_{i}.png" for i in range(len(views_))]


def pair(before, after, out, la, lb):
    ims_a = [Image.open(f).convert("RGB").resize((450, 450)) for f in before]
    ims_b = [Image.open(f).convert("RGB").resize((450, 450)) for f in after]
    w = 450 * len(ims_a)
    W = Image.new("RGB", (w, 900))
    for i, im in enumerate(ims_a):
        W.paste(im, (i * 450, 0))
    for i, im in enumerate(ims_b):
        W.paste(im, (i * 450, 450))
    d = ImageDraw.Draw(W)
    d.text((10, 10), la, fill=(255, 80, 80))
    d.text((10, 460), lb, fill=(80, 255, 80))
    W.save(os.path.join(OUT, out))


def builder(part, doc):
    subprocess.run(["python3", "-I", KIT, part, doc, "tmp_steps.work"], check=True, capture_output=True)
    return json.load(open("tmp_steps.work"))


# coat: a narrow push falloff (0.02 m) left bumps over the clavicle ridge
shutil.copy("snaps/006_03_coat_fix_body_1_c0.snap", "b_coat.json")
subprocess.run(["python3", "-I", "../../tools/character/layer_gaps.py", "b_coat.json", "body", "coat", "--min", "0.012", "--radius", "0.02", "--fix", "tmp_fix.work"], check=True, capture_output=True)
run("b_coat.json", json.load(open("tmp_fix.work")))
cv = [{"yaw": 0, "center": [0, 1.3, 0.05], "extent": 0.3}, {"yaw": 35, "center": [0, 1.3, 0.05], "extent": 0.3}]
pair(views("b_coat.json", "pb_coat", cv), views("dressed.json", "pa_coat", [dict(v, part="coat") for v in cv]),
     "pair_coat.png", "BEFORE: push falloff 0.02 m, bumps over the clavicle ridge", "AFTER: offset 20 mm, falloff 0.09 m (coat alone)")

# helmet: an offset shell of the scalp faces against the parametric dome
shutil.copy("snaps/018_06_helmet_c0.snap", "b_helm.json")
run("b_helm.json", builder("helmet", "b_helm.json"))
hv = [{"yaw": 0, "center": [0, 1.66, 0.06], "extent": 0.15}, {"yaw": 35, "center": [0, 1.66, 0.06], "extent": 0.15}, {"yaw": 90, "center": [0, 1.66, 0.04], "extent": 0.15}]
pair(views("b_helm.json", "pb_helm", hv), views("dressed.json", "pa_helm", hv),
     "pair_helmet.png", "BEFORE: offset shell of the head faces (jagged rim, follows the skull)", "AFTER: quad-sphere dome, high-cut rim, chin strap, shroud, rails")

# eyewear: an offset shell of the eye-region faces against the wrapped lens
shutil.copy("snaps/028_07_eyewear_c0.snap", "b_eye.json")
run("b_eye.json", builder("eyewear", "b_eye.json"))
ev = [{"yaw": 0, "center": [0, 1.67, 0.1], "extent": 0.1}, {"yaw": 50, "center": [0, 1.67, 0.1], "extent": 0.1}]
pair(views("b_eye.json", "pb_eye", ev), views("dressed.json", "pa_eye", ev),
     "pair_eyewear.png", "BEFORE: offset shell of the eye faces (a mask into the eye insets)", "AFTER: wrapped lens, nose cut-out, temple arms")
for f in os.listdir("."):
    if f.startswith(("b_coat", "b_helm", "b_eye", "tmp_")):
        os.remove(f)
print("pairs written")
