#!/usr/bin/env python3
"""The blouse's neckline and collar (soldier rig round 5).

The tops stage let the old coat down to the blouse but kept the coat's wide
stand collar, and it left the blouse 18 to 21 mm off the skin round the neck
(its ease fade stopped at y 1.48). With the vest on, the blouse came 5.3 mm
through the carrier's front panel top at the neckline.

Usage (from the repository root, after
`cargo build --release -p genos-meshkernel --example mesh_do`):
  python3 -I tools/character/soldier_rig5/blouse_collar.py DOC.gmesh OUT.gmesh [--work DIR]

Steps:
1. Delete the old collar (part `collar`).
2. Neckline: blouse vertices above NECK_FROM go toward NECK_EASE over the
   skin at the neckline, NECK_TORSO_EASE lower down (smoothed over the
   blouse); the inner hem band moves with the nearest neckline vertex.
3. blouse_under_vest again (soldier_tops/fit.py press_blouse), so the
   blouse under the carrier's top edge is pressed too.
4. A fold-down collar: a stand STAND_EASE off the neck, then a fall that
   folds out and down over the stand and the shoulders, with spread points
   at the front and a notch between them. It is one closed shell (2 x
   HALF_THICK thick) swept round the neck. Each vertex takes the weights of
   the nearest skin vertex, so the collar follows the neck and the
   shoulders. A fall point that comes within CARRIER_CLEAR of the carrier
   is drawn up (shorter fall there), so the collar never goes under it.
5. The belt and the carrier are fitted to the new blouse again
   (`belt_fit_blouse`, `armour_fit_blouse`), the pouches step out of them,
   and a blouse vertex still inside the carrier goes in under it.
"""
import argparse
import json
import math
import os
import subprocess
import sys

import numpy as np
from scipy.spatial import cKDTree

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, Surface, load, save  # noqa: E402
import fit  # noqa: E402

MESH_DO = "target/release/examples/mesh_do"
NECK_FROM, NECK_FULL = 1.40, 1.46  # the neckline move fades in over this rest y band
NECK_EASE, NECK_TORSO_EASE = 0.0055, 0.0075  # ease at the neckline ring, and 8 cm below it
N_AROUND = 72
STAND_EASE = 0.0045  # the stand's inner face off the neck skin
STAND_BACK, STAND_FRONT = 0.020, 0.012  # stand height over the neckline
FALL_BACK, FALL_SIDE, FALL_POINT, FALL_NOTCH = 0.036, 0.040, 0.055, 0.010
OPEN_DEG = 27.0  # the collar is open at the throat (top button undone) within this of the front
POINT_DEG = 31.0  # the collar points, just beside the opening
HELMET_CLEAR = 0.005  # the stand top keeps this far from the helmet's chin cup and strap  # the collar points, each side of the front
FALL_GAP = 0.0035  # the fall's mid surface off the stand's / blouse's
HALF_THICK = 0.0008
CARRIER_CLEAR = 0.008
TILT_DEG = 12.0  # the neck leans forward


def mesh_do(doc, cmds, save_doc=False):
    path = doc + ".cmds.json"
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([MESH_DO, doc, path, "--full"] + ([] if save_doc else ["--no-save"]), capture_output=True, text=True)
    os.remove(path)
    if r.returncode != 0:
        sys.exit(r.stderr[-3000:] + r.stdout[-2000:])
    return json.loads(r.stdout[: r.stdout.rindex("}") + 1], strict=False)["replies"]


def adjacency(faces):
    nb = {}
    for c in faces.values():
        for i, v in enumerate(c):
            for u in (c[i - 1], c[(i + 1) % len(c)]):
                nb.setdefault(v, set()).add(u)
    return nb


