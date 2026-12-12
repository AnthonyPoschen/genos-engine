#!/usr/bin/env python3
"""Bake the soldier's texture atlases from the material recipes.

Usage: bake.py DOC.json [--config config.json] [--out DIR] [--param m.p=v ...]
               [--mesh-build PATH] [--size N] [--skip-build]

DOC.json is the dressed soldier with its packed UVs (pack.py). For each run
in config `runs`, this writes a low cage (the run's faces, with their UVs)
and a high master (the parts worn together: the run's top and every other
slot's default; or the listed roots), and runs genos-mesh-build on them:
the recipes give base colour, roughness, metallic and the pattern relief;
the AO is cast against the high master. The carrier and belt have their
own master without removable packs or pouches. The runs of one atlas are
merged by the faces each run owns. Then the map layers in config `layers`
go on top (garment seams and stitches, lips, brows, irises, ground dirt).
The hidden regions of a run (parts named *_under_*) come from a second,
bare bake against the run's own parts and config `bare_with` only, so they
do not draw black when the outer slot is off.

Writes DIR/<atlas>_albedo.png, _normal.png, _orm.png, _tint_mask.png and
_materials.json (one legend per run, merged), and prints one line per
atlas. --param passes material parameter overrides to every build (for
example --param ocp_fabric.tint=0.6,0.6,0.5 --param ocp_cordura.wear=0.8).
"""

from __future__ import annotations

import argparse
import copy
import json
import math
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage

sys.path.insert(0, str(Path(__file__).resolve().parent))
from doc import Doc, load_config  # noqa: E402
from pack import islands_of  # noqa: E402
from raster import rasterize, segments  # noqa: E402
from seams import uv_group, vertex_normals  # noqa: E402


def apply_materials(mesh: dict, cfg: dict):
    for p in mesh["parts"]:
        if p["name"] in cfg["part_materials"]:
            p["material"] = cfg["part_materials"][p["name"]]


def material_of(doc: Doc, part: str | None):
    """The recipe name a face of `part` takes (its own or its nearest ancestor's)."""
    for name in doc.ancestors(part) if part else []:
        m = doc.parts[name].get("material")
        if m:
            return m if isinstance(m, str) else Path(m.get("path", "")).stem
    return None


def subset(data: dict, keep: list[int], doc: Doc, with_uvs: bool) -> dict:
    m = data["mesh"]
    out = {"format": data["format"], "version": data["version"], "mesh": {}}
    fids = {doc.face_ids[k] for k in keep}
    for k, v in m.items():
        if k == "faces":
            out["mesh"][k] = [f for f in v if f[0] in fids]
        elif k == "uvs":
            out["mesh"][k] = [u for u in v if u[0] in fids] if with_uvs else []
        elif k in ("checkpoints", "correctives", "seams", "slots", "references", "clips", "weights", "bones", "saved_selections", "mask", "regions", "feature_lines", "part_seams"):
            out["mesh"][k] = [] if isinstance(v, list) else v
        elif k == "current_checkpoint":
            out["mesh"][k] = None
        elif k == "groups":
            out["mesh"][k] = {"list": [], "active": [], "mirrors": []} if isinstance(v, dict) else v
        else:
            out["mesh"][k] = v
    return out


def load_rgb(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.uint8).copy()


def load_rgba(path):
    return np.asarray(Image.open(path).convert("RGBA"), dtype=np.uint8).copy()


def srgb_to_lin(c):
    c = c / 255.0
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def lin_to_srgb(c):
    c = np.clip(c, 0.0, 1.0)
    return np.round(255.0 * np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(c, 1 / 2.4) - 0.055)).astype(np.uint8)


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def value_noise(p, seed=0.0):
    """Smooth 3D value noise in -1..1 for arrays of points (N,3)."""
    i = np.floor(p)
    f = p - i
    u = f * f * (3 - 2 * f)

    def h(ix, iy, iz):
        n = np.sin(ix * 127.1 + iy * 311.7 + iz * 74.7 + seed * 17.3) * 43758.5453
        return (n - np.floor(n)) * 2 - 1

    out = 0.0
    for dx in (0, 1):
        for dy in (0, 1):
            for dz in (0, 1):
                w = (u[:, 0] if dx else 1 - u[:, 0]) * (u[:, 1] if dy else 1 - u[:, 1]) * (u[:, 2] if dz else 1 - u[:, 2])
                out = out + w * h(i[:, 0] + dx, i[:, 1] + dy, i[:, 2] + dz)
    return out


