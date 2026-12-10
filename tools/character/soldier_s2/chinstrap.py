"""Soldier v2 S2: the IHPS four-point chin strap, as sheets for helmet.py.

ACH and IHPS retention, generic: on each side a front strap comes down from
inside the shell at the temple, in front of the ear, and a rear strap comes
down from inside the shell at the nape, behind the ear. They meet at a buckle
under the ear, on the angle of the jaw. From each buckle a strap runs along the
jaw line to a chin cup under the front of the chin.

Each strap is webbing --width wide. Its sheet lies --gap over the outermost
head layer (skin or hair, not the ears), on the head's own surface normal, so
it follows the jaw; helmet.sh solidifies it 2 mm inward. Where it crosses an
eyewear temple arm it lifts over the arm and ramps back down. Above the rim it
runs up inside the shell onto the shell's inner face, so it hangs from the
helmet. The buckles and the chin cup are patches on the skin, as thick as the
strap and a little more; the straps end inside them.
"""
import numpy as np
from scipy.spatial import cKDTree

INNER_C = np.array([0.0, 1.615, 0.045])  # the straps are cast toward this point
CUP_C = np.array([0.0, 1.600, 0.060])


class Surface:
    """The outermost head layer along a ray toward a centre, with a smooth normal."""

    def __init__(self, tri_pts, ray_hits):
        self.t = tri_pts
        self.hits = ray_hits
        a, b, c = tri_pts[:, 0], tri_pts[:, 1], tri_pts[:, 2]
        n = np.cross(b - a, c - a)
        self.tn = n / np.maximum(np.linalg.norm(n, axis=1), 1e-18)[:, None]
        self.cen = tri_pts.mean(axis=1)
        self.kd = cKDTree(self.cen)

    def project(self, pts, centre):
        """Each point moved along the ray from `centre` onto the outermost layer."""
        pts = np.atleast_2d(np.asarray(pts, float))
        d = pts - centre
        r = np.linalg.norm(d, axis=1)
        d /= r[:, None]
        # from 3 cm outside the point (from further out, a ray under the chin met the chest first)
        o = centre + d * (r + 0.03)[:, None]
        h, _ = self.hits(o, -d, self.t, 0.3)
        h = np.where(h < r + 0.025, h, np.inf)  # past the centre: through a hole (the mouth)
        out = np.where(np.isfinite(h)[:, None], o - d * np.where(np.isfinite(h), h, 0)[:, None], pts)
        return out, np.isfinite(h)

    def normal(self, pts, centre, radius=0.006):
        out = []
        for p in np.atleast_2d(pts):
            idx = self.kd.query_ball_point(p, radius)
            if not idx:
                idx = [int(self.kd.query(p)[1])]
            n = self.tn[idx].copy()
            # face away from the centre (the head's winding is not trusted here)
            sgn = np.where(np.einsum("ij,ij->i", n, self.cen[idx] - centre) < 0, -1.0, 1.0)
            n *= sgn[:, None]
            m = n.sum(axis=0)
            out.append(m / max(np.linalg.norm(m), 1e-12))
        return np.array(out)


def resample(guides, step):
    g = np.asarray(guides, float)
    seg = np.linalg.norm(np.diff(g, axis=0), axis=1)
    t = np.concatenate([[0], np.cumsum(seg)])
    n = max(2, int(round(t[-1] / step)))
    ts = np.linspace(0, t[-1], n + 1)
    return np.stack([np.interp(ts, t, g[:, i]) for i in range(3)], 1)


def path_on(surf, guides, step, centre, smooth=3):
    p = resample(guides, step)
    p, _ = surf.project(p, centre)
    for _ in range(smooth):
        q = p.copy()
        q[1:-1] = 0.25 * p[:-2] + 0.5 * p[1:-1] + 0.25 * p[2:]
        p, _ = surf.project(q, centre)
    return p


def ribbon(surf, path, width, gaps, centre, across=(-0.5, 0.5)):
    """Rows of sheet points across the strap (`across`: offsets in widths), each
    on the surface, `gaps` over it (one array, or one array a row)."""
    n = surf.normal(path, centre)
    t = np.gradient(path, axis=0)
    t /= np.linalg.norm(t, axis=1)[:, None]
    b = np.cross(n, t)
    b /= np.linalg.norm(b, axis=1)[:, None]
    rows = []
    for k, e in enumerate(across):
        q, _ = surf.project(path + b * width * e, centre)
        nq = surf.normal(q, centre)
        g = gaps[k] if isinstance(gaps, (list, tuple)) else gaps
        rows.append(q + nq * np.asarray(g)[:, None])
    return rows


