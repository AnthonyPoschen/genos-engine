"""Soldier v2 S2: the APEL eyewear low cage as its own document.

One wrapped lens and two temple arms, as sheets; solidify them inward with
mesh_do (2 mm), so each sheet is the outer face.

- The lens follows the brow: its wrap curve zc(x) is the brow skin depth along
  the brow line, smoothed, --brow in front of it, and at least --eye in front of
  each eyeball. Down the lens it curves back by ky (y - yc)^2.
- The lens rests on the nose: the rows over the bridge are pulled back onto
  the sides of the nose (--pad over the skin, sheet to skin), so the inner face
  sits about 1.75 mm off the nose bridge.
- Each temple arm runs back along the side of the head (--arm over the skin or
  hair, cast from inside the head, so the ear does not lift it), over the root
  of the ear, then down behind the ear.
"""
import argparse
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import contact  # noqa: E402
import docgen  # noqa: E402
import layer_gaps as L  # noqa: E402


def cast(tri_pts, origins, direction):
    origins = np.asarray(origins, float)
    d = np.repeat(np.asarray(direction, float)[None], len(origins), 0)
    fwd, _ = L.ray_hits(origins, d, tri_pts, 0.4)
    return fwd


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the hair part")
    ap.add_argument("out", help="eyewear document to write (JSON)")
    ap.add_argument("--brow", type=float, default=0.006, help="lens sheet in front of the brow skin, metres (default 0.006)")
    ap.add_argument("--eye", type=float, default=0.012, help="lens sheet in front of the eyeball front, metres (default 0.012)")
    ap.add_argument("--pad", type=float, default=0.0027, help="lens sheet over the nose at the bridge, metres (default 0.0027: 2 mm lens + 0.7 mm along z; on head template v2 the pads stood 2.1 mm off at 3.3 mm and 1.9 mm at 3.0 mm)")
    ap.add_argument("--arm", type=float, default=0.0030, help="temple arm sheet over the skin or hair, metres (default 0.0030: 2 mm arm + 1 mm along x, about 1.5 mm along the surface; 1.2 mm more over the hair at the temple)")
    a = ap.parse_args()

    ids, pos, index, faces, parts = L.load(a.document)
    ear = set()
    for n in ("ear_l", "ear_r"):
        if n in parts:
            ear |= {index[v] for v in L.tree(parts, n)}
    body_cs, _ = L.part_faces(index, faces, parts, "body")
    hair_cs, _ = L.part_faces(index, faces, parts, "hair")
    body_t = pos[L.tris(body_cs)]
    head_t = pos[L.tris([c for c in body_cs if not all(v in ear for v in c)])]
    hair_t = pos[L.tris(hair_cs)] if hair_cs else np.zeros((0, 3, 3))
    eye_vs = set()
    for n in ("eyeball_l", "eyeball_r"):
        eye_vs |= {index[v] for v in parts[n]["vertices"]}
    eye_front = max(pos[v][2] for v in eye_vs)

    def skin_z(x, y):
        h = cast(body_t, [[x, y, 0.4]], [0, 0, -1])[0]
        return 0.4 - h if np.isfinite(h) else np.nan

    nx, ny = 28, 8
    xs = np.linspace(-0.068, 0.068, nx + 1)  # head template v2 is real size (the old head was 6 % wide)
    yc = 1.668
    ky = 2.0

    def ybot(x):
        # the bridge arches over the nose; the outer ends taper up
        # and the lower edge dips a little under each eye
        return (1.651 + 0.012 * np.exp(-(x / 0.011) ** 2) + 0.010 * max(0.0, (abs(x) - 0.052) / 0.020) ** 2
                - 0.004 * np.exp(-((abs(x) - 0.036) / 0.016) ** 2))

    def ytop(x):
        # under the brow, dropping toward the temples with it
        return 1.691 - 0.010 * (x / 0.072) ** 2

    # the brow line: skin depth along ytop, smoothed, the lens --brow in front
    brow = np.array([skin_z(x, ytop(x) + 0.004) for x in xs])
    brow = np.where(np.isfinite(brow), brow, np.nanmin(brow))
    for _ in range(4):
        brow = np.convolve(np.pad(brow, 1, mode="edge"), np.ones(3) / 3, mode="valid")
    zc = brow + a.brow + ky * (ytop(xs) - yc) ** 2
    grid = np.array([[x, ybot(x) + (ytop(x) - ybot(x)) * j / ny] for j in range(ny + 1) for x in xs])
    sz = np.array([skin_z(x, y) for x, y in grid])
    # clear the eyes and the cheeks at every row
    need = np.where(np.isfinite(sz), sz + 0.004, -1.0)
    over_eye = np.abs(np.abs(grid[:, 0]) - 0.034) < 0.020
    need = np.where(over_eye, np.maximum(need, eye_front + a.eye), need)
    req = (need + ky * (grid[:, 1] - yc) ** 2).reshape(ny + 1, nx + 1).max(axis=0)
    zc = np.maximum(zc, req)
    for _ in range(6):
        zc = np.maximum(req, np.convolve(np.pad(zc, 1, mode="edge"), np.ones(3) / 3, mode="valid"))
    pts = np.array([[x, y, zc[i % (nx + 1)] - ky * (y - yc) ** 2] for i, (x, y) in enumerate(grid)])
    # nose pads: the rows over the bridge bend back onto the nose
    for i, (x, y) in enumerate(grid):
        if abs(x) > 0.020 or not np.isfinite(sz[i]):
            continue
        w = float(np.clip(1.0 - (y - ybot(x)) / 0.009, 0, 1)) * float(np.clip(1.0 - (abs(x) - 0.012) / 0.008, 0, 1))
        if w > 0:
            pts[i][2] = (1 - w) * pts[i][2] + w * (sz[i] + a.pad)
    quads = []
    for j in range(ny):
        for i in range(nx):
            a0 = j * (nx + 1) + i
            quads.append([a0, a0 + 1, a0 + nx + 2, a0 + nx + 1])
    doc = docgen.Doc("eyewear")
    doc.add("eyewear_lens", pts, quads, material="lens_clear", color=[0.75, 0.80, 0.85])

    # temple arms: a path in (z, y) from the lens end, over the ear root, down behind the ear
    for side, name in ((1, "temple_l"), (-1, "temple_r")):
        k = nx if side > 0 else 0
        y_end = 0.5 * (ybot(xs[k]) + ytop(xs[k]))
        z_front = zc[k] - ky * (y_end - yc) ** 2
        path = [(z_front, y_end), (0.060, 1.691), (0.035, 1.696), (0.014, 1.699), (0.000, 1.695),
                (-0.008, 1.683), (-0.012, 1.668)]
        # resample the path evenly, 12 segments
        pz = np.array([p[0] for p in path])
        py = np.array([p[1] for p in path])
        seg = np.hypot(np.diff(pz), np.diff(py))
        t = np.concatenate([[0], np.cumsum(seg)])
        ts = np.linspace(0, t[-1], 13)
        zz, yy = np.interp(ts, t, pz), np.interp(ts, t, py)
        tang = np.gradient(np.stack([zz, yy], 1), axis=0)
        tang /= np.linalg.norm(tang, axis=1)[:, None]
        wdir = np.stack([-tang[:, 1], tang[:, 0]], 1)  # across the arm, in the side plane
        if np.any(wdir[:, 1] < 0):
            wdir[wdir[:, 1] < 0] *= -1
        rows = []
        for off in (-0.0035, 0.0035):
            row = []
            for z, y, wv in zip(zz, yy, wdir):
                zq, yq = z + wv[0] * off, y + wv[1] * off
                o = [[0.0, yq, zq]]
                h1 = cast(head_t, o, [side, 0, 0])[0]
                # the hair's outer face, from outside (the hair has no ears)
                h2 = 0.3 - cast(hair_t, [[side * 0.3, yq, zq]], [-side, 0, 0])[0] if len(hair_t) else np.nan
                # the outermost head layer here (skin or hair), not the ear
                hs = [h for h in (h1, h2) if np.isfinite(h)]
                xsurf = side * max(hs) if hs else side * 0.072
                # over the hair at the temple the arm stands 0.5 mm further out
                x = xsurf + side * (a.arm + (0.0012 if zq > 0.05 else 0.0006 if zq > 0.025 else 0.0))
                if zq > z_front - 0.03:  # the hinge: from the lens end, not the cheek in front of the temple
                    x = side * max(side * x, abs(xs[k]))
                row.append([x, yq, zq])
            rows.append(row)
        arm_pts = np.array(rows[0] + rows[1])
        # the offset along x is short where the head turns away (behind the
        # ear): push each point out until it is --arm from the skin or hair
        both = np.concatenate([head_t, hair_t]) if len(hair_t) else head_t
        for _ in range(6):
            dist = np.abs(contact.closest_dist(arm_pts, both, 0.05))
            short = np.isfinite(dist) & (dist < a.arm)
            if not short.any():
                break
            arm_pts[short, 0] += side * (a.arm - dist[short]) * 1.2
        arm_pts = arm_pts.tolist()
        n = len(zz)
        fq = [[i, i + 1, n + i + 1, n + i] for i in range(n - 1)]
        m = np.mean(arm_pts, axis=0)
        p0, p1, p2 = (np.array(arm_pts[i]) for i in (fq[0][0], fq[0][1], fq[0][3]))
        if np.cross(p1 - p0, p2 - p0)[0] * side < 0:
            fq = [q[::-1] for q in fq]
        del m
        doc.add(name, arm_pts, fq, material="polymer_black", color=[0.08, 0.08, 0.08])
    doc.write(a.out)
    print(f"eyewear: lens {len(quads)} quads, centre z {zc[nx // 2]:.4f}, eye front {eye_front:.4f}")


if __name__ == "__main__":
    main()