def boundary_loops(faces):
    from collections import Counter
    ec = Counter()
    for c in faces.values():
        for i in range(len(c)):
            a, b = c[i], c[(i + 1) % len(c)]
            ec[(min(a, b), max(a, b))] += 1
    nb = {}
    for (a, b), n in ec.items():
        if n == 1:
            nb.setdefault(a, []).append(b)
            nb.setdefault(b, []).append(a)
    seen, out = set(), []
    for s in nb:
        if s in seen:
            continue
        lp, cur = [s], s
        seen.add(s)
        while True:
            nx = [u for u in nb[cur] if u not in seen]
            if not nx:
                break
            cur = nx[0]
            seen.add(cur)
            lp.append(cur)
        out.append(lp)
    return out


def neckline(d):
    """Move the blouse round the neck toward NECK_EASE; returns a summary."""
    blouse = d.under("blouse")
    hem = d.under("hem_collar")
    body = d.under("body") - d.parts.get("eyeball_l", set()) - d.parts.get("eyeball_r", set())
    U = Surface(d.tris(d.part_faces("body", body)))
    cand = [v for v in sorted(blouse - hem) if d.pos[v][1] > NECK_FROM and abs(d.pos[v][0]) < 0.22]
    P = np.array([d.pos[v] for v in cand])
    dist, cp, _ = U.closest(P)
    ring_y = 1.525
    tgt = NECK_EASE + (NECK_TORSO_EASE - NECK_EASE) * np.clip((ring_y - P[:, 1]) / 0.08, 0, 1)
    w = np.clip((P[:, 1] - NECK_FROM) / (NECK_FULL - NECK_FROM), 0, 1)
    new = np.where(dist > tgt, dist + (tgt - dist) * w, dist)
    out = (P - cp) / np.maximum(dist[:, None], 1e-9)
    disp = cp + out * new[:, None] - P
    idx = {v: i for i, v in enumerate(cand)}
    bfaces = {f: c for f, c in d.faces.items() if all(v in blouse for v in c)}
    nb = adjacency(bfaces)
    for _ in range(6):
        nd = disp.copy()
        for v, i in idx.items():
            ns = [idx[u] for u in nb.get(v, ()) if u in idx]
            outside = sum(1 for u in nb.get(v, ()) if u not in idx and u not in hem)
            if ns:
                nd[i] = 0.5 * disp[i] + 0.5 * (disp[ns].sum(axis=0)) / (len(ns) + outside)
        disp = nd
    moved = {v: d.pos[v] + disp[i] for v, i in idx.items()}
    # The hem band follows the nearest neckline vertex.
    tree = cKDTree(P)
    for v in hem:
        _, j = tree.query(d.pos[v])
        moved[v] = d.pos[v] + disp[j]
    for v, p in moved.items():
        d.pos[v] = p
    for row in d.m["vertices"]:
        if row[0] in moved:
            row[1], row[2], row[3] = (float(x) for x in moved[row[0]])
    Q = np.array([d.pos[v] for v in cand])
    d2, _, _ = U.closest(Q)
    near = Q[:, 1] > 1.50
    return {"moved": len(moved), "neck_before_mm": round(1000 * float(np.median(dist[near])), 1), "neck_after_mm": round(1000 * float(np.median(d2[near])), 1), "min_after_mm": round(1000 * float(d2.min()), 1), "max_move_mm": round(1000 * float(np.linalg.norm(disp, axis=1).max()), 1)}


def fall_length(theta):
    phi = abs(math.degrees(theta))
    if phi < POINT_DEG:
        return FALL_POINT - (FALL_POINT - 0.75 * FALL_POINT) * ((POINT_DEG - phi) / (POINT_DEG - OPEN_DEG)) ** 2
    if phi < 70:
        s = (phi - POINT_DEG) / (70 - POINT_DEG)
        return FALL_SIDE + (FALL_POINT - FALL_SIDE) * (1 - s) ** 2
    s = min(1.0, (phi - 70) / 60)
    return FALL_SIDE + (FALL_BACK - FALL_SIDE) * s


