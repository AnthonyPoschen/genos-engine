"""Soldier v2 S2: the APEL ballistic eyewear low cage as its own document.

Generic wrap ballistic eyewear (no brand marks): one thin shield lens, a nose
piece with two pads, and two thin temple arms. Each part is a sheet here, the
outer face; eyewear.sh solidifies them inward with mesh_do (lens 2.5 mm, nose
piece and arms 2 mm).

- The lens wraps round the face. It is laid out over angles round a vertical
  axis behind the eyes (--axis-z), from the front to --wrap degrees on each
  side, so its ends reach back to the temples. At each angle it stands
  --brow over the brow skin and at least --face over any skin under it (the
  inner face 6 mm or more off the face and the lashes), --eye over the
  eyeball fronts; the angles are smoothed. Down the lens it curves back by
  --ky (y - yc)^2 and leans back by --tilt (pantoscopic tilt). Its outline: the top follows the brow, the bottom dips
  under each eye, arches up over the nose, and the ends narrow.
- The nose piece runs along the lens's nose arch, from the lens's inner face
  back to the nose, and two pads lie on the sides of the nose (--pad over the
  skin), so the glasses rest on the nose bridge.
- Each temple arm (--arm-h tall) runs from the lens end straight back in plan
  over the temple hollow, then along the side of the head (--arm over the skin or hair, cast from inside the head, so the
  ear does not lift it), over the root of the ear, then down behind the ear.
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
    d = np.repeat(np.asarray(direction, float)[None], len(origins), 0) if np.ndim(direction) == 1 else np.asarray(direction, float)
    fwd, _ = L.ray_hits(origins, d, tri_pts, 0.4)
    return fwd


def grid_quads(nu, nv):
    return [[j * (nu + 1) + i, j * (nu + 1) + i + 1, (j + 1) * (nu + 1) + i + 1, (j + 1) * (nu + 1) + i] for j in range(nv) for i in range(nu)]


def wind(pts, quads, outward):
    """Wind the quads so the mean normal points along `outward` (per quad vectors or one vector)."""
    p = np.asarray(pts)
    s = 0.0
    for k, q in enumerate(quads):
        n = np.cross(p[q[1]] - p[q[0]], p[q[3]] - p[q[0]])
        o = outward[k] if np.ndim(outward) == 2 else outward
        s += n @ o
    return quads if s > 0 else [q[::-1] for q in quads]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the hair part")
    ap.add_argument("out", help="eyewear document to write (JSON)")
    ap.add_argument("--axis-z", type=float, default=0.072, help="z of the vertical axis the lens wraps round, metres (default 0.072)")
    ap.add_argument("--wrap", type=float, default=72.0, help="lens end angle from the front round that axis, degrees (default 72)")
    ap.add_argument("--brow", type=float, default=0.0085, help="lens sheet over the brow skin at its top edge, metres (default 0.0085)")
    ap.add_argument("--face", type=float, default=0.0085, help="lens sheet over any skin under it, metres (default 0.0085: 2.5 mm lens, inner face 6 mm off)")
    ap.add_argument("--eye", type=float, default=0.0145, help="lens sheet over the eyeball front along the ray, metres (default 0.0145)")
    ap.add_argument("--ky", type=float, default=4.0, help="vertical curve of the lens, 1/metres (default 4)")
    ap.add_argument("--tilt", type=float, default=0.18, help="pantoscopic tilt: the lens leans back this much per metre under its top (default 0.18, about 10 degrees)")
    ap.add_argument("--pad", type=float, default=0.0030, help="nose pad sheet over the nose skin, metres (default 0.0030: 2 mm pad, inner face 1 mm off)")
    ap.add_argument("--arm", type=float, default=0.0030, help="temple arm sheet over the skin or hair, metres (default 0.0030: 2 mm arm, 1 mm off)")
    ap.add_argument("--arm-h", type=float, default=0.004, help="temple arm height, metres (default 0.004)")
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
    eye_p = pos[sorted(eye_vs)]
    eye_front = eye_p[:, 2].max()

    tm = np.radians(a.wrap)
    nt, ny = 24, 7
    th = np.linspace(-tm, tm, nt + 1)
    yc = 1.672

    def xe(t):
        return 0.10 * np.sin(t)  # the lens's x near the front, for the outline

    def ytop(t):
        return 1.694 - 0.008 * (t / tm) ** 2

    def ybot(t):
        # under each eye a round lobe, over the nose an arch, the ends narrow
        x = xe(t)
        end = 0.018 * max(0.0, (abs(t) / tm - 0.50) / 0.50) ** 2
        return 1.651 + 0.017 * np.exp(-(x / 0.0105) ** 2) - 0.003 * np.exp(-((abs(x) - 0.034) / 0.016) ** 2) + end

    def ray(t, y):
        d = np.array([np.sin(t), 0.0, np.cos(t)])
        return np.array([0.0, y, a.axis_z]), d

    def skin_r(t, y, tri=body_t):
        o, d = ray(t, y)
        h = cast(tri, [o + d * 0.3], -d)[0]
        return 0.3 - h if np.isfinite(h) else np.nan

    rows = np.array([[ybot(t) + (ytop(t) - ybot(t)) * j / ny for t in th] for j in range(ny + 1)])
    # the radius each angle needs: over the brow at the top, over the face, over the eyes
    need = np.zeros(nt + 1)
    for i, t in enumerate(th):
        rb = skin_r(t, ytop(t))
        req = [rb + a.brow + a.ky * (ytop(t) - yc) ** 2 if np.isfinite(rb) else 0.0]
        for j in range(ny + 1):
            y = rows[j, i]
            rs = skin_r(t, y)
            if np.isfinite(rs):
                req.append(rs + a.face + a.ky * (y - yc) ** 2 + a.tilt * (ytop(t) - y))
            # the eyeball front along this ray
            o, d = ray(t, y)
            near = eye_p[np.abs(eye_p[:, 1] - y) < 0.004]
            if len(near):
                rr = (near - o) @ d
                lat = np.linalg.norm((near - o) - rr[:, None] * d[None], axis=1)
                rr = rr[lat < 0.004]
                if len(rr):
                    req.append(rr.max() + a.eye + a.ky * (y - yc) ** 2 + a.tilt * (ytop(t) - y))
        need[i] = max(req)
    R = need.copy()
    for _ in range(8):
        R = np.maximum(need, np.convolve(np.pad(R, 1, mode="edge"), np.ones(3) / 3, mode="valid"))
    R = 0.5 * (R + R[::-1])  # mirror

    def lens_pts(R):
        p = []
        for j in range(ny + 1):
            for i, t in enumerate(th):
                y = rows[j, i]
                o, d = ray(t, y)
                p.append(o + d * (R[i] - a.ky * (y - yc) ** 2 - a.tilt * (ytop(th[i]) - y)))
        return np.array(p)

    # the inner face (2.5 mm in) at least 6 mm off any skin, by the closest distance
    for _ in range(6):
        pts = lens_pts(R)
        dirs = np.array([ray(th[k % (nt + 1)], 0)[1] for k in range(len(pts))])
        dist = np.abs(contact.closest_dist(pts - dirs * 0.0025, body_t, 0.05))
        short = np.where(np.isfinite(dist), np.maximum(0.006 - dist, 0), 0).reshape(ny + 1, nt + 1).max(axis=0)
        if short.max() < 1e-4:
            break
        R = R + short * 1.1
        R = 0.5 * (R + R[::-1])
    pts = lens_pts(R)
    lens_q = grid_quads(nt, ny)
    lens_q = wind(pts, lens_q, [pts[q].mean(axis=0) - np.array([0, pts[q[0]][1], a.axis_z]) for q in lens_q])
    doc = docgen.Doc("eyewear")
    doc.add("eyewear_lens", pts, lens_q, material="lens_clear", color=[0.75, 0.80, 0.85])

    def lens_z(x, y):
        o = np.array([[x, y, 0.4]])
        h = cast(pts[np.array([(q[0], q[k], q[k + 1]) for q in lens_q for k in (1, 2)])], o, [0, 0, -1])[0]
        return 0.4 - h

    # the nose piece: along the lens's nose arch, 2 mm inside its lower edge,
    # from the lens's inner face back to the nose; the pads lie on the nose sides
    arch = []
    for x in np.linspace(-0.0125, 0.0125, 11):
        t = np.arcsin(np.clip(x / 0.10, -1, 1))
        arch.append([x, ybot(t) + 0.002])
    rows_np = [[], [], []]
    for x, y in arch:
        zl = lens_z(x, y) - 0.0025 - 0.0002  # just behind the lens's inner face
        h = cast(body_t, [[x, y, 0.4]], [0, 0, -1])[0]
        s = np.array([x, y, 0.4 - h])
        # the skin normal from the depth map
        e = 0.0015
        zx = (cast(body_t, [[x + e, y, 0.4]], [0, 0, -1])[0] - cast(body_t, [[x - e, y, 0.4]], [0, 0, -1])[0]) / (2 * e)
        zy = (cast(body_t, [[x, y + e, 0.4]], [0, 0, -1])[0] - cast(body_t, [[x, y - e, 0.4]], [0, 0, -1])[0]) / (2 * e)
        n = np.array([zx, zy, 1.0])
        n /= np.linalg.norm(n)
        pad_front = s + n * a.pad
        # back along the skin, 6 mm: the pad's back edge
        tb = np.array([0.0, 0.0, -1.0]) - n * (-n[2])
        tb /= np.linalg.norm(tb)
        # 6 mm on the sides of the nose, 3 mm over the bridge (the nasion hollow under it)
        q = s + tb * (0.003 + 0.003 * float(np.clip(abs(x) / 0.008, 0, 1)))
        hq = cast(body_t, [q + n * 0.02], -n)[0]
        q = q + n * (0.02 - hq) if np.isfinite(hq) else q
        rows_np[0].append([x, y, max(zl, pad_front[2] + 0.001)])
        rows_np[1].append(pad_front)
        rows_np[2].append(q + n * a.pad)
    npp = np.array(rows_np[0] + rows_np[1] + rows_np[2], float)
    nq = grid_quads(len(arch) - 1, 2)
    # outward: away from the nose skin (the pads' outer face)
    nq = wind(npp, nq, [npp[q].mean(axis=0) - np.array([0.0, npp[q[0]][1], 0.13]) for q in nq])
    doc.add("nose_pads", npp, nq, material="rubber", color=[0.10, 0.10, 0.10])

    # temple arms: a path in (z, y) from the lens end, over the ear root, down behind the ear
    info = {}
    for side, name in ((1, "temple_l"), (-1, "temple_r")):
        k = nt if side > 0 else 0
        j_mid = ny // 2
        p_end = pts[j_mid * (nt + 1) + k]
        y_end = p_end[1]
        z_front = p_end[2]
        x_end = abs(p_end[0])
        path = [(z_front, y_end), (0.060, 1.691), (0.035, 1.696), (0.014, 1.699), (0.000, 1.695),
                (-0.008, 1.683), (-0.012, 1.668)]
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
        arm_rows = []
        for off in (-a.arm_h / 2, a.arm_h / 2):
            row = []
            for z, y, wv in zip(zz, yy, wdir):
                zq, yq = z + wv[0] * off, y + wv[1] * off
                h1 = cast(head_t, [[0.0, yq, zq]], [side, 0, 0])[0]
                h2 = 0.3 - cast(hair_t, [[side * 0.3, yq, zq]], [-side, 0, 0])[0] if len(hair_t) else np.nan
                hs = [h for h in (h1, h2) if np.isfinite(h)]
                xsurf = side * max(hs) if hs else side * 0.072
                x = xsurf + side * (a.arm + (0.0012 if zq > 0.05 else 0.0006 if zq > 0.025 else 0.0))
                row.append([x, yq, zq])
            arm_rows.append(row)
        arm_pts = np.array(arm_rows[0] + arm_rows[1])
        # the arm is straight in plan from the hinge (the lens end) back to
        # z 0.05: it bridges the temple hollow, it does not dip into it
        zb = 0.05
        xb = np.interp(zb, arm_pts[:len(zz)][::-1, 2], side * arm_pts[:len(zz)][::-1, 0])
        front_seg = arm_pts[:, 2] > zb
        line = x_end + (xb - x_end) * (z_front - arm_pts[:, 2]) / (z_front - zb)
        arm_pts[front_seg, 0] = side * np.maximum(side * arm_pts[front_seg, 0], line[front_seg])
        both = np.concatenate([head_t, hair_t]) if len(hair_t) else head_t
        for _ in range(6):
            dist = np.abs(contact.closest_dist(arm_pts, both, 0.05))
            short = np.isfinite(dist) & (dist < a.arm)
            if not short.any():
                break
            arm_pts[short, 0] += side * (a.arm - dist[short]) * 1.2
        n = len(zz)
        fq = [[i, i + 1, n + i + 1, n + i] for i in range(n - 1)]
        fq = wind(arm_pts, fq, np.array([side, 0.0, 0.0]))
        doc.add(name, arm_pts, fq, material="polymer_black", color=[0.08, 0.08, 0.08])
        info[name] = (x_end, z_front)
    doc.write(a.out)

    # the numbers the gate reads: lens thickness is eyewear.sh's; the wrap angle in
    # plan view at the lens ends, the lens heights, the arm height
    mid = pts[(ny // 2) * (nt + 1):(ny // 2 + 1) * (nt + 1)]
    tan_end = mid[-1] - mid[-2]
    wrap_deg = np.degrees(np.arctan2(-tan_end[2], tan_end[0]))
    h_c = ytop(th[nt // 2 + 4]) - ybot(th[nt // 2 + 4])
    h_e = ytop(th[-1]) - ybot(th[-1])
    print(f"eyewear: lens {len(lens_q)} quads, centre z {pts[(ny // 2) * (nt + 1) + nt // 2][2]:.4f} (eye front {eye_front:.4f}), "
          f"end x {mid[-1][0]:.4f} z {mid[-1][2]:.4f}, wrap at the end {wrap_deg:.0f} deg, depth centre-to-end {(mid[nt // 2][2] - mid[-1][2]) * 1000:.0f} mm, "
          f"height at the eye {h_c * 1000:.0f} mm, at the end {h_e * 1000:.0f} mm, arm height {a.arm_h * 1000:.1f} mm, nose piece {len(nq)} quads")


if __name__ == "__main__":
    main()