def webbing(points, roots, cfg, base):
    """Continuous tape across UV and hide-region boundaries in soldier rest space."""
    x, y, z = (points * 1000).T
    x = np.abs(x)
    belt = roots == "belt"
    # Signed distances in mm, positive inside the tape. The two shoulder
    # bands bridge the top row and follow the shoulder towards the neck.
    ax = 89 - 12 * smoothstep(1400, 1490, y)
    strap = np.minimum(cfg["strap_width_mm"] / 2 - abs(x - ax), y - 1342)
    pitch = cfg["row_pitch_mm"]
    row = cfg["row_width_mm"] / 2 - abs((y - 1100) % pitch - pitch / 2)
    panel = np.minimum(139 - x, np.minimum(y - 1100, 1400 - y))
    row = np.minimum(row, panel)
    # The belt has a narrow central strap over a darker padded backing.
    keeper = np.minimum(12 - abs(x - 87), 39 - abs(y - 1017))
    dist = np.where(belt, np.maximum(keeper, 24 - abs(y - 1017)), np.maximum(row, strap))
    tape = smoothstep(-1.0, 1.0, dist)
    edge = np.exp(-((dist + 1.0) / 1.6) ** 2)
    seam = np.exp(-((dist - 3.0) / 0.85) ** 2)
    # Recessed vertical bar tacks at the boundaries of individual loops.
    loop = cfg["loop_pitch_mm"]
    tack = np.exp(-((x % loop - loop / 2) / 1.6) ** 2)
    tack *= (~belt) & (strap < 0) & (row > 0)
    fold = np.where(belt, keeper, strap)
    binding = smoothstep(-1, 1, fold)
    thread = 0.5 + 0.5 * np.sin(np.where(binding > 0, y + z, x) * (2 * np.pi / 4))
    fabric = np.asarray(cfg["color"]) * (0.95 + 0.10 * thread)[:, None]
    backing = base * np.where(belt, 0.46, 0.84)[:, None]
    color = backing + (fabric - backing) * (0.83 * tape)[:, None]
    color *= (1 - 0.48 * edge - 0.34 * tack + 0.26 * seam * thread - 0.20 * binding)[:, None]
    relief = tape * (1 - 0.7 * tack) + 0.48 * binding - 0.2 * seam
    return color, relief * cfg["relief_mm"] / 1000


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--config")
    ap.add_argument("--out", default="genos-debug/soldier/tex/bake")
    ap.add_argument("--param", action="append", default=[])
    ap.add_argument("--mesh-build", default="target/release/genos-mesh-build")
    ap.add_argument("--size", type=int)
    ap.add_argument("--skip-build", action="store_true", help="reuse the run outputs already in --out")
    a = ap.parse_args()
    cfg = load_config(a.config)
    size = a.size or cfg["atlas_size"]
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    doc = Doc(a.doc)
    apply_materials(doc.mesh, cfg)
    owners = doc.owners()
    roots = [doc.root(p) if p else "body" for p in owners]
    uv = {(f, v): (u, w) for f, v, u, w in doc.mesh["uvs"]}
    vn = vertex_normals(doc)

    # 1. Runs. A run whose faces include hidden regions (parts named
    # *_under_*: the coat under the carrier, the trousers under the belt)
    # also bakes them bare, against the run's own parts and the body only:
    # with the outer slot off they show, and the worn bake drew them black
    # (no light, full cavity dirt).
    b = cfg["bake"]

    def build(name, low, high):
        rdir = out / "runs" / name
        rdir.mkdir(parents=True, exist_ok=True)
        if a.skip_build:
            return
        (rdir / "cage.json").write_text(json.dumps(subset(doc.data, low, doc, True)))
        (rdir / "master.json").write_text(json.dumps(subset(doc.data, high, doc, False)))
        cmd = [a.mesh_build, "--source", str(rdir), "--out", str(rdir / "out"), "--name", name, "--size", str(size),
               "--cage-offset", str(b["cage_offset"]), "--max-distance", str(b["max_distance"]), "--ao-radius", str(b["ao_radius"]),
               "--ao-samples", str(b["ao_samples"]), "--padding", str(b["padding"]), "--format", "json"]
        # genos-mesh-build refuses a parameter of a material its master does not use.
        used = {material_of(doc, owners[k]) for k in high}
        for p in a.param:
            if p.split(".", 1)[0] in used:
                cmd += ["--param", p]
        r = subprocess.run(cmd, capture_output=True, text=True)
        if r.returncode != 0:
            sys.exit(f"genos-mesh-build {name} failed: {r.stderr[-2000:]}")
        # The built mesh and the inputs are big: drop them.
        for f in [rdir / "cage.json", rdir / "master.json", *rdir.glob("out/*.json")]:
            if not f.name.endswith("_materials.json"):
                f.unlink(missing_ok=True)

    hidden = np.array([bool(p) and any("_under_" in n for n in doc.ancestors(p)) for p in owners])
    # The share of the bare bake per face: 1 in a hidden region and the
    # face rings round it that the outer layer still covers (its edge
    # overlaps the region), fading out over the last rings, so the worn
    # contact shade outside meets it with no step.
    by_vertex = defaultdict(list)
    for k, f in enumerate(doc.faces):
        for v in f:
            by_vertex[v].append(k)
    ring = np.where(hidden, 0, 99)
    frontier = list(np.nonzero(hidden)[0])
    rings = cfg["bare_rings"]
    for step in range(1, rings + 1):
        nxt = []
        for k in frontier:
            for v in doc.faces[k]:
                for j in by_vertex[v]:
                    if ring[j] > step:
                        ring[j] = step
                        nxt.append(j)
        frontier = nxt
    bare_share = np.clip((rings + 1 - ring) / 2.0, 0.0, 1.0)
    hidden = bare_share > 0
    run_faces = {}
    bare_runs = set()
    for run in cfg["runs"]:
        low = [k for k, r in enumerate(roots) if r in run["low"]]
        if isinstance(run["high"], str) and run["high"].startswith("worn:"):
            top = run["high"].split(":", 1)[1]
            others = set(cfg["tops"]) - {top}
            high = [k for k, r in enumerate(roots) if r not in others]
        else:
            high = [k for k, r in enumerate(roots) if r in run["high"]]
        run_faces[run["name"]] = low
        build(run["name"], low, high)
        bare_roots = set(run["low"]) | set(cfg["bare_with"])
        bare_high = [k for k, r in enumerate(roots) if r in bare_roots]
        if hidden[low].any() and len(bare_high) < len(high):
            bare_runs.add(run["name"])
            build(run["name"] + "_bare", low, bare_high)

    # 2. Atlases.
    isl = islands_of(doc, {k: np.array(v) for k, v in uv.items()})
    island_of = np.zeros(len(doc.faces), dtype=np.int32)
    for i, fs in enumerate(isl):
        island_of[fs] = i + 1
    area3 = np.array([doc.face_area(k) for k in range(len(doc.faces))])
    areauv = np.zeros(len(doc.faces))
    for k, f in enumerate(doc.faces):
        t = np.array([uv[(doc.face_ids[k], v)] for v in f])
        areauv[k] = 0.5 * abs(np.sum(t[:, 0] * np.roll(t[:, 1], -1) - np.roll(t[:, 0], -1) * t[:, 1]))
    tex_m = np.sqrt(area3 / np.maximum(areauv * size * size, 1e-18))  # metres per texel
    group = [uv_group(doc, p, cfg) for p in owners]

    edge_faces = defaultdict(list)
    for k, f in enumerate(doc.faces):
        for i in range(len(f)):
            e = (min(f[i], f[(i + 1) % len(f)]), max(f[i], f[(i + 1) % len(f)]))
            edge_faces[e].append(k)

    L = cfg["layers"]
    legend = {}
    summary = {}
    for atlas in cfg["atlases"]:
        runs = [r for r in cfg["runs"] if r["atlas"] == atlas]
        faces = sorted(k for r in runs for k in run_faces[r["name"]])
        owner, pos, nrm = rasterize(doc, faces, uv, size, vn)
        covered = owner >= 0
        _, near = ndimage.distance_transform_edt(~covered, return_indices=True)
        owner_f = owner[near[0], near[1]]  # nearest face, for the padding
        face_run = np.full(len(doc.faces), -1, dtype=np.int32)
        for i, r in enumerate(runs):
            face_run[run_faces[r["name"]]] = i
        pick = face_run[np.maximum(owner_f, 0)]
        albedo = np.zeros((size, size, 3), np.uint8)
        normal = np.zeros((size, size, 3), np.uint8)
        orm = np.zeros((size, size, 3), np.uint8)
        tint = np.zeros((size, size, 4), np.uint8)
        share = bare_share[np.maximum(owner_f, 0)][..., None]
        for i, r in enumerate(runs):
            sel = pick == i
            o = out / "runs" / r["name"] / "out"
            maps = [load_rgb(o / f"{r['name']}_{k}.png") for k in ("albedo", "normal", "orm")]
            tint[sel] = load_rgba(o / f"{r['name']}_tint_mask.png")[sel]
            if r["name"] in bare_runs:
                ob = out / "runs" / (r["name"] + "_bare") / "out"
                bare = [load_rgb(ob / f"{r['name']}_bare_{k}.png") for k in ("albedo", "normal", "orm")]
                maps = [np.round(m * (1 - share) + bm * share).astype(np.uint8) for m, bm in zip(maps, bare)]
            albedo[sel], normal[sel], orm[sel] = maps[0][sel], maps[1][sel], maps[2][sel]
            legend[r["name"]] = json.loads((out / "runs" / r["name"] / "out" / f"{r['name']}_materials.json").read_text())

        lin = srgb_to_lin(albedo.astype(np.float64))
        rough = orm[..., 1].astype(np.float64) / 255.0
        height = np.zeros((size, size))
        tm = tex_m[np.maximum(owner_f, 0)]
        ys, xs = np.nonzero(covered)
        P = pos[ys, xs].astype(np.float64)
        N = nrm[ys, xs].astype(np.float64)
        F = owner[ys, xs]
        part_of = np.array([owners[k] or "" for k in range(len(doc.faces))], dtype=object)

        if atlas == "kit" and "webbing" in L:
            root = np.asarray(roots)[F]
            sel = (root == "armour") | (root == "belt")
            idx = ys[sel], xs[sel]
            lin[idx], height[idx] = webbing(P[sel], root[sel], L["webbing"], lin[idx])

        # 2a. Garment seams and stitches along construction edges.
        st = L["stitch"]
        if atlas in st["atlases"]:
            segs = []
            seg_island = []
            fset = set(faces)
            for e, fs in edge_faces.items():
                construction = len(fs) == 1 or (len(fs) == 2 and group[fs[0]] != group[fs[1]])
                if not construction:
                    continue
                pa, pb = doc.pos[doc.vid[e[0]]], doc.pos[doc.vid[e[1]]]
                d = pb - pa
                ln = np.linalg.norm(d)
                if ln < 1e-9:
                    continue
                ph0 = float(np.dot(pa, d / ln)) / (st["pitch_mm"] / 1000)
                ph1 = ph0 + ln / (st["pitch_mm"] / 1000)
                for k in fs:
                    if k not in fset:
                        continue
                    fid = doc.face_ids[k]
                    segs.append((uv[(fid, e[0])], uv[(fid, e[1])], ph0, ph1))
                    seg_island.append(island_of[k])
            mask, phase, isl_img = segments(size, segs, seg_island)
            dist, ind = ndimage.distance_transform_edt(~mask, return_indices=True)
            same = isl_img[ind[0], ind[1]] == island_of[np.maximum(owner_f, 0)]
            dm = dist * tm * 1000.0  # millimetres
            dm = np.where(same & covered, dm, 1e9)
            ph = phase[ind[0], ind[1]]
            groove = 1.0 - smoothstep(0.0, st["groove_mm"], dm)
            inset = st["inset_mm"]
            thread_band = 1.0 - smoothstep(st["thread_mm"] * 0.3, st["thread_mm"] * 0.6, np.abs(dm - inset))
            dash = smoothstep(0.0, 0.12, np.mod(ph, 1.0)) * (1 - smoothstep(0.62, 0.74, np.mod(ph, 1.0)))
            thread = thread_band * dash
            height += -st["groove_depth_mm"] / 1000 * groove + st["thread_height_mm"] / 1000 * thread
            lin *= (1.0 - st["groove_darken"] * groove)[..., None]
            lin = lin * (1 + st["thread_lighten"] * thread[..., None])

        # 2b. Ground dirt on the lower legs and the knees.
        gd = L["ground_dirt"]
        if atlas in gd["atlases"] and len(ys):
            n1 = value_noise(P * (1.0 / gd["blotch_m"]), 3.0)
            n2 = value_noise(P * (1.0 / (gd["blotch_m"] * 0.3)), 5.0)
            low = smoothstep(gd["height_m"], gd["height_m"] * 0.25, P[:, 1])
            knee = np.zeros(len(P))
            for side in (-1, 1):
                c = np.array([side * 0.103, gd["knee_y"], 0.06])
                knee = np.maximum(knee, np.exp(-np.sum((P - c) ** 2 * np.array([1, 1.4, 0.6]), 1) / (gd["knee_r_m"] ** 2)) * (N[:, 2] > 0.2))
            amt = np.clip((low + gd["knee"] * knee) * gd["amount"] * (0.7 + 0.5 * n1 + 0.25 * n2), 0, 1)
            col = np.array(gd["color"])
            lin[ys, xs] = lin[ys, xs] * (1 - amt[:, None] * 0.85) + col * amt[:, None] * 0.85
            rough[ys, xs] = np.clip(rough[ys, xs] + 0.25 * amt, 0, 1)

        # 2c. Face: lips, brows, stubble, flush; 2d: irises.
        fc = L["face"]
        face_parts = ("eyeball_l", "eyeball_r", "lips")
        if atlas == "skin" and len(ys) and all(p in doc.part_verts for p in face_parts):
            parts = part_of[F]
            eyes = {}
            for side in ("l", "r"):
                ids = [doc.vid[v] for v in doc.part_verts[f"eyeball_{side}"]]
                eyes[side] = doc.pos[ids].mean(0)
                r_eye = np.linalg.norm(doc.pos[ids] - eyes[side], axis=1).max()
            head = np.array([p in ("head", "jaw", "nose", "lips", "scalp", "eye_l_rim", "eye_r_rim") or str(p).startswith("ear") for p in parts])
            # Lips: the lips part, its edge softened.
            lips_px = np.zeros((size, size))
            lips_px[ys[parts == "lips"], xs[parts == "lips"]] = 1.0
            lips_px = ndimage.gaussian_filter(lips_px, fc["lips_soften_px"])
            lm = lips_px[ys, xs] * head
            lin[ys, xs] = lin[ys, xs] * (1 - lm[:, None]) + lin[ys, xs] * np.array(fc["lips_mult"]) * lm[:, None]
            rough[ys, xs] = rough[ys, xs] - fc["lips_roughness_drop"] * lm
            # Brows: an arch over each eye, strands along x.
            brow = np.zeros(len(P))
            for side, sx in (("l", 1), ("r", -1)):
                e = eyes[side]
                dx = (P[:, 0] - e[0]) * sx  # lateral outward > 0
                arch = e[1] + fc["brow_lift_m"] + 0.004 * np.cos(np.clip(dx / 0.03, -1.5, 1.5)) - 0.004
                inside = smoothstep(-0.026, -0.018, dx) * (1 - smoothstep(0.022, 0.03, dx))
                vert = 1 - smoothstep(fc["brow_half_m"] * 0.6, fc["brow_half_m"], np.abs(P[:, 1] - arch + 0.0015 * dx / 0.02))
                front = P[:, 2] > e[2] - 0.01
                brow = np.maximum(brow, inside * vert * front)
            strands = 0.5 + 0.5 * value_noise(P * np.array([300.0, 3000.0, 3000.0]), 7.0)
            bm = np.clip(brow * (0.55 + 0.6 * strands), 0, 1) * head * fc["brow_strength"]
            lin[ys, xs] = lin[ys, xs] * (1 - bm[:, None]) + np.array(fc["brow_color"]) * bm[:, None]
            height[ys, xs] += 0.00012 * bm * strands
            # Stubble shadow on the jaw, chin and upper lip.
            mouth_y = doc.pos[[doc.vid[v] for v in doc.part_verts["lips"]]][:, 1].mean()
            st_y = smoothstep(mouth_y + 0.03, mouth_y + 0.012, P[:, 1]) * smoothstep(mouth_y - 0.075, mouth_y - 0.04, P[:, 1])
            st_front = smoothstep(-0.02, 0.04, P[:, 2] - 0.0) * (np.abs(P[:, 0]) < 0.075)
            dots = 0.5 + 0.5 * value_noise(P * 2500.0, 9.0)
            sm = st_y * st_front * fc["stubble"] * (0.6 + 0.4 * dots) * head * (1 - lm)
            lin[ys, xs] = lin[ys, xs] * (1 - sm[:, None]) + np.array(fc["stubble_color"]) * sm[:, None]
            # Flush on the nose, the cheeks and the ears.
            flush = np.array([p == "nose" or str(p).startswith("ear") for p in parts]).astype(float)
            for side, sx in (("l", 1), ("r", -1)):
                c = eyes[side] + np.array([0.012 * sx, -0.03, 0.0])
                flush = np.maximum(flush, np.exp(-np.sum((P - c) ** 2, 1) / 0.018 ** 2) * (P[:, 2] > eyes[side][2] - 0.02))
            fm = flush * fc["flush"] * head
            lin[ys, xs] = lin[ys, xs] * (1 - fm[:, None]) + lin[ys, xs] * np.array(fc["flush_mult"]) * fm[:, None]
            # Irises: by the angle from each eyeball's front (+z).
            ir = L["iris"]
            for side in ("l", "r"):
                sel = parts == f"eyeball_{side}"
                if not sel.any():
                    continue
                d = P[sel] - eyes[side]
                d /= np.maximum(np.linalg.norm(d, axis=1, keepdims=True), 1e-9)
                s = np.sqrt(np.maximum(0, 1 - d[:, 2] ** 2)) * (d[:, 2] > 0) + (d[:, 2] <= 0) * 2.0
                iris = 1 - smoothstep(ir["iris_r"] - 0.02, ir["iris_r"], s)
                limbal = iris * smoothstep(ir["iris_r"] - 0.09, ir["iris_r"] - 0.01, s)
                pupil = 1 - smoothstep(ir["pupil_r"] - 0.015, ir["pupil_r"], s)
                fib = 0.5 + 0.5 * value_noise(np.stack([np.arctan2(d[:, 1], d[:, 0]) * 12, s * 30, np.zeros(len(s))], 1), 11.0)
                col = np.array(ir["color"]) * (0.7 + 0.6 * fib[:, None])
                c = lin[ys[sel], xs[sel]]
                c = c * (1 - iris[:, None]) + col * iris[:, None]
                c = c * (1 - 0.6 * limbal[:, None])
                c = c * (1 - pupil[:, None]) + np.array([0.01, 0.01, 0.012]) * pupil[:, None]
                lin[ys[sel], xs[sel]] = c
                rough[ys[sel], xs[sel]] = np.minimum(rough[ys[sel], xs[sel]], 0.12)

        # 3. Height to normal, through the texel size (tangent along +u, bitangent along +v).
        if np.any(height):
            gy, gx = np.gradient(height)
            sgn = L.get("normal_v_sign", 1.0)
            n = normal.astype(np.float64) / 127.5 - 1.0
            n[..., 0] -= gx / tm
            n[..., 1] -= sgn * gy / tm
            n[..., 2] = np.maximum(n[..., 2], 1e-3)
            n /= np.linalg.norm(n, axis=2, keepdims=True)
            normal = np.round((n * 0.5 + 0.5) * 255).astype(np.uint8)
        orm[..., 1] = np.round(np.clip(rough, 0, 1) * 255).astype(np.uint8)
        albedo = lin_to_srgb(lin)
        Image.fromarray(albedo).save(out / f"{atlas}_albedo.png")
        Image.fromarray(normal).save(out / f"{atlas}_normal.png")
        Image.fromarray(orm).save(out / f"{atlas}_orm.png")
        Image.fromarray(tint).save(out / f"{atlas}_tint_mask.png")
        met = orm[covered][:, 2]
        summary[atlas] = {"runs": [r["name"] for r in runs], "covered": round(float(covered.mean()), 3),
                          "metal_mid_share": round(float(((met > 10) & (met < 245)).mean()), 4),
                          "texel_mm_p50": round(float(np.median(tex_m[faces]) * 1000), 2)}
        print(json.dumps({atlas: summary[atlas]}), flush=True)
    (out / "legend.json").write_text(json.dumps(legend, indent=1))


if __name__ == "__main__":
    main()
