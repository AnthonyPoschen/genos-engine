#!/usr/bin/env python3
"""Soldier tops, step 2: fit the gear to each top option.

Usage (from the repository root, after tops.py):
  python3 -I tools/character/soldier_tops/fit.py TOPS.gmesh OUT.gmesh [--work DIR]

1. The carrier (armour, its plates rigid, the pouches and the hydration
   carrier rigid on it) and the belt (the dump pouch rigid) are fitted to the
   thickest default top, combat_shirt (`fit_to_layer`), and that fit becomes
   their rest.
2. Fit shapes for the other tops: <gear>_fit_tshirt, <gear>_fit_blouse, and
   <gear>_fit_bare for top none (the top slot's `none`).
3. Cloth under kit is hidden per top (one garment and one slot per region):
   <top>_under_armour, _back, _belt, _pouch_dump, and body_under_armour (the
   torso skin under the carrier when no top is worn). Each region is the
   cloth whose normal ray meets the kit within 5 cm, in that top's fit, less
   one ring at its edge, less any face whose ray misses.
4. Kit sockets go onto the surface of their gear (`set_socket` surface near):
   the pouches, the hydration carrier and mag_pouch_l on the carrier,
   pouch_dump on the belt, and shoulder_pocket_r on the body, on each top
   and on the carrier.
Prints the fit replies and a short summary.
"""
import argparse
import json
import os
import subprocess
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from geom import Doc, Surface, load, save  # noqa: E402
from tops import adjacency, newell  # noqa: E402