def spread(theta):
    phi = abs(math.degrees(theta))
    return 0.005 * max(0.0, 1 - abs(phi - POINT_DEG) / 18)


def collar(d):
    """The collar's vertices, faces and weights (in a small document)."""
    blouse = d.under("blouse")
    hem = d.under("hem_collar")
    bfaces = {f: c for f, c in d.faces.items() if all(v in blouse for v in c)}
    ring = max((lp for lp in boundary_loops({f: c for f, c in bfaces.items() if not any(v in hem for v in c)}) if np.mean([d.pos[v][1] for v in lp]) > 1.45), key=len)
    R = np.array([d.pos[v] for v in ring])
    c0 = R.mean(axis=0)
    t = math.radians(TILT_DEG)
    u = np.array([0.0, math.cos(t), math.sin(t)])
    a = np.array([1.0, 0.0, 0.0])
    b = np.cross(a, u)
    rel = R - c0
    rh = rel @ u
    rang = np.arctan2(rel @ a, rel @ b)
    rrad = np.linalg.norm(rel - np.outer(rh, u), axis=1)
    order = np.argsort(rang)
    rang, rh, rrad = rang[order], rh[order], rrad[order]

    def ring_at(th):
        x = np.concatenate([rang - 2 * np.pi, rang, rang + 2 * np.pi])
        return float(np.interp(th, x, np.tile(rh, 3))), float(np.interp(th, x, np.tile(rrad, 3)))

    body = d.under("body") - d.parts.get("eyeball_l", set()) - d.parts.get("eyeball_r", set())
    neck_faces = [f for f in d.part_faces("body", body) if all(d.pos[v][1] > 1.40 for v in d.faces[f])]
    NS = Surface(d.tris(neck_faces))
    blouse_tris = d.tris([f for f, c in bfaces.items() if all(d.pos[v][1] > 1.36 for v in c) and not any(v in hem for v in c)])
    AS = Surface(d.tris(d.part_faces("armour")))
    chin = [f for n in ("chin_cup", "chin_strap", "chin_buckle") if n in d.parts for f in d.part_faces(n)]
    HS = Surface(d.tris(chin)) if chin else None
    # Open at the front: from OPEN_DEG on the right round the back to OPEN_DEG on the left.
    lo = math.radians(OPEN_DEG)
    thetas = [math.remainder(lo + (2 * math.pi - 2 * lo) * i / (N_AROUND - 1), 2 * math.pi) for i in range(N_AROUND)]
    dirs = [math.sin(th) * a + math.cos(th) * b for th in thetas]

    def circ_smooth(rows, passes=2, w=0.25):
        rows = np.array(rows, dtype=float)
        for _ in range(passes):
            prev = np.concatenate([rows[:1], rows[:-1]])
            nxt = np.concatenate([rows[1:], rows[-1:]])
            rows = (1 - 2 * w) * rows + w * (prev + nxt)
        return rows

    # 1. The stand: base just inside the neckline, three rows up the neck at STAND_EASE.
    stand_h, stand_r = [], []
    for th, dirn in zip(thetas, dirs):
        hb, rb = ring_at(th)
        front = math.cos(th / 2) ** 2 if abs(th) < math.pi / 2 else 0.0
        height = STAND_BACK + (STAND_FRONT - STAND_BACK) * front
        # The collar is open at the throat (top button undone): the stand comes down to OPEN_LOW at the front.
        for _ in range(12):
            hs, rs = [hb - 0.004], [rb - 0.0015]
            for j in range(1, 4):
                h = hb + height * j / 3
                hit = NS.ray(c0 + u * h, dirn, 0.3)
                r = (rb if hit is None else hit) + STAND_EASE + HALF_THICK
                if j == 1:
                    r = max(r, rb - 0.0035)
                hs.append(h)
                rs.append(r)
            top = c0 + u * (hs[-1] + 0.0025) + dirn * (rs[-1] + 0.003)
            if HS is None or HS.closest(top[None])[0][0] >= HELMET_CLEAR or height <= 0.004:
                break
            height *= 0.85
        stand_h.append(hs)
        stand_r.append(rs)
    stand_h = circ_smooth(stand_h)
    stand_r = circ_smooth(stand_r)
    stand = [[c0 + u * h + dirn * r for h, r in zip(hs, rs)] for hs, rs, dirn in zip(stand_h, stand_r, dirs)]
    BS = Surface(blouse_tris)

    def section(i):
        """The fold's path in this angle's plane, as (r, h): the stand's outer
        face from the apex down to the neckline, then the blouse outward and
        down the shoulder (rays from a point on the axis inside the body)."""
        dirn = dirs[i]
        hb, rb = ring_at(thetas[i])
        pts = [(stand_r[i][-1] + 0.0022, stand_h[i][-1] + 0.0025)]
        pts += [(r + HALF_THICK, h) for r, h in zip(stand_r[i][:0:-1], stand_h[i][:0:-1])]
        q = c0 + u * (hb - 0.06)
        for beta in np.radians(np.arange(4.0, 120.0, 1.5)):
            ray = math.cos(beta) * u + math.sin(beta) * dirn
            hit = BS.ray(q, ray, 0.35)
            if hit is None:
                continue
            p = q + ray * hit - c0
            r, h = float(p @ dirn), float(p @ u)
            if r >= rb - 0.002 and h <= hb + 0.003 and (r, h) != pts[-1]:
                pts.append((r, h))
        P = np.array(pts)
        # Offset outward: the normal is the tangent turned a quarter (r, h) -> (-h, r).
        T = np.gradient(P, axis=0)
        T /= np.maximum(np.linalg.norm(T, axis=1, keepdims=True), 1e-12)
        N = np.stack([-T[:, 1], T[:, 0]], axis=1)
        O = P + N * (FALL_GAP + HALF_THICK)
        O[0] = P[0]
        seg = np.linalg.norm(np.diff(O, axis=0), axis=1)
        return O, np.concatenate([[0.0], np.cumsum(seg)])

    sections = [section(i) for i in range(N_AROUND)]

    def drape(i, length):
        O, arc = sections[i]
        out = []
        for f in range(5):
            sf = length * f / 4
            r = float(np.interp(sf, arc, O[:, 0])) + spread(thetas[i]) * (f / 4) ** 2
            h = float(np.interp(sf, arc, O[:, 1]))
            out.append(c0 + u * h + dirs[i] * r)
        return out

    lengths = [fall_length(th) for th in thetas]
    falls = []
    for i in range(N_AROUND):
        for _ in range(10):
            pts = drape(i, lengths[i])
            if min(AS.closest(np.array(pts[1:]))[0]) >= CARRIER_CLEAR or lengths[i] < 0.016:
                break
            lengths[i] *= 0.88
        falls.append(pts)
    falls = circ_smooth(falls, passes=1, w=0.2)
    rings = [list(stand[i]) + list(falls[i]) for i in range(N_AROUND)]
    verts = []
    K = len(rings[0])
    # Offset the mid surface each way along its profile normal: one closed loop per ring.
    loops = []
    for i in range(N_AROUND):
        mid = rings[i]
        nxt, prv = rings[min(i + 1, N_AROUND - 1)], rings[max(i - 1, 0)]
        loop_out, loop_in = [], []
        for k in range(K):
            tk = mid[min(k + 1, K - 1)] - mid[max(k - 1, 0)]
            side = nxt[k] - prv[k]
            n = np.cross(side, tk)
            n /= np.linalg.norm(n) or 1.0
            loop_out.append(mid[k] + n * HALF_THICK)
            loop_in.append(mid[k] - n * HALF_THICK)
        loops.append(loop_out + loop_in[::-1])
    M = len(loops[0])
    for lp in loops:
        verts.extend(lp)
    faces = []
    for i in range(N_AROUND - 1):
        for k in range(M):
            i2, k2 = i + 1, (k + 1) % M
            faces.append([i * M + k, i2 * M + k, i2 * M + k2, i * M + k2])
    # End caps at the opening: quads across the shell between its two faces.
    for i, flip in ((0, True), (N_AROUND - 1, False)):
        for k in range(M // 2 - 1):
            f = [i * M + k, i * M + k + 1, i * M + M - 2 - k, i * M + M - 1 - k]
            faces.append(f[::-1] if flip else f)
    V = np.array(verts)
    vol = 0.0
    for f in faces:
        p = V[f]
        for q in range(1, 3):
            vol += np.dot(p[0], np.cross(p[q], p[q + 1])) / 6
    if vol < 0:
        faces = [f[::-1] for f in faces]
    # Weights: the nearest skin vertex's.
    sk = sorted(v for v in body if d.pos[v][1] > 1.35)
    tree = cKDTree(np.array([d.pos[v] for v in sk]))
    _, near = tree.query(V)
    weights = [d.weights[sk[j]] for j in near]
    fall_drawn = sum(1 for i in range(N_AROUND))
    return V, faces, weights, {"ring": len(ring), "vertices": len(V), "faces": len(faces), "volume_cm3": round(abs(vol) * 1e6, 1), "around": fall_drawn}


def seat(g0, j0):
    """Blouse vertices the rest layer check finds inside the carrier (blouse
    and vest worn) go that depth + 1 mm toward the body in blouse_under_vest,
    with their x-mirror twins."""
    wear = [{"command": "set_active", "slot": "top", "option": "blouse"}]
    lc = mesh_do(g0, wear + [{"command": "layer_check", "reach": 0.05, "poses": "rest"}])[-1]
    bad = {}
    for pair in lc["pairs"]:
        e = pair["rest"]
        if pair["inner"] == "blouse" and pair["outer"] == "armour" and e["vertices"]:
            for v in e["sample"]:
                bad[v] = e["max_depth"]
    if not bad:
        return {"vertices": 0}
    mesh_do(g0, [{"command": "save", "path": j0}])
    doc = load(j0)
    d = Doc(doc)
    body = d.under("body") - d.parts.get("eyeball_l", set()) - d.parts.get("eyeball_r", set())
    U = Surface(d.tris(d.part_faces("body", body)))
    blouse = sorted(d.under("blouse"))
    tree = cKDTree(np.array([d.pos[v] * [-1, 1, 1] for v in blouse]))
    ids = set(bad)
    for v in list(bad):
        _, j = tree.query(d.pos[v])
        ids.add(blouse[j])
        bad.setdefault(blouse[j], bad[v])
    shape = next(c for c in d.m["correctives"] if c["name"] == "blouse_under_vest")
    deltas = {row[0]: np.array(row[1:4]) for row in shape["deltas"]}
    for v in ids:
        p = d.pos[v] + deltas.get(v, np.zeros(3))
        _, cp, _ = U.closest(p[None])
        inward = cp[0] - p
        inward /= np.linalg.norm(inward) or 1.0
        deltas[v] = deltas.get(v, np.zeros(3)) + inward * (bad[v] + 0.001)
    shape["deltas"] = [[v, *map(float, x)] for v, x in sorted(deltas.items())]
    save(doc, j0)
    mesh_do(j0, [{"command": "save", "path": g0}])
    return {"vertices": len(ids)}


def small_doc(template, V, faces, weights):
    doc = {k: template[k] for k in template if k != "mesh"}
    doc["key"] = None
    doc["sockets"] = []
    doc["clip_sets"] = []
    doc["actions"] = []
    m = template["mesh"]
    mesh = {k: m[k] for k in m}
    mesh.update({
        "vertices": [[i + 1, *map(float, p)] for i, p in enumerate(V)],
        "faces": [[i + 1, [v + 1 for v in f]] for i, f in enumerate(faces)],
        "uvs": [], "objects": [], "weights": [[i + 1, w] for i, w in enumerate(weights)], "correctives": [], "seams": [],
        "parts": [], "part_seams": [], "selection": {"mode": "vertex", "vertices": [], "edges": [], "faces": []}, "saved_selections": [], "slots": [], "references": [], "subject": None, "multires": None,
        "mask": [], "groups": {"list": []}, "checkpoints": [], "current_checkpoint": None, "regions": [], "feature_lines": [],
        "clips": [], "next_vertex": len(V) + 1, "next_face": len(faces) + 1,
    })
    doc["mesh"] = mesh
    return doc


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("out")
    ap.add_argument("--work", default="genos-debug/soldier/rig5/collar")
    a = ap.parse_args()
    os.makedirs(a.work, exist_ok=True)
    # mesh_do saves a document only under its own name: work under the output's name.
    stem = os.path.splitext(os.path.basename(a.out))[0]
    g0 = os.path.join(a.work, stem + ".gmesh")
    j0 = os.path.join(a.work, stem + ".json")
    subprocess.run(["cp", a.doc, g0], check=True)
    mesh_do(g0, [{"command": "save", "path": j0}])
    ids = sorted(Doc(load(j0)).under("collar"))
    mesh_do(g0,[{"command": "select", "by": "ids", "vertices": ids}, {"command": "select_delete"}, {"command": "remove_part", "name": "collar"}, {"command": "save", "path": j0}])
    doc = load(j0)
    d = Doc(doc)
    print("neckline", neckline(d))
    save(doc, j0)
    print("blouse_under_vest", fit.press_blouse(j0))
    doc = load(j0)
    d = Doc(doc)
    V, faces, weights, info = collar(d)
    print("collar", info)
    cj = os.path.join(a.work, "collar_shell.json")
    save(small_doc(doc, V, faces, weights), cj)
    # The tops stage wrote vertices and faces into the JSON without moving the
    # id counters (next_vertex 221137 under ids to 223700), so an import gave
    # new vertices the ids of the T-shirt's. Put the counters past every id.
    m = doc["mesh"]
    m["next_vertex"] = max(m["next_vertex"], max(v[0] for v in m["vertices"]) + 1)
    m["next_face"] = max(m["next_face"], max(f[0] for f in m["faces"]) + 1)
    save(doc, j0)
    r = mesh_do(j0, [{"command": "import_document", "path": cj, "part": "collar", "parent": "blouse"},
                     {"command": "set_part_material", "name": "collar", "material": "ocp_fabric"},
                     {"command": "save", "path": g0}])
    print("import", {k: r[0].get(k) for k in ("part", "unweighted")})
    # The belt and the carrier fit the new blouse again (soldier_tops/fit.py), then the pouches step out of them.
    mesh_do(g0, [{"command": "save", "path": j0}])
    dd = Doc(load(j0))
    mags = sorted(dd.under("pouch_front_l") | dd.under("pouch_front_c") | dd.under("pouch_front_r"))
    rep = fit.mesh_do(g0, [{"command": "add_part", "name": "front_mags", "vertices": mags}, fit.fit_cmd("belt", "blouse"), fit.fit_cmd("armour", "blouse"),
                           {"command": "remove_part", "name": "front_mags"}])[1:3]
    print("refit", [fit.short(x) for x in rep])
    fit.seat(g0, j0, "blouse", "_fit_blouse")
    print("seat", seat(g0, j0))
    if os.path.abspath(g0) != os.path.abspath(a.out):
        subprocess.run(["cp", g0, a.out], check=True)
        os.remove(g0)
    for p in (j0, cj):
        for q in (p, p + ".history.json"):
            if os.path.exists(q):
                os.remove(q)
    print("out", a.out)


if __name__ == "__main__":
    main()
