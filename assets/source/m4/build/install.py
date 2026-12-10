"""install.py REPO_ROOT [NAME...]: copy the built weapon meshes and their maps into
assets/meshes/ at the old paths, with the old keys, and give the rifle its
slot table. The maps sit beside each mesh as <stem>_albedo/_normal/_orm/
_tint_mask.png (recompressed losslessly) and <stem>_materials.json, where the
mesh viewer finds them by name.

Sources: m4/built (the rifle), att/built/<name> (attachments), pistol/built.
"""
import json
import os
import subprocess
import sys

from PIL import Image

root = os.path.abspath(sys.argv[1])
here = os.path.dirname(os.path.abspath(__file__))
work = os.getcwd()
mesh_do = os.path.join(root, "target/release/examples/mesh_do")
old = json.load(open(os.path.join(here, "keys.json")))

ATT = ["optic_acog", "optic_red_dot", "optic_holographic", "optic_iron", "muzzle_flash_hider", "muzzle_suppressor",
       "foregrip_vertical", "foregrip_angled", "rail_laser", "rail_flashlight", "sight_front", "mag_stanag_30", "mag_pmag_40"]
items = [("m4/built", "m4_rifle", "assets/meshes/m4_rifle.json"), ("pistol/built", "pistol", "assets/meshes/pistol.json")]
items += [("att/built/%s" % a, a, "assets/meshes/m4/%s.json" % a) for a in ATT]

CLIP_SETS = {}
only = set(sys.argv[2:])
if only:
    items = [i for i in items if i[1] in only]


def key_of(path):
    return old[path]["key"]  # a new attachment gets its key in keys.json before its first install


for src, name, dest in items:
    built = os.path.join(work, src, name + ".json")
    if not os.path.exists(built):
        print("missing", built)
        continue
    out = os.path.join(root, dest)
    stem = os.path.splitext(out)[0]
    os.makedirs(os.path.dirname(out), exist_ok=True)
    doc = json.load(open(built))
    doc["key"] = key_of(dest)
    # Keep what other streams set on the installed document: its links and
    # each slot option's clip sets (the build does not make them).
    if os.path.exists(out) and not open(out).read(40).startswith("version https://git-lfs"):
        kept = json.load(open(out))
        for k in ("skeleton", "anim", "clip_sets", "actions"):
            doc[k] = kept.get(k, doc.get(k))
        CLIP_SETS[dest] = {(sl["name"], o["name"]): o.get("clip_sets", []) for sl in kept["mesh"].get("slots", []) for o in sl.get("options", [])}
    with open(out, "w") as f:
        json.dump(doc, f, separators=(",", ":"))
    for kind in ("albedo", "normal", "orm", "tint_mask"):
        Image.open(os.path.join(work, src, "%s_%s.png" % (name, kind))).save("%s_%s.png" % (stem, kind), optimize=True)
    # The legend names each recipe from the repository root, not this machine's path.
    legend = open(os.path.join(work, src, name + "_materials.json")).read().replace(root + "/", "")
    open(stem + "_materials.json", "w").write(legend)
    print("installed", dest)

# The rifle's slots: the old slot set, names, order and defaults.
kept_sets = CLIP_SETS.get("assets/meshes/m4_rifle.json", {})
slots = []
for s in old["assets/meshes/m4_rifle.json"]["slots"]:
    slots.append({"command": "set_slot", "name": s["name"], "order": s["order"], "optional": s["optional"], "default": s["default"],
                  "options": [dict({"name": o["name"], "mesh": {"path": o["mesh"]["path"], "key": o["mesh"]["key"]}},
                                   **({"clip_sets": kept_sets[(s["name"], o["name"])]} if kept_sets.get((s["name"], o["name"])) else {})) for o in s["options"]]})
rifle = os.path.join(root, "assets/meshes/m4_rifle.json")
subprocess.run([mesh_do, rifle, json.dumps(slots)], check=True, stdout=subprocess.DEVNULL)
# A save through mesh_do keeps the key in the file; check it.
assert json.load(open(rifle))["key"] == key_of("assets/meshes/m4_rifle.json")
print("slots set on the rifle")

# The weapon rigs: role bones, parts bound to them, and the mechanism sockets
# (rig.py, from assets/weapons/<name>.weapon).
for src, name, dest in items:
    weapon = os.path.join(root, "assets/weapons/%s.weapon" % name)
    if os.path.exists(weapon) and os.path.exists(os.path.join(root, dest)):
        subprocess.run([sys.executable, os.path.join(here, "rig.py"), weapon, os.path.join(root, dest)], check=True)
