"""bake_all.py ROOT WORK [NAME...]: build and bake the AK body and its
attachments into WORK (genos-debug/...), with the finish layers, the baked
maps at the .weapon's default finish (every material that wears takes its
`wear`, every one that gets dirty its `dirt`), the body at 4096 with 15 mm
AO rays, the attachments at 2048 (1024 for the small ones). One heavy run
at a time: the m4 bake.sh holds the shared lock."""
import json
import os
import subprocess
import sys

root, work = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
only = set(sys.argv[3:])
here = os.path.dirname(os.path.abspath(__file__))
bake = os.path.join(root, "assets/source/m4/build/bake.sh")
finish = json.load(open(os.path.join(root, "assets/weapons/ak_rifle.weapon")))["finish"]
ATT = ["stock_laminated", "stock_plain", "stock_underfolder", "handguard_laminated", "handguard_plain", "rear_sight",
       "mag_steel_30", "mag_bakelite_30", "mag_rpk_40", "muzzle_brake", "muzzle_thread_protector", "optic_pso1"]
SMALL = {"rear_sight": 1024, "muzzle_brake": 1024, "muzzle_thread_protector": 1024}
os.makedirs(work, exist_ok=True)


def params(cmds_path):
    used = {c["material"] for c in json.load(open(cmds_path)) if c.get("command") == "set_part_material" and isinstance(c.get("material"), str)}
    out = []
    for mat in sorted(used):
        rec = json.load(open(os.path.join(root, "assets/materials", mat + ".recipe")))
        d = {p["name"]: p.get("default") for p in rec.get("params", [])}
        if (d.get("wear", 0.25) or 0) > 0:
            out.append("--param %s.wear=%s" % (mat, finish["wear"]))
        if (d.get("dirt", 0.25) or 0) > 0:
            out.append("--param %s.dirt=%s" % (mat, finish["dirt"]))
    return " ".join(out)


jobs = [("ak_rifle", "ak_body.py", [], 4096, "ak/built", "--ao-radius 0.015")]
jobs += [(a, "ak_attach.py", [a], SMALL.get(a, 2048), "att/built/" + a, "") for a in ATT]
for name, script, args, size, out, extra in jobs:
    if only and name not in only:
        continue
    hi, lo = os.path.join(work, name + "_hi.json"), os.path.join(work, name + "_lo.json")
    for lod, path in (("hi", hi), ("lo", lo)):
        subprocess.run([sys.executable, os.path.join(here, script)] + args + [lod, path], check=True, stdout=subprocess.DEVNULL)
    arg = " ".join(x for x in (extra, "--finish-layers", params(hi)) if x)
    r = subprocess.run(["bash", bake, name, hi, lo, str(size), "3", out, "10" if size == 4096 else "8", arg], cwd=work, capture_output=True, text=True)
    lines = [ln for ln in (r.stdout + r.stderr).splitlines() if ln and not ln.startswith('{"vert')]
    print(name, "OK" if r.returncode == 0 else "FAILED", " | ".join(x[:160] for x in lines[-3:]), flush=True)
print("AK_BAKED")
