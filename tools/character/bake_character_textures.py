#!/usr/bin/env python3
"""Anatomical skin/gear texture synthesizer and reference portrait projector.

Reads a Genos mesh document JSON (`--mesh`) plus optional baked ambient
occlusion (`--ao`) and curvature (`--curvature`) maps, and writes PBR albedo
(`--out-albedo`) and roughness (`--out-roughness`) textures in Vulkan UV
orientation (`v = 0` at top row `y = 0`).

Optionally projects orthographic front (`--front-ref`) and side (`--side-ref`)
reference portraits onto the head UV island using smooth normal-weighted
blending combined with AO and curvature shading.
"""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Dict, Iterable, List, Optional, Sequence, Tuple

import numpy as np
from PIL import Image


SKIN_TONES: Dict[str, Tuple[float, float, float]] = {
    "fair": (0.86, 0.72, 0.64),
    "neutral": (0.80, 0.64, 0.54),
    "tan": (0.71, 0.54, 0.43),
    "deep": (0.45, 0.31, 0.24),
}

CLOTH_KEYWORDS = (
    "cloth",
    "shirt",
    "pant",
    "trouser",
    "sleeve",
    "jacket",
    "vest",
    "pouch",
    "pack",
    "rig",
    "belt",
    "strap",
    "glove",
    "boot",
    "suede",
    "fabric",
    "uniform",
    "camo",
    "collar",
    "hat",
)

METAL_KEYWORDS = (
    "rifle",
    "gun",
    "metal",
    "barrel",
    "receiver",
    "mag",
    "buckle",
    "rail",
    "steel",
    "helmet",
    "nvg",
    "hardware",
    "clip",
    "zipper",
)

OPTIC_KEYWORDS = ("optic", "scope", "lens", "visor", "goggle", "glass")


def clamp01(x: np.ndarray) -> np.ndarray:
    return np.clip(x, 0.0, 1.0)


def smoothstep(edge0: float, edge1: float, x: np.ndarray) -> np.ndarray:
    diff = edge1 - edge0
    if abs(diff) < 1e-8:
        return (x >= edge1).astype(np.float32)
    t = clamp01((x - edge0) / diff)
    return (t * t * (3.0 - 2.0 * t)).astype(np.float32)


def load_mesh_doc(path: Path) -> dict:
    with path.open("r", encoding="utf-8") as fh:
        data = json.load(fh)
    if "mesh" in data and isinstance(data["mesh"], dict):
        return data["mesh"]
    return data


def parse_geometry(
    mesh: dict,
) -> Tuple[
    Dict[int, int],
    np.ndarray,
    List[Tuple[int, List[int]]],
    Dict[Tuple[int, int], Tuple[float, float]],
    Dict[str, set],
]:
    verts_raw = mesh.get("vertices", [])
    id_to_idx: Dict[int, int] = {}
    positions = np.zeros((len(verts_raw), 3), dtype=np.float64)
    for idx, row in enumerate(verts_raw):
        vid = int(row[0])
        id_to_idx[vid] = idx
        positions[idx] = (float(row[1]), float(row[2]), float(row[3]))

    faces: List[Tuple[int, List[int]]] = []
    for row in mesh.get("faces", []):
        fid = int(row[0])
        corners = [int(v) for v in row[1]]
        if len(corners) >= 3:
            faces.append((fid, corners))

    uv_lookup: Dict[Tuple[int, int], Tuple[float, float]] = {}
    for row in mesh.get("uvs", []):
        fid, vid = int(row[0]), int(row[1])
        uv_lookup[(fid, vid)] = (float(row[2]), float(row[3]))

    parts: Dict[str, set] = {}
    for part in mesh.get("parts", []):
        name = str(part.get("name", "")).strip()
        if name:
            parts[name] = {int(v) for v in part.get("vertices", [])}
    groups_obj = mesh.get("groups")
    if isinstance(groups_obj, dict):
        for entry in groups_obj.get("list", []):
            if isinstance(entry, list) and len(entry) >= 2:
                gname = str(entry[0]).strip()
                if gname and gname not in parts:
                    parts[gname] = {int(pair[0]) for pair in entry[1]}

    return id_to_idx, positions, faces, uv_lookup, parts


