"""The bound soldier's skin, posed by linear blend, for silhouette gates.

`load(gmesh, mesh_do, work)` reads the bound body (vertices, weights, faces)
once and caches it as `skin.npz` in `work`. `hump(skin, w)` measures how far
the skin of the upper back and the right shoulder moves out of the body, in
the chest's frame: a shoulder pushed up and forward, or a neck bent far
forward, makes a hump behind the right shoulder in a side view.
"""
import json
import os
import shutil
import subprocess

import numpy as np

# The skin the hump gate reads: the back of the neck, the upper back and the
# right shoulder's top and back, at rest (m). Its normal points back or up.
REGION = {"x": (-0.22, 0.06), "y": (1.36, 1.60), "z": (-0.20, 0.0)}


def load(gmesh, mesh_do, work):
    path = os.path.join(work, "skin.npz")
    if os.path.exists(path):
        z = np.load(path)
        return {k: z[k] for k in z.files}
    os.makedirs(work, exist_ok=True)
    tmp = os.path.join(work, "skin.gmesh")
    shutil.copy(gmesh, tmp)
    subprocess.run([mesh_do, tmp, json.dumps([{"command": "save", "path": os.path.join(work, "skin.json")}])], check=True, capture_output=True)
    doc = json.load(open(os.path.join(work, "skin.json")))["mesh"]
    for f in ("skin.gmesh", "skin.json", "skin.json.history.json", "skin.gmesh.history.json"):
        if os.path.exists(os.path.join(work, f)):
            os.remove(os.path.join(work, f))
    ids = [v[0] for v in doc["vertices"]]
    index = {v: i for i, v in enumerate(ids)}
    pos = np.array([v[1:4] for v in doc["vertices"]])
    bones = sorted({b for _, ws in doc["weights"] for b, _ in ws})
    bi = {b: i for i, b in enumerate(bones)}
    wb = np.zeros((len(ids), 4), int)
    ww = np.zeros((len(ids), 4))
    for v, ws in doc["weights"]:
        for k, (b, x) in enumerate(ws[:4]):
            wb[index[v], k] = bi[b]
            ww[index[v], k] = x
    ww /= np.maximum(ww.sum(axis=1, keepdims=True), 1e-9)
    normal = np.zeros_like(pos)
    for _, f in doc["faces"]:
        p = pos[[index[v] for v in f]]
        n = np.cross(p[1] - p[0], p[2] - p[0])
        for v in f:
            normal[index[v]] += n
    normal /= np.maximum(np.linalg.norm(normal, axis=1, keepdims=True), 1e-9)
    skin = {"pos": pos, "normal": normal, "bones": np.array(bones), "wb": wb, "ww": ww}
    np.savez(path, **skin)
    return skin


def posed(skin, w):
    """Each vertex by linear blend of the world (R, t) of its bones."""
    out = np.zeros_like(skin["pos"])
    for k, b in enumerate(skin["bones"]):
        r, t = w[str(b)]
        m = skin["ww"] * (skin["wb"] == k)
        s = m.sum(axis=1)
        sel = s > 0
        out[sel] += s[sel, None] * (skin["pos"][sel] @ r.T + t)
    return out


def hump(skin, w):
    """The largest outward move (m) of the upper-back and right-shoulder skin, in the chest's frame."""
    p = skin["pos"]
    n = skin["normal"]
    sel = np.ones(len(p), bool)
    for k, axis in enumerate("xyz"):
        lo, hi = REGION[axis]
        sel &= (p[:, k] > lo) & (p[:, k] < hi)
    sel &= n[:, 2] < -0.3
    q = posed(skin, w)[sel]
    r, t = w["chest"]
    local = (q - t) @ r
    out = np.einsum("ij,ij->i", local - p[sel], n[sel])
    i = int(np.argmax(out))
    return float(out[i]), p[sel][i]


# The right shoulder's skin (the trapezius top, the acromion and the back of
# the shoulder) at rest, m.
SHOULDER = {"x": (-0.26, -0.08), "y": (1.36, 1.56), "z": (-0.14, 0.12)}


def shoulder_top(skin, sk, w):
    """How far (m) the highest point of the right shoulder's skin is under the right eye."""
    import sys
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from body import EYE_R, point
    p = skin["pos"]
    sel = np.ones(len(p), bool)
    for k, axis in enumerate("xyz"):
        lo, hi = SHOULDER[axis]
        sel &= (p[:, k] > lo) & (p[:, k] < hi)
    part = {k: (v[sel] if k != "bones" else v) for k, v in skin.items()}
    q = posed(part, w)
    return float(point(sk, w, "head", EYE_R)[1] - q[:, 1].max())
