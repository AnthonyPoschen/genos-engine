"""install.py REPO_ROOT [NAME...]: copy the built weapon meshes and their maps into
assets/meshes/ at the old paths, with the old keys, and give the rifle its
slot table. The maps sit beside each mesh as <stem>_albedo/_normal/_orm/
_tint_mask.png (recompressed losslessly) and <stem>_materials.json, where the
mesh viewer finds them by name.

Sources: m4/built (the rifle), att/built/<name> (attachments), pistol/built.
"""
import json
import math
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
       "foregrip_vertical", "foregrip_angled", "rail_laser", "rail_laser_compact", "rail_flashlight", "sight_front", "mag_stanag_30", "mag_pmag_40",
       "optic_mini_reflex"]
items = [("m4/built", "m4_rifle", "assets/meshes/m4_rifle.json"), ("pistol/built", "pistol", "assets/meshes/pistol.json")]
items += [("att/built/%s" % a, a, "assets/meshes/m4/%s.json" % a) for a in ATT]
# Mounts that hold a sight in their own slot: one build, one document per
# sight it holds (the slot's default). The 45 degree offset mount holds the
# mini reflex or the red dot; the riser holds the mini reflex on the top rail.
NESTED = {"assets/meshes/m4/offset_mount_reflex.json": ("offset_mount", "offset_optic", "mini_reflex", ["mini_reflex", "red_dot"]),
          "assets/meshes/m4/offset_mount_red_dot.json": ("offset_mount", "offset_optic", "red_dot", ["mini_reflex", "red_dot"]),
          "assets/meshes/m4/riser_mini_reflex.json": ("riser_mount", "riser_optic", "mini_reflex", ["mini_reflex"])}
items += [("att/built/%s" % v[0], v[0], dest) for dest, v in NESTED.items()]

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

# The rifle's slots: the old slot set, names, order and defaults. Each
# option's clip sets come from keys.json (the foregrip's hand pose), then
# any other set the installed rifle holds. A run with `only` that does not
# rebuild the rifle still sets its slots, so keys.json is the source.
rifle = os.path.join(root, "assets/meshes/m4_rifle.json")
kept_sets = CLIP_SETS.get("assets/meshes/m4_rifle.json")
if kept_sets is None and os.path.exists(rifle) and not open(rifle).read(40).startswith("version https://git-lfs"):
    kept_sets = {(sl["name"], o["name"]): o.get("clip_sets", []) for sl in json.load(open(rifle))["mesh"].get("slots", []) for o in sl.get("options", [])}


def option_sets(slot, option):
    sets = list(option.get("clip_sets", []))
    paths = {r["path"] for r in sets}
    return sets + [r for r in (kept_sets or {}).get((slot, option["name"]), []) if r["path"] not in paths]


slots = []
for s in old["assets/meshes/m4_rifle.json"]["slots"]:
    slots.append({"command": "set_slot", "name": s["name"], "order": s["order"], "optional": s["optional"], "default": s["default"],
                  "options": [{"name": o["name"], "mesh": {"path": o["mesh"]["path"], "key": o["mesh"]["key"]}, "clip_sets": option_sets(s["name"], o)}
                              for o in s["options"]]})
subprocess.run([mesh_do, rifle, json.dumps(slots)], check=True, stdout=subprocess.DEVNULL)
# A save through mesh_do keeps the key in the file; check it.
assert json.load(open(rifle))["key"] == key_of("assets/meshes/m4_rifle.json")
print("slots set on the rifle")

# Each sight's line: the socket sight_line at the point its aim line runs
# through (+z, parallel to the bore), in the sight's frame. The animator
# puts the eye on that line behind it (the .weapon `sights`).
SIGHT_LINE = {"optic_acog": [0, 0.034, -0.0752], "optic_red_dot": [0, 0.029, -0.0432], "optic_holographic": [0, 0.0425, -0.042],
              "optic_iron": [0, 0.034, -0.102], "optic_mini_reflex": [0, 0.0228, 0.008]}
SIGHT_DOC = {"mini_reflex": "optic_mini_reflex", "red_dot": "optic_red_dot"}
for name, at in SIGHT_LINE.items():
    doc = os.path.join(root, "assets/meshes/m4/%s.json" % name)
    if os.path.exists(doc) and not open(doc).read(40).startswith("version https://git-lfs"):
        subprocess.run([mesh_do, doc, json.dumps([{"command": "set_socket", "name": "sight_line", "position": at}])], check=True, stdout=subprocess.DEVNULL)
        assert json.load(open(doc))["key"] == key_of("assets/meshes/m4/%s.json" % name)
for dest, (_, slot, held, choices) in NESTED.items():
    doc = os.path.join(root, dest)
    if not os.path.exists(doc) or open(doc).read(40).startswith("version https://git-lfs"):
        continue
    d = json.load(open(doc))
    sock = next(x for x in d["sockets"] if x["name"] == slot)
    px, py, pz = sock["position"]
    rz = math.radians(sock.get("rotation", [0, 0, 0])[2])
    ax, ay, az = SIGHT_LINE[SIGHT_DOC[held]]
    line = [round(px + ax * math.cos(rz) - ay * math.sin(rz), 6), round(py + ax * math.sin(rz) + ay * math.cos(rz), 6), round(pz + az, 6)]
    options = [{"name": o, "mesh": {"path": "assets/meshes/m4/%s.json" % SIGHT_DOC[o], "key": key_of("assets/meshes/m4/%s.json" % SIGHT_DOC[o])}} for o in choices]
    line_socket = {"command": "set_socket", "name": "sight_line", "position": line}
    if "rotation" in sock:
        line_socket["rotation"] = sock["rotation"]
    cmds = [{"command": "set_slot", "name": slot, "order": 1, "optional": False, "default": held, "options": options}, line_socket]
    subprocess.run([mesh_do, doc, json.dumps(cmds)], check=True, stdout=subprocess.DEVNULL)
    assert json.load(open(doc))["key"] == key_of(dest)
    print("mount", dest, "holds", held)

# The weapon rigs: role bones, parts bound to them, and the mechanism sockets
# (rig.py, from assets/weapons/<name>.weapon).
for src, name, dest in items:
    weapon = os.path.join(root, "assets/weapons/%s.weapon" % name)
    if os.path.exists(weapon) and os.path.exists(os.path.join(root, dest)):
        subprocess.run([sys.executable, os.path.join(here, "rig.py"), weapon, os.path.join(root, dest)], check=True)
