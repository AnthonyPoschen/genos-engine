#!/usr/bin/env python3
"""Tears and exposed hidden faces of one slot combination, per pose and per
part (soldier rig round 5).

surface_check.py judges every part of the document, so the options that are
not worn (the T-shirt and the blouse under the default combat shirt) gave
most of its tear patches. The gate (`genos-character-gate`) judges only the
worn parts but prints one number per combination. This probe judges the
worn parts, as the gate does, and splits the faults by pose and part.

Usage (from the repository root):
  python3 -I tools/character/soldier_rig5/wear_probe.py DOC.gmesh [--wear slot=option ...]
      [--sets normal,production] [--clips genos-debug/soldier/rig5/clips/pose_clips.json]
      [--only POSE,POSE] [--list N] [--out DIR]

armour=none also takes the vest's pouches and the hydration carrier off.
Writes OUT/wear_probe.json (every patch of every pose).
"""
import argparse
import collections
import json
import os
import subprocess
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_s3b"))
import surface_check  # noqa: E402

ON_VEST = ["pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "back"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--wear", nargs="*", default=[])
    ap.add_argument("--sets", default="normal,production")
    ap.add_argument("--clips", default="genos-debug/soldier/rig5/clips/pose_clips.json")
    ap.add_argument("--only", default="")
    ap.add_argument("--list", type=int, default=0)
    ap.add_argument("--out", default="genos-debug/soldier/rig5/wear_probe")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    wear = {}
    for kv in a.wear:
        s, o = kv.split("=")
        wear[s] = o
        if s == "armour" and o == "none":
            wear.update({p: "none" for p in ON_VEST})
    table = json.load(open(a.clips))
    only = set(a.only.split(",")) - {""}
    clips = [c for g in a.sets.split(",") for c in table.get(g, []) if not only or c["name"] in only]
    work = os.path.join(a.out, "wear_probe.gmesh")
    subprocess.run(["cp", a.doc, work], check=True)
    sets = [{"command": "set_active", "slot": s, "option": o} for s, o in wear.items()]
    if sets:
        r = subprocess.run([a.mesh_do, work, json.dumps(sets)], capture_output=True, text=True)
        if r.returncode:
            sys.exit(r.stderr[-2000:])
    mesh = surface_check.mesh_json(a.mesh_do, work, a.out)
    posed, worn = surface_check.pose_positions(a.mesh_do, work, a.out, clips)
    for p in (work, work + ".history.json"):
        if os.path.exists(p):
            os.remove(p)
    # The worn parts: each slot's active option (its parts with their children).
    parts = {p["name"]: p for p in mesh["parts"]}
    kids = collections.defaultdict(list)
    for p in mesh["parts"]:
        kids[p.get("parent")].append(p["name"])

    def under(n):
        out = set(parts[n]["vertices"]) if n in parts else set()
        for k in kids.get(n, []):
            out |= under(k)
        return out
    worn_v = set()
    for slot in mesh["slots"]:
        active = slot.get("active", slot.get("default"))
        for o in slot["options"]:
            if o["name"] == active:
                for p in o.get("parts") or []:
                    worn_v |= under(p)
    # The regions the worn options hide (the worn reply's).
    for slot in mesh["slots"]:
        if slot.get("active", slot.get("default")) is None:
            pass
    s = surface_check.Surface(mesh, worn)
    rows = {s.row[v] for v in worn_v if v in s.row}
    keep = [k for k in s.kit_faces if all(v in rows for v in s.faces[k])]
    s.kit_faces = keep
    edges = set()
    for k in keep:
        c = s.faces[k]
        for x, y in zip(c, c[1:] + c[:1]):
            edges.add((min(x, y), max(x, y)))
    s.edges = np.array(sorted(edges))
    s.rest_len = np.linalg.norm(s.rest[s.edges[:, 0]] - s.rest[s.edges[:, 1]], axis=1)
    s.vert_faces = {}
    for k in keep:
        for v in s.faces[k]:
            s.vert_faces.setdefault(v, []).append(k)
    # Exposed: only regions the worn options hide, covered by worn faces.
    hidden_names = set(worn.get("regions", {}))
    s.regions = [(n, h, fs, tri) for (n, h, fs, tri) in s.regions if n in hidden_names]
    report = {}
    totals = collections.Counter()
    by_part = collections.Counter()
    print(f"worn kit faces {len(keep)}; regions {len(s.regions)}")
    for c in clips:
        P = s.posed_array(posed[c["name"]])
        t = s.tears(P)
        e, eo = s.exposed(P)
        report[c["name"]] = {"tears": t, "exposed": eo}
        vis = [f for f in t["faults"] if f["visible"]]
        for f in vis:
            by_part[f["part"]] += 1
        totals["tears"] += len(vis)
        totals["exposed"] += e
        parts_here = collections.Counter(f["part"] for f in vis)
        print(f"  {c['name']:26s} tears {len(vis):3d} exposed {e:3d}  " + " ".join(f"{k}:{v}" for k, v in parts_here.most_common(5)))
        for f in vis[:a.list]:
            print(f"      {f['part']}: {f['edges']} e {f['flipped']} f {f['area_cm2']} cm2 change {f['change_mm']} mm at {f['centre']}")
        for name, x in sorted(eo.items(), key=lambda kv: -kv[1]["faces"])[:a.list and 3]:
            print(f"      exposed {name}: {x['faces']} near {x['centre']}")
    print(f"total tears {totals['tears']} exposed {totals['exposed']}; worst pose tears {max((sum(f['visible'] for f in r['tears']['faults']) for r in report.values()), default=0)}")
    print("by part: " + ", ".join(f"{k} {v}" for k, v in by_part.most_common(20)))
    json.dump(report, open(os.path.join(a.out, "wear_probe.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