def compute_vertex_normals_and_curvature(
    positions: np.ndarray,
    id_to_idx: Dict[int, int],
    faces: Sequence[Tuple[int, List[int]]],
) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Compute smooth vertex normals, mean curvature (0..1), and proxy AO (0..1)."""
    n_verts = positions.shape[0]
    normals = np.zeros((n_verts, 3), dtype=np.float64)
    nbr_sum = np.zeros((n_verts, 3), dtype=np.float64)
    nbr_cnt = np.zeros(n_verts, dtype=np.float64)
    edge_len_sum = np.zeros(n_verts, dtype=np.float64)

    for _, corners in faces:
        idxs = [id_to_idx[v] for v in corners if v in id_to_idx]
        if len(idxs) < 3:
            continue
        pts = positions[idxs]
        # Newell polygon normal (area-weighted)
        nxt = np.roll(pts, -1, axis=0)
        fn = np.array(
            [
                np.sum((pts[:, 1] - nxt[:, 1]) * (pts[:, 2] + nxt[:, 2])),
                np.sum((pts[:, 2] - nxt[:, 2]) * (pts[:, 0] + nxt[:, 0])),
                np.sum((pts[:, 0] - nxt[:, 0]) * (pts[:, 1] + nxt[:, 1])),
            ],
            dtype=np.float64,
        )
        m = len(idxs)
        for k in range(m):
            a = idxs[k]
            b = idxs[(k + 1) % m]
            normals[a] += fn
            nbr_sum[a] += positions[b]
            nbr_sum[b] += positions[a]
            nbr_cnt[a] += 1.0
            nbr_cnt[b] += 1.0
            elen = float(np.linalg.norm(positions[b] - positions[a]))
            edge_len_sum[a] += elen
            edge_len_sum[b] += elen

    n_len = np.linalg.norm(normals, axis=1, keepdims=True)
    normals = np.where(n_len > 1e-12, normals / np.maximum(n_len, 1e-12), np.array([0.0, 1.0, 0.0]))

    safe_cnt = np.maximum(nbr_cnt, 1.0)
    mean_nbr = nbr_sum / safe_cnt[:, None]
    mean_edge = np.maximum(edge_len_sum / safe_cnt, 1e-6)
    # Positive dot((p - mean_nbr), N) => convex ridge; negative => concave crease.
    signed_curv = np.sum((positions - mean_nbr) * normals, axis=1) / mean_edge

    # Normalize curvature to [0, 1] with 0.5 neutral.
    curv_norm = clamp01(0.5 + signed_curv * 1.15)
    # Concavity proxy AO: creases & sockets darken smoothly while ridges stay bright.
    ao_proxy = clamp01(0.92 + signed_curv * 0.55)
    # Slight directional sky/chin occlusion term: under-chin / downward normals darken gently.
    ao_proxy = clamp01(ao_proxy * (0.86 + 0.14 * clamp01(normals[:, 1] * 0.5 + 0.5)))

    return normals, curv_norm, ao_proxy


def rasterize_uv_attributes(
    size: int,
    id_to_idx: Dict[int, int],
    positions: np.ndarray,
    normals: np.ndarray,
    curv: np.ndarray,
    ao_proxy: np.ndarray,
    faces: Sequence[Tuple[int, List[int]]],
    uv_lookup: Dict[Tuple[int, int], Tuple[float, float]],
    part_weights: Dict[str, np.ndarray],
) -> Tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray, Dict[str, np.ndarray]]:
    """Rasterize 3D positions, normals, curvature, AO, and part weights into UV space.

    Follows Vulkan UV convention: `v = 0` is top row `y = 0`, `v = 1` is bottom row `size - 1`.
    """
    pos_map = np.zeros((size, size, 3), dtype=np.float32)
    nrm_map = np.zeros((size, size, 3), dtype=np.float32)
    curv_map = np.full((size, size), 0.5, dtype=np.float32)
    ao_map = np.ones((size, size), dtype=np.float32)
    valid = np.zeros((size, size), dtype=bool)
    p_maps: Dict[str, np.ndarray] = {
        k: np.zeros((size, size), dtype=np.float32) for k in part_weights
    }

    scale_px = float(size - 1)
    for fid, corners in faces:
        uvs = []
        idxs = []
        ok = True
        for vid in corners:
            uv = uv_lookup.get((fid, vid))
            vidx = id_to_idx.get(vid)
            if uv is None or vidx is None:
                ok = False
                break
            uvs.append((uv[0] * scale_px, uv[1] * scale_px))
            idxs.append(vidx)
        if not ok:
            continue

        # Fan polygon into triangles
        for k in range(1, len(idxs) - 1):
            i0, i1, i2 = idxs[0], idxs[k], idxs[k + 1]
            x0, y0 = uvs[0]
            x1, y1 = uvs[k]
            x2, y2 = uvs[k + 1]

            min_x = max(0, int(math.floor(min(x0, x1, x2))))
            max_x = min(size - 1, int(math.ceil(max(x0, x1, x2))))
            min_y = max(0, int(math.floor(min(y0, y1, y2))))
            max_y = min(size - 1, int(math.ceil(max(y0, y1, y2))))
            if min_x > max_x or min_y > max_y:
                continue

            denom = (y1 - y2) * (x0 - x2) + (x2 - x1) * (y0 - y2)
            if abs(denom) < 1e-10:
                continue
            inv_d = 1.0 / denom

            xs = np.arange(min_x, max_x + 1, dtype=np.float64)[None, :]
            ys = np.arange(min_y, max_y + 1, dtype=np.float64)[:, None]
            w0 = ((y1 - y2) * (xs - x2) + (x2 - x1) * (ys - y2)) * inv_d
            w1 = ((y2 - y0) * (xs - x2) + (x0 - x2) * (ys - y2)) * inv_d
            w2 = 1.0 - w0 - w1

            eps = -1e-4
            inside = (w0 >= eps) & (w1 >= eps) & (w2 >= eps)
            if not np.any(inside):
                continue

            sub_valid = valid[min_y : max_y + 1, min_x : max_x + 1]
            sub_valid[inside] = True

            b0 = w0[inside]
            b1 = w1[inside]
            b2 = w2[inside]

            sub_pos = pos_map[min_y : max_y + 1, min_x : max_x + 1]
            sub_pos[inside] = (
                b0[:, None] * positions[i0]
                + b1[:, None] * positions[i1]
                + b2[:, None] * positions[i2]
            ).astype(np.float32)

            sub_nrm = nrm_map[min_y : max_y + 1, min_x : max_x + 1]
            n_interp = (
                b0[:, None] * normals[i0]
                + b1[:, None] * normals[i1]
                + b2[:, None] * normals[i2]
            )
            nl = np.linalg.norm(n_interp, axis=1, keepdims=True)
            n_interp = np.where(nl > 1e-12, n_interp / np.maximum(nl, 1e-12), np.array([0.0, 1.0, 0.0]))
            sub_nrm[inside] = n_interp.astype(np.float32)

            curv_map[min_y : max_y + 1, min_x : max_x + 1][inside] = (
                b0 * curv[i0] + b1 * curv[i1] + b2 * curv[i2]
            ).astype(np.float32)
            ao_map[min_y : max_y + 1, min_x : max_x + 1][inside] = (
                b0 * ao_proxy[i0] + b1 * ao_proxy[i1] + b2 * ao_proxy[i2]
            ).astype(np.float32)

            for pname, arr in part_weights.items():
                val = b0 * arr[i0] + b1 * arr[i1] + b2 * arr[i2]
                p_maps[pname][min_y : max_y + 1, min_x : max_x + 1][inside] = val.astype(np.float32)

    return pos_map, nrm_map, curv_map, ao_map, valid, p_maps


def dilate_padding(img: np.ndarray, valid: np.ndarray, pixels: int = 12) -> np.ndarray:
    """Pad UV island borders outward by `pixels` iterations to eliminate mip seams."""
    out = img.copy()
    mask = valid.copy()
    is_rgb = out.ndim == 3
    for _ in range(pixels):
        if np.all(mask):
            break
        acc = np.zeros_like(out, dtype=np.float32)
        cnt = np.zeros(mask.shape, dtype=np.float32)
        for dy, dx in ((-1, 0), (1, 0), (0, -1), (0, 1)):
            src_m = np.roll(np.roll(mask, dy, axis=0), dx, axis=1)
            if dy == -1:
                src_m[-1, :] = False
            elif dy == 1:
                src_m[0, :] = False
            if dx == -1:
                src_m[:, -1] = False
            elif dx == 1:
                src_m[:, 0] = False
            src_v = np.roll(np.roll(out, dy, axis=0), dx, axis=1)
            if is_rgb:
                acc += np.where(src_m[:, :, None], src_v, 0.0)
            else:
                acc += np.where(src_m, src_v, 0.0)
            cnt += src_m.astype(np.float32)
        fill = (~mask) & (cnt > 0)
        if not np.any(fill):
            break
        if is_rgb:
            out[fill] = acc[fill] / cnt[fill, None]
        else:
            out[fill] = acc[fill] / cnt[fill]
        mask[fill] = True
    return out


def value_noise_3d(pos: np.ndarray, freq: float, seed: int = 1337) -> np.ndarray:
    """Deterministic trilinear 3D value noise in [0, 1] with zero UV seam."""
    p = pos * freq
    i0 = np.floor(p).astype(np.int64)
    f = p - i0
    u = f * f * (3.0 - 2.0 * f)

    def h3(ix: np.ndarray, iy: np.ndarray, iz: np.ndarray) -> np.ndarray:
        n = (
            ix * 374761393
            + iy * 668265263
            + iz * 2147483647
            + seed * 1274126177
        ) & 0xFFFFFFFF
        n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
        n = n ^ (n >> 16)
        return (n & 0xFFFFFF).astype(np.float32) / float(0x1000000)

    c000 = h3(i0[..., 0], i0[..., 1], i0[..., 2])
    c100 = h3(i0[..., 0] + 1, i0[..., 1], i0[..., 2])
    c010 = h3(i0[..., 0], i0[..., 1] + 1, i0[..., 2])
    c110 = h3(i0[..., 0] + 1, i0[..., 1] + 1, i0[..., 2])
    c001 = h3(i0[..., 0], i0[..., 1], i0[..., 2] + 1)
    c101 = h3(i0[..., 0] + 1, i0[..., 1], i0[..., 2] + 1)
    c011 = h3(i0[..., 0], i0[..., 1] + 1, i0[..., 2] + 1)
    c111 = h3(i0[..., 0] + 1, i0[..., 1] + 1, i0[..., 2] + 1)

    ux, uy, uz = u[..., 0], u[..., 1], u[..., 2]
    c00 = c000 * (1.0 - ux) + c100 * ux
    c10 = c010 * (1.0 - ux) + c110 * ux
    c01 = c001 * (1.0 - ux) + c101 * ux
    c11 = c011 * (1.0 - ux) + c111 * ux
    c0 = c00 * (1.0 - uy) + c10 * uy
    c1 = c01 * (1.0 - uy) + c11 * uy
    return c0 * (1.0 - uz) + c1 * uz


def load_grayscale_map(path: Path, size: int) -> np.ndarray:
    img = Image.open(path).convert("L").resize((size, size), Image.Resampling.BILINEAR)
    return np.asarray(img, dtype=np.float32) / 255.0


def load_rgb_image(path: Path) -> np.ndarray:
    img = Image.open(path).convert("RGB")
    return np.asarray(img, dtype=np.float32) / 255.0


def sample_bilinear(img: np.ndarray, u: np.ndarray, v: np.ndarray) -> np.ndarray:
    h, w = img.shape[:2]
    x = clamp01(u) * (w - 1)
    y = clamp01(v) * (h - 1)
    x0 = np.floor(x).astype(np.int32)
    y0 = np.floor(y).astype(np.int32)
    x1 = np.minimum(x0 + 1, w - 1)
    y1 = np.minimum(y0 + 1, h - 1)
    fx = (x - x0)[..., None]
    fy = (y - y0)[..., None]
    c00 = img[y0, x0]
    c10 = img[y0, x1]
    c01 = img[y1, x0]
    c11 = img[y1, x1]
    return (c00 * (1.0 - fx) + c10 * fx) * (1.0 - fy) + (c01 * (1.0 - fx) + c11 * fx) * fy


def part_centroid(positions: np.ndarray, id_to_idx: Dict[int, int], vids: Iterable[int]) -> Optional[np.ndarray]:
    idxs = [id_to_idx[v] for v in vids if v in id_to_idx]
    if not idxs:
        return None
    return np.mean(positions[idxs], axis=0)


def part_bounds(positions: np.ndarray, id_to_idx: Dict[int, int], vids: Iterable[int]) -> Optional[Tuple[np.ndarray, np.ndarray]]:
    idxs = [id_to_idx[v] for v in vids if v in id_to_idx]
    if not idxs:
        return None
    pts = positions[idxs]
    return np.min(pts, axis=0), np.max(pts, axis=0)


def synthesize_textures(
    size: int,
    positions: np.ndarray,
    id_to_idx: Dict[int, int],
    pos_map: np.ndarray,
    nrm_map: np.ndarray,
    ao_map: np.ndarray,
    curv_map: np.ndarray,
    valid: np.ndarray,
    parts: Dict[str, set],
    p_maps: Dict[str, np.ndarray],
    skin_tone: str,
    stubble_strength: float,
    front_ref_path: Optional[Path],
    side_ref_path: Optional[Path],
    ref_strength: float,
) -> Tuple[np.ndarray, np.ndarray]:
    base_rgb = np.array(SKIN_TONES.get(skin_tone, SKIN_TONES["neutral"]), dtype=np.float32)

    # Determine head bounding frame (from `head` part if present, else whole mesh).
    head_vids = parts.get("head") or set(id_to_idx.keys())
    hb = part_bounds(positions, id_to_idx, head_vids)
    assert hb is not None
    h_min, h_max = hb
    h_size = np.maximum(h_max - h_min, 1e-4)
    h_center = 0.5 * (h_min + h_max)
    head_scale = float(h_size[1])  # ~0.24 m for adult head

    # Detect facial landmark centers directly from mesh parts (scale-invariant!).
    eye_l_c = part_centroid(positions, id_to_idx, parts.get("eye_l_rim", ()))
    eye_r_c = part_centroid(positions, id_to_idx, parts.get("eye_r_rim", ()))
    nose_c = part_centroid(positions, id_to_idx, parts.get("nose", ()))
    lips_c = part_centroid(positions, id_to_idx, parts.get("lips", ()))

    has_head_landmarks = eye_l_c is not None and eye_r_c is not None and lips_c is not None

    # 3D multi-scale deterministic skin micro-detail (seamless across UV cuts!).
    n_broad = value_noise_3d(pos_map, 28.0 / max(head_scale, 0.05), seed=11)
    n_med = value_noise_3d(pos_map, 95.0 / max(head_scale, 0.05), seed=29)
    n_pore = value_noise_3d(pos_map, 280.0 / max(head_scale, 0.05), seed=73)
    micro_var = (n_broad - 0.5) * 0.045 + (n_med - 0.5) * 0.025 + (n_pore - 0.5) * 0.018

    albedo = np.zeros((size, size, 3), dtype=np.float32)
    albedo[:] = base_rgb[None, None, :]
    # Subtle warm/cool melanin + capillary mottling
    albedo[..., 0] += micro_var * 1.15
    albedo[..., 1] += micro_var * 0.90
    albedo[..., 2] += micro_var * 0.78

    roughness = np.full((size, size), 0.56, dtype=np.float32) + (n_pore - 0.5) * 0.06

    # Local 3D coordinates relative to head center & height.
    px = pos_map[..., 0]
    py = pos_map[..., 1]
    pz = pos_map[..., 2]
    nx = nrm_map[..., 0]
    ny = nrm_map[..., 1]
    nz = nrm_map[..., 2]

    if has_head_landmarks:
        assert eye_l_c is not None and eye_r_c is not None and lips_c is not None
        eye_y = 0.5 * float(eye_l_c[1] + eye_r_c[1])
        eye_x_abs = 0.5 * abs(float(eye_l_c[0] - eye_r_c[0]))
        eye_z = 0.5 * float(eye_l_c[2] + eye_r_c[2])
        lip_y = float(lips_c[1])
        lip_z = float(lips_c[2])
        nose_tip_y = float(nose_c[1]) if nose_c is not None else 0.5 * (eye_y + lip_y)
        nose_tip_z = float(nose_c[2]) if nose_c is not None else eye_z + 0.02 * head_scale

        # Head-local mask so dressed body parts don't get facial blush.
        head_mask = p_maps.get("head", np.ones((size, size), dtype=np.float32))
        front_face = smoothstep(-0.15, 0.35, nz) * head_mask

        # 1. Anatomical facial skin color zones:
        # Warm rosy-peach across cheeks, nose tip/bridge, and ears.
        cheek_dist = np.sqrt(
            ((np.abs(px) - eye_x_abs * 1.25) / (0.14 * head_scale)) ** 2
            + ((py - (eye_y - 0.10 * head_scale)) / (0.11 * head_scale)) ** 2
        )
        cheek_warm = np.exp(-cheek_dist * cheek_dist) * front_face

        nose_dist = np.sqrt(
            (px / (0.075 * head_scale)) ** 2
            + ((py - nose_tip_y) / (0.11 * head_scale)) ** 2
        )
        nose_warm = np.exp(-nose_dist * nose_dist) * smoothstep(0.1, 0.6, nz) * head_mask

        ear_warm = (
            smoothstep(0.28 * head_scale, 0.34 * head_scale, np.abs(px))
            * smoothstep(lip_y, eye_y, py)
            * smoothstep(eye_y + 0.14 * head_scale, eye_y + 0.04 * head_scale, py)
            * head_mask
        )

        # Warm golden forehead band
        forehead_mask = (
            smoothstep(eye_y + 0.06 * head_scale, eye_y + 0.16 * head_scale, py)
            * smoothstep(0.0, 0.5, nz)
            * head_mask
        )

        # Cooler olive-slate in eye sockets, temples, and under jaw/chin.
        socket_l = np.sqrt(
            ((px - eye_x_abs) / (0.085 * head_scale)) ** 2
            + ((py - eye_y) / (0.055 * head_scale)) ** 2
        )
        socket_r = np.sqrt(
            ((px + eye_x_abs) / (0.085 * head_scale)) ** 2
            + ((py - eye_y) / (0.055 * head_scale)) ** 2
        )
        socket_cool = (np.exp(-socket_l * socket_l) + np.exp(-socket_r * socket_r)) * front_face
        temple_cool = (
            smoothstep(eye_x_abs * 1.35, eye_x_abs * 2.1, np.abs(px))
            * smoothstep(eye_y - 0.02 * head_scale, eye_y + 0.08 * head_scale, py)
            * smoothstep(eye_y + 0.24 * head_scale, eye_y + 0.14 * head_scale, py)
            * head_mask
        )
        under_jaw_cool = (
            smoothstep(lip_y - 0.04 * head_scale, lip_y - 0.18 * head_scale, py)
            * smoothstep(0.15, -0.55, ny)
            * head_mask
        )

        rosy = np.array([0.86, 0.46, 0.40], dtype=np.float32)
        golden = np.array([0.86, 0.72, 0.56], dtype=np.float32)
        olive_slate = np.array([0.52, 0.49, 0.46], dtype=np.float32)

        warm_w = clamp01(cheek_warm * 0.24 + nose_warm * 0.22 + ear_warm * 0.18)
        albedo = albedo * (1.0 - warm_w[..., None]) + rosy * warm_w[..., None]
        fh_w = clamp01(forehead_mask * 0.12)
        albedo = albedo * (1.0 - fh_w[..., None]) + golden * fh_w[..., None]
        cool_w = clamp01(socket_cool * 0.20 + temple_cool * 0.16 + under_jaw_cool * 0.24)
        albedo = albedo * (1.0 - cool_w[..., None]) + olive_slate * cool_w[..., None]

        # Lower roughness on oily T-zone (nose tip/bridge, brow highlight, cheekbones)
        tzone = clamp01(nose_warm * 0.85 + forehead_mask * 0.45 + cheek_warm * 0.35)
        roughness = roughness - 0.13 * tzone

        # 2. Feathered natural eyebrows arching over the supraorbital brow ridge.
        brow_base_y = eye_y + 0.072 * head_scale
        dx_eye = np.abs(px) - eye_x_abs
        # Natural arch: peaks slightly lateral to eye center, tapers at inner & outer tail.
        brow_arch_y = (
            brow_base_y
            + 0.012 * head_scale * np.exp(-((dx_eye - 0.015 * head_scale) / (0.055 * head_scale)) ** 2)
            - 0.016 * head_scale * clamp01((dx_eye - 0.04 * head_scale) / (0.06 * head_scale)) ** 1.4
        )
        brow_half_h = (0.016 * head_scale) * (
            1.0 - 0.45 * clamp01(np.abs(dx_eye) / (0.085 * head_scale))
        )
        in_brow_x = smoothstep(0.095 * head_scale, 0.055 * head_scale, np.abs(dx_eye)) * smoothstep(
            0.025 * head_scale, 0.048 * head_scale, np.abs(px)
        )
        in_brow_y = np.exp(-((py - brow_arch_y) / np.maximum(brow_half_h, 1e-4)) ** 2)
        # Fine diagonal hair fiber streaks in 3D space!
        fiber_coord = np.stack(
            [
                px * 2.2 + py * np.sign(px) * 0.9,
                py * 0.35,
                pz * 1.5,
            ],
            axis=-1,
        )
        brow_hairs = smoothstep(0.28, 0.78, value_noise_3d(fiber_coord, 260.0 / head_scale, seed=409))
        brow_mask = clamp01(in_brow_x * in_brow_y * (0.45 + 0.55 * brow_hairs) * front_face)
        brow_color = np.array([0.16, 0.12, 0.09], dtype=np.float32)
        albedo = albedo * (1.0 - brow_mask[..., None] * 0.85) + brow_color * (brow_mask[..., None] * 0.85)
        roughness = roughness * (1.0 - brow_mask) + 0.72 * brow_mask

        # 3. Subtle natural vermilion lips + crisp mouth parting line darkening.
        lips_part = p_maps.get("lips", np.zeros((size, size), dtype=np.float32))
        lip_x_falloff = smoothstep(0.13 * head_scale, 0.09 * head_scale, np.abs(px))
        lip_y_dist = np.abs(py - lip_y)
        lip_zone = clamp01(lips_part * lip_x_falloff * smoothstep(0.055 * head_scale, 0.018 * head_scale, lip_y_dist))
        vermilion = np.array([0.66, 0.36, 0.34], dtype=np.float32)
        albedo = albedo * (1.0 - lip_zone[..., None] * 0.52) + vermilion * (lip_zone[..., None] * 0.52)
        # Mouth parting line crease
        parting_line = (
            lip_zone
            * np.exp(-((py - lip_y) / (0.0085 * head_scale)) ** 2)
            * smoothstep(0.65, 0.25, curv_map)
        )
        albedo *= 1.0 - 0.55 * parting_line[..., None]
        roughness = roughness * (1.0 - lip_zone) + 0.38 * lip_zone

        # 4. Crisp Eyeballs (sclera, limbal ring, radial iris, pupil, catchlight) + upper lashline!
        eye_rim_map = clamp01(
            p_maps.get("eye_l_rim", np.zeros((size, size), dtype=np.float32))
            + p_maps.get("eye_r_rim", np.zeros((size, size), dtype=np.float32))
        )
        for sign_x in (1.0, -1.0):
            ecx = sign_x * eye_x_abs
            edx = px - ecx
            edy = py - eye_y
            # Almond eye aperture behind the lid rims
            almond_r = np.sqrt((edx / (0.044 * head_scale)) ** 2 + (edy / (0.020 * head_scale)) ** 2)
            eyeball_mask = (
                smoothstep(1.05, 0.78, almond_r)
                * smoothstep(0.65, 0.10, eye_rim_map)
                * smoothstep(eye_z - 0.03 * head_scale, eye_z - 0.002 * head_scale, pz)
                * front_face
            )
            r_iris = np.sqrt(edx * edx + edy * edy) / (0.022 * head_scale)
            angle = np.arctan2(edy, edx)
            # Sclera with subtle warm inner-corner vascular tint + upper-lid shadow
            sclera = np.zeros((size, size, 3), dtype=np.float32)
            sclera[:] = np.array([0.90, 0.87, 0.85], dtype=np.float32)
            inner_pink = smoothstep(0.022 * head_scale, 0.042 * head_scale, -sign_x * edx)
            sclera = sclera * (1.0 - 0.28 * inner_pink[..., None]) + np.array([0.82, 0.54, 0.52], dtype=np.float32) * (0.28 * inner_pink[..., None])

            # Iris radial fibers (natural slate-hazel)
            fibers = 0.5 + 0.5 * np.sin(angle * 28.0 + r_iris * 6.0) * 0.5 + 0.25 * np.cos(angle * 47.0)
            iris_outer = np.array([0.14, 0.21, 0.23], dtype=np.float32)
            iris_inner = np.array([0.38, 0.34, 0.22], dtype=np.float32)
            iris_t = clamp01((r_iris - 0.36) / 0.58)
            iris_col = (
                iris_inner * (1.0 - iris_t[..., None])
                + iris_outer * iris_t[..., None]
            ) * (0.82 + 0.28 * fibers[..., None])
            # Dark limbal ring around iris edge
            limbal = np.exp(-((r_iris - 0.96) / 0.12) ** 2)
            iris_col *= 1.0 - 0.55 * limbal[..., None]

            iris_mask = smoothstep(1.04, 0.92, r_iris)
            pupil_mask = smoothstep(0.42, 0.30, r_iris)
            eye_col = sclera * (1.0 - iris_mask[..., None]) + iris_col * iris_mask[..., None]
            eye_col = eye_col * (1.0 - pupil_mask[..., None]) + np.array([0.03, 0.03, 0.035], dtype=np.float32) * pupil_mask[..., None]

            # Upper eyelid cast shadow over top of eyeball
            lid_shadow = smoothstep(-0.002 * head_scale, 0.018 * head_scale, edy)
            eye_col *= 1.0 - 0.42 * lid_shadow[..., None]

            # Crisp upper-left studio catchlight
            cl_dx = (edx + 0.006 * head_scale) / (0.0055 * head_scale)
            cl_dy = (edy - 0.006 * head_scale) / (0.0055 * head_scale)
            catchlight = np.exp(-(cl_dx * cl_dx + cl_dy * cl_dy))
            eye_col = clamp01(eye_col + catchlight[..., None] * 0.85)

            albedo = albedo * (1.0 - eyeball_mask[..., None]) + eye_col * eyeball_mask[..., None]
            roughness = roughness * (1.0 - eyeball_mask) + 0.12 * eyeball_mask

            # Crisp dark lashline right along the upper eyelid margin
            lash_r = np.sqrt((edx / (0.056 * head_scale)) ** 2 + ((edy - 0.016 * head_scale) / (0.012 * head_scale)) ** 2)
            lash_mask = (
                np.exp(-((lash_r - 0.85) / 0.25) ** 2)
                * smoothstep(0.0, 0.012 * head_scale, edy)
                * eye_rim_map
                * front_face
            )
            albedo *= 1.0 - 0.52 * lash_mask[..., None]

        # 5. Optional subtle facial stubble along jaw, chin, and upper lip.
        if stubble_strength > 1e-4:
            jaw_zone = (
                smoothstep(lip_y + 0.045 * head_scale, lip_y - 0.01 * head_scale, py)
                * smoothstep(lip_y - 0.24 * head_scale, lip_y - 0.13 * head_scale, py)
                * smoothstep(0.27 * head_scale, 0.14 * head_scale, np.abs(px))
                * smoothstep(-0.1, 0.4, nz)
                * (1.0 - lip_zone)
                * head_mask
            )
            follicle = smoothstep(0.52, 0.88, value_noise_3d(pos_map, 420.0 / head_scale, seed=911))
            stubble = clamp01(jaw_zone * stubble_strength * (0.35 + 0.65 * follicle))
            stubble_col = np.array([0.24, 0.22, 0.20], dtype=np.float32)
            albedo = albedo * (1.0 - stubble[..., None] * 0.42) + stubble_col * (stubble[..., None] * 0.42)
            roughness = roughness * (1.0 - stubble * 0.5) + 0.72 * (stubble * 0.5)

        # 6. Optional orthographic front & side portrait reference projection (P4.3).
        if (front_ref_path is not None or side_ref_path is not None) and ref_strength > 1e-4:
            ref_accum = np.zeros_like(albedo)
            ref_w = np.zeros((size, size), dtype=np.float32)
            if front_ref_path is not None:
                front_img = load_rgb_image(front_ref_path)
                # Front view: u = (x - x_min) / x_span, v = 1 - (y - y_min) / y_span (Vulkan v=0 top!)
                u_f = (px - h_min[0]) / h_size[0]
                v_f = 1.0 - (py - h_min[1]) / h_size[1]
                wf = clamp01(nz) ** 2 * head_mask
                ref_accum += sample_bilinear(front_img, u_f, v_f) * wf[..., None]
                ref_w += wf
            if side_ref_path is not None:
                side_img = load_rgb_image(side_ref_path)
                # Side view (+Z nose toward left or right): u = (z_max - z) / z_span, v = 1 - (y - y_min) / y_span
                u_s = (h_max[2] - pz) / h_size[2]
                v_s = 1.0 - (py - h_min[1]) / h_size[1]
                ws = clamp01(np.abs(nx)) ** 2 * head_mask
                ref_accum += sample_bilinear(side_img, u_s, v_s) * ws[..., None]
                ref_w += ws
            proj_mask = smoothstep(0.05, 0.35, ref_w) * float(np.clip(ref_strength, 0.0, 1.0))
            proj_rgb = ref_accum / np.maximum(ref_w[..., None], 1e-5)
            # Keep procedural eyes crisp when projecting a portrait.
            eye_preserve = smoothstep(0.18, 0.30, roughness)
            blend = proj_mask * eye_preserve
            albedo = albedo * (1.0 - blend[..., None]) + proj_rgb * blend[..., None]

    # 7. Cloth / suede, gunmetal, and optics material zones (for full character assets!).
    cloth_mask = p_maps.get("_cloth", np.zeros((size, size), dtype=np.float32))
    metal_mask = p_maps.get("_metal", np.zeros((size, size), dtype=np.float32))
    optic_mask = p_maps.get("_optic", np.zeros((size, size), dtype=np.float32))

    if np.any(cloth_mask > 0.01):
        weave = (
            value_noise_3d(pos_map, 320.0, seed=503) * 0.6
            + value_noise_3d(pos_map, 120.0, seed=509) * 0.4
            - 0.5
        )
        cloth_col = np.array([0.36, 0.35, 0.30], dtype=np.float32)[None, None, :] + weave[..., None] * 0.07
        # Subtle worn-edge highlight along cloth folds
        fold_wear = smoothstep(0.55, 0.85, curv_map)
        cloth_col = clamp01(cloth_col + fold_wear[..., None] * 0.05)
        m = clamp01(cloth_mask)
        albedo = albedo * (1.0 - m[..., None]) + cloth_col * m[..., None]
        cloth_rough = clamp01(0.84 + weave * 0.08 - fold_wear * 0.06)
        roughness = roughness * (1.0 - m) + cloth_rough * m

    if np.any(metal_mask > 0.01):
        scratches = value_noise_3d(pos_map, 240.0, seed=607) - 0.5
        edge_wear = smoothstep(0.57, 0.86, curv_map)
        gunmetal = np.array([0.16, 0.17, 0.19], dtype=np.float32)
        worn_steel = np.array([0.48, 0.50, 0.53], dtype=np.float32)
        metal_col = (
            gunmetal * (1.0 - edge_wear[..., None] * 0.72)
            + worn_steel * (edge_wear[..., None] * 0.72)
            + scratches[..., None] * 0.03
        )
        metal_rough = clamp01(0.39 - edge_wear * 0.14 + (1.0 - ao_map) * 0.18 + scratches * 0.06)
        m = clamp01(metal_mask)
        albedo = albedo * (1.0 - m[..., None]) + clamp01(metal_col) * m[..., None]
        roughness = roughness * (1.0 - m) + metal_rough * m

    if np.any(optic_mask > 0.01):
        lens_col = np.array([0.05, 0.10, 0.09], dtype=np.float32)
        m = clamp01(optic_mask)
        albedo = albedo * (1.0 - m[..., None]) + lens_col * m[..., None]
        roughness = roughness * (1.0 - m) + 0.12 * m

    # 8. AO-driven anatomical crevice darkening (warm reddish-brown SSS occlusion on skin,
    #    neutral grime occlusion on gear) + curvature micro-relief shading!
    gear_mask = clamp01(cloth_mask + metal_mask + optic_mask)
    ao_clamped = clamp01(ao_map)
    # Warm subsurface occlusion tint on skin crevices (nostrils, lid creases, ear hollows).
    skin_ao = np.stack(
        [
            0.30 + 0.70 * ao_clamped,
            0.22 + 0.78 * (ao_clamped ** 1.12),
            0.20 + 0.80 * (ao_clamped ** 1.18),
        ],
        axis=-1,
    )
    gear_ao = (0.25 + 0.75 * ao_clamped)[..., None]
    ao_tint = skin_ao * (1.0 - gear_mask[..., None]) + gear_ao * gear_mask[..., None]

    # Gentle curvature cavity/ridge boost
    curv_mod = 0.93 + 0.14 * clamp01(curv_map)
    albedo = clamp01(albedo * ao_tint * curv_mod[..., None])
    roughness = clamp01(roughness)

    # Pad UV island gutters cleanly so mipmaps never bleed black seams.
    albedo = dilate_padding(albedo, valid, pixels=14)
    roughness = dilate_padding(roughness, valid, pixels=14)
    return albedo, roughness


def build_part_weights(
    n_verts: int, id_to_idx: Dict[int, int], parts: Dict[str, set]
) -> Dict[str, np.ndarray]:
    weights: Dict[str, np.ndarray] = {}
    cloth = np.zeros(n_verts, dtype=np.float64)
    metal = np.zeros(n_verts, dtype=np.float64)
    optic = np.zeros(n_verts, dtype=np.float64)

    for name, vids in parts.items():
        arr = np.zeros(n_verts, dtype=np.float64)
        for v in vids:
            idx = id_to_idx.get(v)
            if idx is not None:
                arr[idx] = 1.0
        weights[name] = arr
        low = name.lower()
        if any(k in low for k in OPTIC_KEYWORDS):
            optic = np.maximum(optic, arr)
        elif any(k in low for k in METAL_KEYWORDS):
            metal = np.maximum(metal, arr)
        elif any(k in low for k in CLOTH_KEYWORDS):
            cloth = np.maximum(cloth, arr)

    weights["_cloth"] = cloth
    weights["_metal"] = metal
    weights["_optic"] = optic
    return weights


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Synthesize anatomical skin/gear PBR albedo and roughness textures from a Genos mesh document."
    )
    parser.add_argument("--mesh", required=True, type=Path, help="Input Genos mesh JSON path.")
    parser.add_argument("--ao", type=Path, default=None, help="Optional baked ambient occlusion PNG.")
    parser.add_argument("--curvature", type=Path, default=None, help="Optional baked curvature PNG (0.5 neutral).")
    parser.add_argument("--size", type=int, default=1024, help="Output square texture resolution in pixels (default: 1024).")
    parser.add_argument("--out-albedo", required=True, type=Path, help="Output sRGB albedo PNG path.")
    parser.add_argument("--out-roughness", required=True, type=Path, help="Output grayscale roughness PNG path.")
    parser.add_argument("--front-ref", type=Path, default=None, help="Optional orthographic front portrait reference image.")
    parser.add_argument("--side-ref", type=Path, default=None, help="Optional orthographic side portrait reference image.")
    parser.add_argument("--ref-strength", type=float, default=0.65, help="Blend weight [0..1] for reference projection (default: 0.65).")
    parser.add_argument("--stubble", type=float, default=0.25, help="Facial stubble intensity [0..1] (default: 0.25).")
    parser.add_argument(
        "--skin-tone",
        choices=sorted(SKIN_TONES.keys()),
        default="neutral",
        help="Base skin tone preset (default: neutral).",
    )
    return parser.parse_args(argv)


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = parse_args(argv)
    if args.size < 64 or args.size > 4096:
        raise SystemExit(f"--size must be between 64 and 4096, got {args.size}")

    mesh = load_mesh_doc(args.mesh)
    id_to_idx, positions, faces, uv_lookup, parts = parse_geometry(mesh)
    if positions.shape[0] == 0 or not faces:
        raise SystemExit(f"Mesh {args.mesh} has no geometry")
    if not uv_lookup:
        raise SystemExit(f"Mesh {args.mesh} has no UVs")

    normals, curv_v, ao_v = compute_vertex_normals_and_curvature(positions, id_to_idx, faces)
    part_weights = build_part_weights(positions.shape[0], id_to_idx, parts)

    pos_map, nrm_map, curv_rast, ao_rast, valid, p_maps = rasterize_uv_attributes(
        args.size,
        id_to_idx,
        positions,
        normals,
        curv_v,
        ao_v,
        faces,
        uv_lookup,
        part_weights,
    )

    ao_map = load_grayscale_map(args.ao, args.size) if args.ao is not None else ao_rast
    curv_map = load_grayscale_map(args.curvature, args.size) if args.curvature is not None else curv_rast

    albedo, roughness = synthesize_textures(
        size=args.size,
        positions=positions,
        id_to_idx=id_to_idx,
        pos_map=pos_map,
        nrm_map=nrm_map,
        ao_map=ao_map,
        curv_map=curv_map,
        valid=valid,
        parts=parts,
        p_maps=p_maps,
        skin_tone=args.skin_tone,
        stubble_strength=float(np.clip(args.stubble, 0.0, 1.0)),
        front_ref_path=args.front_ref,
        side_ref_path=args.side_ref,
        ref_strength=args.ref_strength,
    )

    args.out_albedo.parent.mkdir(parents=True, exist_ok=True)
    args.out_roughness.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray((clamp01(albedo) * 255.0 + 0.5).astype(np.uint8), mode="RGB").save(args.out_albedo)
    Image.fromarray((clamp01(roughness) * 255.0 + 0.5).astype(np.uint8), mode="L").save(args.out_roughness)

    coverage = float(np.mean(valid)) * 100.0
    print(
        f"Baked {args.size}x{args.size} textures for {args.mesh.name} "
        f"(UV coverage {coverage:.1f}%): {args.out_albedo}, {args.out_roughness}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
