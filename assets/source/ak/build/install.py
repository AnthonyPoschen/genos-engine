"""install.py ROOT WORK [NAME...]: copy the built AK meshes and their maps
from WORK (bake_all.py's folder) into assets/meshes/ (the body at
ak_rifle.json, the attachments in ak/), with the keys in keys.json, give the
body its slot table, and rig it from assets/weapons/ak_rifle.weapon. The
maps sit beside each mesh: <stem>_albedo/_normal/_orm/_tint_mask.png, the
finish layers <stem>_albedo_clean/_orm_clean/_finish.png and the legend
<stem>_materials.json."""
import json
import os
import subprocess
import sys

from PIL import Image

root, work = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
only = set(sys.argv[3:])
here = os.path.dirname(os.path.abspath(__file__))
mesh_do = os.path.join(root, "target/release/examples/mesh_do")
keys = json.load(open(os.path.join(here, "keys.json")))
items = [("ak/built", "ak_rifle", "assets/meshes/ak_rifle.json")]
items += [("att/built/" + p.split("/")[-1][:-5], p.split("/")[-1][:-5], p) for p in keys if p.startswith("assets/meshes/ak/")]
for src, name, dest in items:
    if only and name not in only:
        continue
    built = os.path.join(work, src, name + ".json")
    if not os.path.exists(built):
        print("missing", built)
        continue
    out = os.path.join(root, dest)
    stem = os.path.splitext(out)[0]
    os.makedirs(os.path.dirname(out), exist_ok=True)
    doc = json.load(open(built))
    doc["key"] = keys[dest]["key"]
    with open(out, "w") as f:
        json.dump(doc, f, separators=(",", ":"))
    for kind in ("albedo", "normal", "orm", "tint_mask", "albedo_clean", "orm_clean", "finish"):
        Image.open(os.path.join(work, src, "%s_%s.png" % (name, kind))).save("%s_%s.png" % (stem, kind), optimize=True)
    legend = open(os.path.join(work, src, name + "_materials.json")).read().replace(root + "/", "")
    open(stem + "_materials.json", "w").write(legend)
    # The colour and ORM maps are the .weapon's default finish composed from
    # the layers (what the viewer draws for that finish), so a new default
    # needs no new bake.
    fin = json.load(open(os.path.join(root, "assets/weapons/ak_rifle.weapon")))["finish"]
    subprocess.run([os.path.join(root, "target/release/examples/finish_compose"), stem, str(fin["wear"]), str(fin["dirt"]), "--out", stem], check=True, stdout=subprocess.DEVNULL)
    for kind in ("albedo", "orm"):
        Image.open("%s_%s.png" % (stem, kind)).save("%s_%s.png" % (stem, kind), optimize=True)
    print("installed", dest)

body = os.path.join(root, "assets/meshes/ak_rifle.json")
slots = [{"command": "set_slot", "name": s["name"], "order": s["order"], "optional": s["optional"], "default": s["default"],
          "options": [{"name": o["name"], "mesh": o["mesh"]} for o in s["options"]]} for s in keys["assets/meshes/ak_rifle.json"]["slots"]]
subprocess.run([mesh_do, body, json.dumps(slots)], check=True, stdout=subprocess.DEVNULL)
assert json.load(open(body))["key"] == keys["assets/meshes/ak_rifle.json"]["key"]
print("slots set on the body")
subprocess.run([sys.executable, os.path.join(root, "assets/source/m4/build/rig.py"), os.path.join(root, "assets/weapons/ak_rifle.weapon"), body], check=True)