MESH_DO = "target/release/examples/mesh_do"
TOPS = ["tshirt", "combat_shirt", "blouse"]
ON_CARRIER = ["pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "back"]
GEAR = {
    # The plate panels (plate and the carrier cloth round it) move whole, and
    # the pouches on them follow them (rigid parts are placed in order).
    "armour": {"parts": ["armour", *ON_CARRIER], "under": [*TOPS, "belt", "trousers", "body"], "rigid": ["carrier_front", "carrier_back", "front_mags", *ON_CARRIER[3:]]},
    "belt": {"parts": ["belt", "pouch_dump"], "under": [*TOPS, "trousers", "body"], "rigid": ["pouch_dump"]},
}
GAP = 0.003
PANEL = 0.02  # carrier cloth this close to a plate belongs to its plate panel
REACH = 0.05
# kit slot -> its option, the parts that cover the cloth under it
KIT = {"armour": ("msv", ["armour"]), "back": ("hydration_carrier", ["back"]), "belt": ("rigger_belt", ["belt"]), "pouch_dump": ("dump_pouch", ["pouch_dump"])}
# socket -> the part it rides on
SOCKET_PART = {**{p: "armour" for p in ON_CARRIER}, "mag_pouch_l": "armour", "pouch_dump": "belt"}
POCKET = "shoulder_pocket_r"
POCKET_LIFT = 0.002  # the pocket sits this far over its surface


def mesh_do(doc, cmds, save_doc=True):
    args = [MESH_DO, doc, json.dumps(cmds)] + ([] if save_doc else ["--no-save"]) + ["--full"]
    r = subprocess.run(args, capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"mesh_do failed: {r.stderr[-3000:]}")
    return json.JSONDecoder().raw_decode(r.stdout)[0]["replies"]


def fit_cmd(gear, option):
    g = GEAR[gear]
    name = f"{gear}_fit_{'bare' if option == 'none' else option}"
    return {"command": "fit_to_layer", "parts": g["parts"], "under": g["under"], "option": {"slot": "top", "option": option}, "rigid": g["rigid"], "gap": GAP, "name": name}


def short(r):
    return {k: (round(v * 1000, 1) if isinstance(v, float) else v) for k, v in r.items() if k != "rigid"}


def bake(doc_json, names):
    """Add the slot shapes `names` to the rest positions and drop them."""
    d = load(doc_json)
    m = d["mesh"]
    pos = {v[0]: v for v in m["vertices"]}
    moved = {}
    for c in m["correctives"]:
        if c["name"] in names:
            for vid, dx, dy, dz in c["deltas"]:
                row = pos[vid]
                moved[vid] = np.array([dx, dy, dz])
                row[1] += dx
                row[2] += dy
                row[3] += dz
    m["correctives"] = [c for c in m["correctives"] if c["name"] not in names]
    for slot in m["slots"]:
        for o in slot["options"] + ([slot["none"]] if slot.get("none") else []):
            if o.get("shapes"):
                o["shapes"] = {k: v for k, v in o["shapes"].items() if k not in names}
    save(d, doc_json)
    return moved


HOSTS = {"armour": ON_CARRIER, "belt": ["pouch_dump"]}
SEAT_MAX = 0.012  # a pouch steps out at most this far
SEAT_ROUNDS = 3


def seat(g, j, top, suffix):
    """Step each rigid pouch out of its host gear (the carrier, the belt)
    along the host's normal under it, by the layer check's depth + 0.5 mm, in
    the configuration top=`top`. The step goes into the rest (suffix None) or
    into the pouch's host fit shape (<host><suffix>)."""
    for _ in range(SEAT_ROUNDS):
        rep = mesh_do(g, [{"command": "set_active", "slot": "top", "option": top}, {"command": "layer_check", "reach": 0.05, "poses": "rest"}], save_doc=False)
        steps = {}
        for pair in rep[1]["pairs"]:
            for host, pouches in HOSTS.items():
                # Deeper than SEAT_MAX is not a pouch seated into its host but
                # a host edge whose normal runs along the pouch (left as is).
                if pair["inner"] == host and pair["outer"] in pouches and 0 < pair["rest"]["vertices"] and pair["rest"]["max_depth"] <= SEAT_MAX:
                    steps[(host, pair["outer"])] = pair["rest"]["max_depth"]
        if not steps:
            return
        mesh_do(g, [{"command": "save", "path": j}], save_doc=False)
        d = Doc(load(j))
        weights = {f"{h}{suffix}": 1 for h in HOSTS} if suffix else {}
        pos = shaped_positions(d, weights)
        shapes = {c["name"]: c for c in d.m["correctives"]}
        for (host, pouch), depth in steps.items():
            ids = sorted(d.under(pouch))
            P = np.array([pos[v] for v in ids])
            c = P.mean(0)
            hids = [v for v in d.under(host) if np.linalg.norm(pos[v] - c) < 0.08]
            n = c - np.array([pos[v] for v in hids]).mean(0) if hids else np.zeros(3)
            n = n / (np.linalg.norm(n) or 1)
            step = n * (depth + 0.0005)
            print(f"seat {top}: {pouch} out of {host} by {1000 * (depth + 0.0005):.1f} mm")
            if suffix is None:
                rows = {r[0]: r for r in d.m["vertices"]}
                for v in ids:
                    rows[v][1] += step[0]
                    rows[v][2] += step[1]
                    rows[v][3] += step[2]
            else:
                c = shapes[f"{host}{suffix}"]
                deltas = {r[0]: r for r in c["deltas"]}
                for v in ids:
                    r = deltas.setdefault(v, [v, 0.0, 0.0, 0.0])
                    r[1] += step[0]
                    r[2] += step[1]
                    r[3] += step[2]
                c["deltas"] = sorted(deltas.values())
        save(d.doc, j)
        mesh_do(j, [{"command": "save", "path": g}], save_doc=False)


PRESS_EASE = 0.004  # the blouse under the carrier, over the body
PRESS_RINGS = 3  # the press fades out over this many rings past the carrier's edge


def press_blouse(j):
    """Record blouse_under_vest: blouse vertices under the carrier go to
    PRESS_EASE over the layer under them (body, trousers), fading out over
    PRESS_RINGS rings past the carrier's edge; the carrier option drives it."""
    d = Doc(load(j))
    blouse = d.under("blouse")
    bfaces = [f for f, c in d.faces.items() if all(v in blouse for v in c)]
    nrm = d.normals(bfaces)
    nb = adjacency({f: d.faces[f] for f in bfaces})
    S = Surface(d.tris(d.part_faces("armour")))
    body = d.under("body") - d.under("head")
    U = Surface(d.tris(d.part_faces("body", body) + d.part_faces("trousers")))
    w = {v: 1.0 for v in blouse if v in nrm and S.ray(d.pos[v] + nrm[v] * 1e-4, nrm[v], 0.06) is not None}
    front = set(w)
    for r in range(PRESS_RINGS):
        nxt = {u for v in front for u in nb.get(v, ()) if u not in w}
        for u in nxt:
            w[u] = 1.0 - (r + 1) / (PRESS_RINGS + 1)
        front = nxt
    ids = sorted(w)
    P = np.array([d.pos[v] for v in ids])
    dist, cp, _ = U.closest(P)
    out = (P - cp) / np.maximum(dist[:, None], 1e-9)
    goal = cp + out * np.minimum(dist, PRESS_EASE)[:, None]
    deltas = [[v, *map(float, (goal[i] - P[i]) * w[v])] for i, v in enumerate(ids) if np.linalg.norm(goal[i] - P[i]) * w[v] > 1e-5]
    d.m["correctives"] = [c for c in d.m["correctives"] if c["name"] != "blouse_under_vest"] + [{"name": "blouse_under_vest", "driver": "slots", "deltas": deltas}]
    opt = next(o for s in d.m["slots"] if s["name"] == "armour" for o in s["options"] if o["name"] == "msv")
    opt["shapes"] = {**(opt.get("shapes") or {}), "blouse_under_vest": 1}
    save(d.doc, j)
    return {"vertices": len(deltas), "max_mm": round(1000 * max(np.linalg.norm(x[1:]) for x in deltas), 1) if deltas else 0}


def shaped_positions(d, weights):
    pos = dict(d.pos)
    for c in d.m["correctives"]:
        w = weights.get(c["name"], 0)
        if c.get("driver") == "slots" and w > 0:
            for vid, dx, dy, dz in c["deltas"]:
                pos[vid] = pos[vid] + w * np.array([dx, dy, dz])
    return pos


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("out")
    ap.add_argument("--work", default="genos-debug/soldier/tops/work")
    a = ap.parse_args()
    os.makedirs(a.work, exist_ok=True)
    g1 = os.path.join(a.work, "fit1.gmesh")
    j1 = os.path.join(a.work, "fit1.json")
    subprocess.run(["cp", a.doc, g1], check=True)
    # Old socket places, before the carrier moves.
    d0 = Doc(load_doc(g1, j1))
    panels = []
    cloth = sorted(d0.parts["armour"])
    for name, plate in [("carrier_front", "plate_front"), ("carrier_back", "plate_back")]:
        S = Surface(d0.tris(d0.part_faces(plate)))
        dist, _, _ = S.closest(np.array([d0.pos[v] for v in cloth]))
        ids = sorted(set(d0.under(plate)) | {v for v, dd in zip(cloth, dist) if dd <= PANEL})
        panels.append({"command": "add_part", "name": name, "parent": "armour", "vertices": ids})
        print("panel", name, len(ids))
    mags = sorted(d0.under("pouch_front_l") | d0.under("pouch_front_c") | d0.under("pouch_front_r"))
    panels.append({"command": "add_part", "name": "front_mags", "vertices": mags})
    mesh_do(g1, [{"command": "remove_part", "name": n} for n in ("carrier_front", "carrier_back", "front_mags") if n in d0.parts] + panels)
    # 1. Fit to combat_shirt and bake it into the rest: the belt first, then
    # the carrier over it.
    moved = {}
    for gear in ["belt", "armour"]:
        rep = mesh_do(g1, [fit_cmd(gear, "combat_shirt"), {"command": "save", "path": j1}])
        print("fit", short(rep[0]))
        for v, dv in bake(j1, {f"{gear}_fit_combat_shirt"}).items():
            moved[v] = moved.get(v, 0) + dv
        mesh_do(j1, [{"command": "save", "path": g1}], save_doc=False)
    seat(g1, j1, "combat_shirt", None)
    # The carrier presses the loose blouse flat under it (slot shape
    # blouse_under_vest, driven by the carrier).
    mesh_do(g1, [{"command": "save", "path": j1}], save_doc=False)
    print("blouse_under_vest", press_blouse(j1))
    mesh_do(j1, [{"command": "save", "path": g1}], save_doc=False)
    # 2. Fit shapes for the other tops (the belt first, then the carrier over it).
    cmds = []
    for t in ["tshirt", "blouse", "none"]:
        for gear in ["belt", "armour"]:
            cmds.append(fit_cmd(gear, t))
    top_shapes = {t: {f"{g}_fit_{t}": 1 for g in GEAR} for t in ["tshirt", "blouse"]}
    for t, shapes in top_shapes.items():
        cmds.append({"command": "set_option_effects", "slot": "top", "option": t, "shapes": shapes})
    cmds.append({"command": "set_option_effects", "slot": "top", "option": "none", "shapes": {f"{g}_fit_bare": 1 for g in GEAR}})
    cmds.append({"command": "save", "path": g1})
    rep = mesh_do(g1, cmds)
    for r in rep[:6]:
        print("fit", short(r))
    for t in ["tshirt", "blouse", "none"]:
        seat(g1, j1, t, f"_fit_{'bare' if t == 'none' else t}")
    mesh_do(g1, [{"command": "save", "path": j1}], save_doc=False)
    # 3. Cloth under kit, per top.
    d = Doc(load(j1))
    slots = {s["name"]: s for s in d.m["slots"]}
    hides = {k: [h for h in next(o for o in slots[k]["options"] if o["name"] == opt).get("hides", []) if not any(h.startswith(f"{t}_under_") for t in TOPS) and h != "body_under_armour"] for k, (opt, _) in KIT.items()}
    new_parts = []
    summary = {}
    configs = {"tshirt": {"armour_fit_tshirt": 1, "belt_fit_tshirt": 1}, "combat_shirt": {}, "blouse": {"armour_fit_blouse": 1, "belt_fit_blouse": 1, "blouse_under_vest": 1}}
    for t in TOPS:
        pos = shaped_positions(d, configs[t])
        ids = d.under(t)
        nb = adjacency({f: c for f, c in d.faces.items() if all(v in ids for v in c)})
        for kit, (_, kparts) in KIT.items():
            name = f"{t}_under_{kit}"
            cov = region_on(d, pos, ids, kparts, nb)
            new_parts.append({"name": name, "parent": t, "vertices": sorted(cov), "relation": {"kind": "unique"}, "color": None, "material": None})
            hides[kit].append(name)
            summary[name] = len(cov)
    # Torso skin under the carrier with no top: in the bare fit and in the blouse fit (the farthest).
    torso = d.under("body") - d.under("head") - d.under("hand_l") - d.under("hand_r") - d.under("leg_l") - d.under("leg_r")
    bnb = adjacency({f: c for f, c in d.faces.items() if all(v in torso for v in c)})
    skin = None
    for w in [{"armour_fit_bare": 1}, {"armour_fit_blouse": 1}]:
        pos = shaped_positions(d, w)
        tmp = region_on(d, pos, torso, ["armour"], bnb)
        skin = tmp if skin is None else skin & tmp
    new_parts.append({"name": "body_under_armour", "parent": "body", "vertices": sorted(skin), "relation": {"kind": "unique"}, "color": None, "material": None})
    hides["armour"].append("body_under_armour")
    summary["body_under_armour"] = len(skin)
    names = {p["name"] for p in new_parts}
    d.m["parts"] = [p for p in d.m["parts"] if p["name"] not in names] + new_parts
    for k, (opt, _) in KIT.items():
        next(o for o in slots[k]["options"] if o["name"] == opt)["hides"] = hides[k]
    save(d.doc, j1)
    # 4. Surface sockets.
    d = Doc(load(j1))
    cmds = []
    sockets = {s["name"]: s for s in d.doc["sockets"]}
    for name, part in SOCKET_PART.items():
        old = np.array(sockets[name]["position"])
        # The socket moves with the nearest vertex of its part in the bake.
        ids = sorted(d.under(part))
        k = int(np.argmin([np.linalg.norm(d0.pos[v] - old) for v in ids]))
        p = old + moved.get(ids[k], np.zeros(3))
        cmds.append(socket_cmd(d, name, part, p, d.pos, None))
    # The shoulder pocket: on the body, on each top (with its fit) and on the carrier.
    pk = np.array(sockets[POCKET]["position"])
    cmds.append(socket_cmd(d, POCKET, "body", pk, d.pos, None, lift=POCKET_LIFT))
    options = {(s["name"], o["name"]): o for s in d.m["slots"] for o in s["options"]}
    for slot, opt, part, w in [("top", "tshirt", "tshirt", {}), ("top", "combat_shirt", "combat_shirt", {}), ("top", "blouse", "blouse", {}), ("armour", "msv", "armour", {})]:
        o = options[(slot, opt)]
        old = next((s for s in o.get("sockets", []) if s["name"] == POCKET), None)
        p = np.array(old["position"]) if old else pk
        if slot == "armour":
            ids = sorted(d.under(part))
            k = int(np.argmin([np.linalg.norm(d0.pos[v] - p) for v in ids]))
            p = p + moved.get(ids[k], np.zeros(3))
        s = socket_cmd(d, POCKET, part, p, d.pos, None, lift=POCKET_LIFT)
        others = [x for x in o.get("sockets", []) if x["name"] != POCKET]
        cmds.append({"command": "set_option_effects", "slot": slot, "option": opt, "sockets": others + [{k: v for k, v in s.items() if k != "command"}]})
    cmds.append({"command": "sockets"})
    cmds.append({"command": "remove_part", "name": "front_mags"})
    cmds.append({"command": "save", "path": g1})
    rep = mesh_do(j1, cmds, save_doc=False)
    subprocess.run(["cp", g1, a.out], check=True)
    for k, v in summary.items():
        print("hide", k, v)
    socks = rep[-3]
    print("sockets", json.dumps(socks)[:1500])
    os.remove(j1)
    for f in os.listdir(a.work):
        if f.endswith(".history.json"):
            os.remove(os.path.join(a.work, f))


def region_on(d, pos, ids, kit_parts, nb):
    kit_faces = [f for p in kit_parts for f in d.part_faces(p)]
    tris = np.array([[pos[c[0]], pos[c[k]], pos[c[k + 1]]] for c in (d.faces[f] for f in kit_faces) for k in range(1, len(c) - 1)])
    S = Surface(tris)
    faces = [f for f, c in d.faces.items() if all(v in ids for v in c)]
    acc = {}
    for f in faces:
        c = d.faces[f]
        n = newell(np.array([pos[v] for v in c]))
        for v in c:
            acc[v] = acc.get(v, 0) + n
    cov = set()
    for v, n in acc.items():
        n = n / (np.linalg.norm(n) or 1)
        if S.ray(pos[v] + n * 1e-4, n, REACH) is not None:
            cov.add(v)
    cov = {v for v in cov if all(u in cov for u in nb.get(v, ()))}
    for f in faces:
        c = d.faces[f]
        if all(v in cov for v in c):
            P = np.array([pos[v] for v in c])
            if S.ray(P.mean(0), newell(P), REACH) is None:
                cov -= set(c)
    return cov


def socket_cmd(d, name, part, p, pos, rot, lift=None):
    """set_socket on the nearest face of `part`, with the normal offset that
    keeps the socket where it is (or `lift` over the surface)."""
    faces = d.part_faces(part)
    tris = np.array([[pos[c[0]], pos[c[k]], pos[c[k + 1]]] for c in (d.faces[f] for f in faces) for k in range(1, len(c) - 1)])
    S = Surface(tris, step=0.003)
    dist, q, n = S.closest(p)
    h = float(np.dot(p - q, n)) if lift is None else lift
    near = q if lift is not None else q
    return {"command": "set_socket", "name": name, "surface": {"near": [float(x) for x in near], "part": part, "offset": [0, 0, h]}}


def load_doc(gmesh, js):
    subprocess.run([MESH_DO, gmesh, json.dumps({"command": "save", "path": js}), "--no-save"], capture_output=True, check=True)
    return load(js)


if __name__ == "__main__":
    main()