def patch(surf, centre, target, up, half_u, half_v, nu, nv, gap):
    """A patch on the surface round `target` (seen from `centre`), half_u by half_v
    metres: rows over angles from the centre, `gap` over the surface."""
    t0, _ = surf.project(np.asarray(target, float)[None], centre)
    axis = t0[0] - centre
    r = np.linalg.norm(axis)
    axis /= r
    up = np.asarray(up, float)
    up = up - (up @ axis) * axis
    up /= np.linalg.norm(up)
    side = np.cross(up, axis)
    pts = []
    for j in range(nv + 1):
        for i in range(nu + 1):
            u = (-1 + 2 * i / nu) * half_u / r
            v = (-1 + 2 * j / nv) * half_v / r
            d = axis * np.cos(u) * np.cos(v) + side * np.sin(u) * np.cos(v) + up * np.sin(v)
            pts.append(centre + d * r)
    pts, _ = surf.project(np.array(pts), centre)
    nrm = surf.normal(pts, centre)
    pts = pts + nrm * gap
    # where the surface curves under the patch, a vertex came closer than the
    # sheet's thickness and 1 mm: out along its normal
    import contact  # noqa: E402 (late: contact imports helmet, which imports this module)
    for _ in range(3):
        dist = np.abs(contact.closest_dist(pts, surf.t, 0.05))
        short = np.isfinite(dist) & (dist < gap - 0.0008)
        if not short.any():
            break
        pts[short] += nrm[short] * (gap - 0.0008 - dist[short])[:, None]
    quads = [[j * (nu + 1) + i, j * (nu + 1) + i + 1, (j + 1) * (nu + 1) + i + 1, (j + 1) * (nu + 1) + i] for j in range(nv) for i in range(nu)]
    return pts, quads


def outward(pts, quads, centre):
    """Wind the quads so their normals face away from `centre` (the sheet is the outer face)."""
    p = np.asarray(pts)
    s = 0.0
    for q in quads:
        n = np.cross(p[q[1]] - p[q[0]], p[q[3]] - p[q[0]])
        s += n @ (p[q].mean(axis=0) - centre)
    return quads if s > 0 else [q[::-1] for q in quads]


def arm_height(arm_t, ray_hits, pts, normals):
    """Height of the eyewear arm's outer face over each point, along its normal (0 off the arm)."""
    if arm_t is None or not len(arm_t):
        return np.zeros(len(pts))
    best = np.zeros(len(pts))
    # five rays round each point (one ray slipped through an edge of the arm)
    for j in ((0, 0, 0), (0.0007, 0, 0), (-0.0007, 0, 0), (0, 0.0007, 0), (0, -0.0007, 0.0007)):
        o = pts + np.asarray(j) + normals * 0.03
        h, _ = ray_hits(o, -normals, arm_t, 0.03)
        best = np.maximum(best, np.where(np.isfinite(h), 0.03 - h, 0.0))
    return best


