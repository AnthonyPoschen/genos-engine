"""Link the dressed soldier (assets/source/soldier/dressed_cage.gmesh) to the production animator,
clip sets, weapon slot and worn shoulder pockets (A3 handoff item 7).

python3 -I tools/character/soldier_a3/link_dressed.py MESH_DO DOC OUT_CMDS.json
then: MESH_DO DOC OUT_CMDS.json"""
import json, subprocess, sys
mesh_do, doc, out = sys.argv[1:4]


def ref(path):
    return {"path": path, "key": json.load(open(path))["key"]}


def run(path, cmd):
    r = subprocess.run([mesh_do, path, cmd, "--no-save", "--full"], capture_output=True, text=True, check=True)
    return json.loads(r.stdout)


def doc_key(path):
    return {"path": path, "key": run(path, '{"command":"links"}')["key"]}


slots = run(doc, '{"command":"slots"}')
POCKET_R = (-0.15, 1.40, 0.14)


def pocket(inboard, up, fwd):
    return [round(POCKET_R[0] + inboard, 5), round(POCKET_R[1] + up, 5), round(POCKET_R[2] + fwd, 5)]


A = "assets/anims/"
cmds = [{"command": "set_socket", "name": "shoulder_pocket_r", "bone": "clavicle_r", "position": pocket(0, 0.015, 0)}]
wear = {("top", "ocp_coat"): ("humanoid_coat.clips", pocket(0.03, 0.035, 0.035)),
        ("armour", "msv"): ("humanoid_carrier.clips", pocket(0.04, 0.045, 0.05))}
for s in slots:
    if not any((s["name"], o["name"]) in wear for o in s["options"]):
        continue
    for o in s["options"]:
        if (s["name"], o["name"]) in wear:
            clips, at = wear[(s["name"], o["name"])]
            o["clip_sets"] = [ref(A + clips)]
            o["sockets"] = [{"name": "shoulder_pocket_r", "bone": "clavicle_r", "position": at}]
    cmds.append({"command": "set_slot", **s})
cmds.append({"command": "set_slot", "name": "weapon", "order": 14, "optional": False, "default": "m4_rifle", "options": [
    {"name": "m4_rifle", "mesh": doc_key("assets/meshes/m4_rifle.json"), "clip_sets": [ref(A + "humanoid_m4.clips")]},
    {"name": "pistol", "mesh": doc_key("assets/meshes/pistol.json"), "clip_sets": [ref(A + "humanoid_pistol.clips")]}]})
cmds.append({"command": "set_anim", "anim": ref(A + "humanoid.anim")})
cmds.append({"command": "set_clip_sets", "clip_sets": [ref(A + f"humanoid_{n}.clips") for n in ("hands", "locomotion", "combat", "aim", "directional")]})
json.dump(cmds, open(out, "w"), indent=1)
print(len(cmds), "commands ->", out)
