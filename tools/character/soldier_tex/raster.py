"""Rasterize a document's faces into UV space: per texel the face index and
its 3D position and normal (interpolated), for the map layers that the
recipe bake cannot know (garment seams, face features, ground dirt)."""

from __future__ import annotations

import numpy as np


def rasterize(doc, faces, uv, size, vnormals):
    """faces: list of face indices into doc.faces. uv: dict (face_id, vid) -> (u, v).
    Returns (face_idx int32 [-1 empty], pos float32 [size,size,3], nrm float32 [size,size,3])."""
    owner = np.full((size, size), -1, dtype=np.int32)
    pos = np.zeros((size, size, 3), dtype=np.float32)
    nrm = np.zeros((size, size, 3), dtype=np.float32)
    for k in faces:
        f = doc.faces[k]
        fid = doc.face_ids[k]
        idx = [doc.vid[v] for v in f]
        t = np.array([uv[(fid, v)] for v in f], dtype=np.float64) * size - 0.5
        P = doc.pos[idx]
        N = vnormals[idx]
        for i in range(1, len(f) - 1):
            tri = [0, i, i + 1]
            a, b, c = t[tri]
            x0 = max(int(np.floor(min(a[0], b[0], c[0]))), 0)
            x1 = min(int(np.ceil(max(a[0], b[0], c[0]))), size - 1)
            y0 = max(int(np.floor(min(a[1], b[1], c[1]))), 0)
            y1 = min(int(np.ceil(max(a[1], b[1], c[1]))), size - 1)
            if x1 < x0 or y1 < y0:
                continue
            xs, ys = np.meshgrid(np.arange(x0, x1 + 1), np.arange(y0, y1 + 1))
            den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
            if abs(den) < 1e-12:
                continue
            w0 = ((b[1] - c[1]) * (xs - c[0]) + (c[0] - b[0]) * (ys - c[1])) / den
            w1 = ((c[1] - a[1]) * (xs - c[0]) + (a[0] - c[0]) * (ys - c[1])) / den
            w2 = 1.0 - w0 - w1
            eps = -0.02
            inside = (w0 >= eps) & (w1 >= eps) & (w2 >= eps)
            if not inside.any():
                continue
            yy, xx = ys[inside], xs[inside]
            W = np.stack([w0[inside], w1[inside], w2[inside]], 1)
            owner[yy, xx] = k
            pos[yy, xx] = W @ P[tri]
            nn = W @ N[tri]
            nrm[yy, xx] = nn / np.maximum(np.linalg.norm(nn, axis=1, keepdims=True), 1e-9)
    return owner, pos, nrm


def segments(img_size, segs, labels=None):
    """Draw UV segments (list of ((u0,v0),(u1,v1),phase0,phase1)) into a
    mask, a phase image and a label image (labels[i] for segment i);
    returns (mask bool, phase float32, label int32)."""
    mask = np.zeros((img_size, img_size), dtype=bool)
    phase = np.zeros((img_size, img_size), dtype=np.float32)
    label = np.zeros((img_size, img_size), dtype=np.int32)
    for i, (p0, p1, f0, f1) in enumerate(segs):
        a = np.array(p0) * img_size - 0.5
        b = np.array(p1) * img_size - 0.5
        n = int(np.ceil(np.abs(b - a).max() * 2)) + 1
        s = np.linspace(0.0, 1.0, n)
        pts = a[None] + (b - a)[None] * s[:, None]
        xi = np.clip(np.round(pts[:, 0]).astype(int), 0, img_size - 1)
        yi = np.clip(np.round(pts[:, 1]).astype(int), 0, img_size - 1)
        mask[yi, xi] = True
        phase[yi, xi] = f0 + (f1 - f0) * s
        if labels is not None:
            label[yi, xi] = labels[i]
    return mask, phase, label