def build(surf, ray_hits, arm_t, shell_inner, rim_height, width=0.020, seat=0.0018, thick=0.002, ear_pts=None):
    """The chin strap's sheets: a list of (part, points, quads, thickness). The
    sheet is the outer face, `seat` + thickness over the skin (helmet.sh
    solidifies each part inward by its thickness). shell_inner(p) gives the
    shell's inner face point on the helmet centre's ray through p."""
    out = {"chin_strap": ([], []), "chin_buckle": ([], []), "chin_cup": ([], [])}
    thickness = {"chin_strap": thick, "chin_buckle": 0.004, "chin_cup": 0.003}
    gap = seat + thick

    def add(part, p, q, centre):
        pts, quads = out[part]
        base = sum(len(x) for x in pts)
        q = outward(p, q, centre)
        pts.append(np.asarray(p))
        quads.extend([[base + v for v in f] for f in q])

    def into_shell(p):
        """Above the rim (less 10 mm) the sheet slides onto the shell's inner face."""
        o = p.copy()
        for k, v in enumerate(p):
            rim = rim_height(np.array([v[0], 0.0, v[2] - 0.060]))
            t = float(np.clip((v[1] - (rim - 0.010)) / 0.012, 0, 1))
            if t > 0:
                o[k] = v * (1 - t) + shell_inner(v) * t
        return o

    def strap(fine, centre, step_rows=4, middle=False, extra=0.0):
        """`fine`: the path on the surface at 2.5 mm steps. The strap's rows are
        10 mm apart, 2.5 mm apart within 6 mm of an eyewear arm. Where it
        crosses an arm each edge lifts on its own (the arm crosses on a slant)."""
        nrm = surf.normal(fine, centre)
        t = np.gradient(fine, axis=0)
        t /= np.linalg.norm(t, axis=1)[:, None]
        b = np.cross(nrm, t)
        b /= np.linalg.norm(b, axis=1)[:, None]
        sf = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(fine, axis=0), axis=1))])
        needs = []
        for offs in ((-0.5, -0.25, 0.0), (0.0, 0.25, 0.5)):
            need = np.zeros(len(fine))
            for e in offs:
                q, _ = surf.project(fine + b * width * e, centre)
                need = np.maximum(need, arm_height(arm_t, ray_hits, q, surf.normal(q, centre)))
            needs.append(np.where(need > 0, need + 0.0008 + thick, 0.0))
        over = sf[(needs[0] > gap) | (needs[1] > gap)]
        keep = set(range(0, len(fine), step_rows)) | {len(fine) - 1}
        if len(over):
            keep |= {k for k in range(len(fine)) if over.min() - 0.006 <= sf[k] <= over.max() + 0.006}
        rows = sorted(keep)
        path, s = fine[rows], sf[rows]
        gs = []
        for need in needs:
            g = np.full(len(path), gap + extra)
            for j in np.nonzero(need > gap)[0]:
                g = np.maximum(g, need[j] - 1.0 * np.maximum(np.abs(s - sf[j]) - 0.0020, 0))
            gs.append(g)
        if ear_pts is not None and len(ear_pts):
            # near the ear the helmet's ear_tuck shape moves the skin out about
            # 1 mm (layer_check judges it worn): 1.5 mm more there, fading over 15 mm
            d, _ = cKDTree(ear_pts).query(path)
            gs = [g + 0.0015 * np.clip(1 - d / 0.015, 0, 1) for g in gs]
        if middle:
            # a row down the middle: across 20 mm the neck behind the ear bulged
            # 0.9 mm through the chord between the edges
            rows_ = ribbon(surf, path, width, [gs[0], np.maximum(gs[0], gs[1]), gs[1]], centre, (-0.5, 0.0, 0.5))
        else:
            rows_ = ribbon(surf, path, width, gs, centre)
        rows_ = [into_shell(r) for r in rows_]
        n = len(path)
        q = [[j * n + i, j * n + i + 1, (j + 1) * n + i + 1, (j + 1) * n + i] for j in range(len(rows_) - 1) for i in range(n - 1)]
        add("chin_strap", np.concatenate(rows_), q, centre)
        return float(max(np.max(gs[0]), np.max(gs[1])))

    info = {}
    for s in (1, -1):
        X = np.array([s, 1.0, 1.0])
        jn = np.array([0.057, 1.588, 0.036]) * X  # the buckle, on the angle of the jaw
        # the front strap crosses the eyewear arm behind its hinge, where the arm lies on the
        # head, and passes in front of the ear's helix root (z 0.05)
        front = [np.array(p) * X for p in ([0.074, 1.724, 0.071], [0.074, 1.700, 0.069], [0.072, 1.672, 0.067],
                                            [0.068, 1.645, 0.062], [0.063, 1.615, 0.052])] + [jn]
        # the rear strap behind the ear and under the lobe
        rear = [np.array(p) * X for p in ([0.052, 1.668, -0.016], [0.056, 1.645, -0.012], [0.058, 1.620, -0.006],
                                           [0.058, 1.601, 0.012])] + [jn]
        chin = [jn] + [np.array(p) * X for p in ([0.055, 1.582, 0.064], [0.045, 1.566, 0.088], [0.030, 1.550, 0.108])]
        info["front_gap_max"] = strap(path_on(surf, front, 0.0025, INNER_C, smooth=12), INNER_C)
        info["rear_gap_max"] = strap(path_on(surf, rear, 0.0025, INNER_C, smooth=12), INNER_C, middle=True, extra=0.0002)
        strap(path_on(surf, chin, 0.0025, CUP_C, smooth=12), CUP_C, step_rows=6, extra=0.0004)  # 12.5 mm rows: the jaw bulged 0.1 mm through
        bp, bq = patch(surf, INNER_C, jn, [0, 1, 0], 0.015, 0.012, 2, 1, seat + thickness["chin_buckle"])
        add("chin_buckle", bp, bq, INNER_C)
    cp, cq = patch(surf, CUP_C, [0.0, 1.538, 0.112], [0, 0.35, 1], 0.025, 0.017, 5, 4, seat + thickness["chin_cup"])
    add("chin_cup", cp, cq, CUP_C)
    parts = [(k, np.concatenate(v[0]), v[1], thickness[k]) for k, v in out.items()]
    return parts, info
