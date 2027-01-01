"""Print topology, density and edge turns for a native quad document as JSON."""

import argparse
import json
from pathlib import Path

import numpy as np


def read(path):
    doc = json.loads(path.read_text())
    if doc["format"] != "genos-mesh-document" or doc["version"] != 1:
        raise ValueError("expected native version 1")
    m = doc["mesh"]
    rows = sorted(m["vertices"])
    ids = np.array([row[0] for row in rows])
    points = np.array([row[1:] for row in rows], dtype=float) * 1000
    if (
        len(set(ids)) != len(ids)
        or points.shape != (len(rows), 3)
        or not np.isfinite(points).all()
    ):
        raise ValueError("expected unique vertex IDs and finite coordinates")
    faces = sorted(m["faces"])
    fid = np.array([i for i, _ in faces])
    corners = np.array([q for _, q in faces])
    if not faces or corners.shape != (len(faces), 4) or len(set(fid)) != len(fid):
        raise ValueError("expected uniquely numbered quads")
    q = np.searchsorted(ids, corners)
    if (
        q.max() >= len(ids)
        or not np.array_equal(ids[q], corners)
        or (np.diff(np.sort(q), axis=1) == 0).any()
    ):
        raise ValueError("unknown or repeated quad corner")
    return ids, points, fid, q, m["parts"]


def audit(args):
    ids, p, fid, q, parts = read(args.document)
    a, b = q.ravel(), np.roll(q, -1, axis=1).ravel()
    keys = a * len(p) + b
    if len(np.unique(keys)) != len(keys):
        raise ValueError("inconsistent winding or nonmanifold edge")
    edges, index, inv, count = np.unique(
        np.minimum(a, b) * len(p) + np.maximum(a, b),
        return_index=True,
        return_inverse=True,
        return_counts=True,
    )
    u, v = edges // len(p), edges % len(p)
    val = np.bincount(np.r_[u, v], minlength=len(p))
    boundary = count == 1
    border = np.zeros(len(p), bool)
    border[u[boundary]] = border[v[boundary]] = True
    first = index // 4
    last = np.zeros(len(edges), int)
    np.maximum.at(last, inv, np.arange(len(a)) // 4)
    centres = p[q].mean(1)

    def geometry(coords):
        x, y, z, w = coords[q].transpose(1, 0, 2)
        normals = np.cross(z - x, w - y)
        norm = np.linalg.norm(normals, axis=1)
        length = np.linalg.norm(coords[u] - coords[v], axis=1)
        if norm.min() <= 1e-12 or length.min() <= 1e-12:
            raise ValueError("zero normal or edge length")
        normals /= norm[:, None]
        dot = (normals[first] * normals[last]).sum(1)
        area = 0.5 * (
            np.linalg.norm(np.cross(y - x, z - x), axis=1)
            + np.linalg.norm(np.cross(z - x, w - x), axis=1)
        )
        return area, np.degrees(np.arccos(dot.clip(-1, 1))), length

    area, turn, length = geometry(p)
    if args.pose:
        other, pose, faces, order, _ = read(args.pose)
        if not all(
            np.array_equal(i, j) for i, j in [(ids, other), (fid, faces), (q, order)]
        ):
            raise ValueError("pose requires identical topology and IDs")
        _, posed, dist = geometry(pose)
        strain = dist / length

    def describe(mask):
        fi = np.flatnonzero(mask)
        if not len(fi):
            return {"quads": 0}
        verts = np.unique(q[fi])
        e = np.unique(inv.reshape(-1, 4)[fi])
        interior = e[~boundary[e]]

        def locations(metric, subset, reverse=True):
            order = np.argsort(
                -metric[subset] if reverse else metric[subset], kind="stable"
            )
            return [
                {
                    "value": round(float(metric[i]), 5),
                    "edge": [int(ids[u[i]]), int(ids[v[i]])],
                    "rest_mm": ((p[u[i]] + p[v[i]]) / 2).round(3).tolist(),
                }
                for i in subset[order[: args.top]]
            ]

        def bends(metric):
            return {
                "above": int(np.sum(metric[interior] > args.turn_deg + 1e-8)),
                "steepest": locations(metric, interior),
            }

        degree, n = np.unique(val[verts], return_counts=True)
        out = {
            "quads": len(fi),
            "budget_pct": round(100 * len(fi) / len(q), 3),
            "area_mm2": round(float(area[fi].sum()), 4),
            "median_quad_mm2": round(float(np.median(area[fi])), 5),
            "quads_per_cm2": round(100 * len(fi) / float(area[fi].sum()), 4),
            "valence": dict(zip(degree.astype(str).tolist(), n.tolist())),
            "interior_poles": int(np.sum((val[verts] != 4) & ~border[verts])),
            "boundary_edges": int(boundary[e].sum()),
            "turn_deg": bends(turn),
        }
        if args.pose:
            out.update(
                pose_turn_deg=bends(posed),
                longest_ratio=locations(strain, e),
                shortest_ratio=locations(strain, e, False),
            )
        return out

    result = {
        "source": str(args.document),
        "mtime": args.document.stat().st_mtime,
        "turn_deg": args.turn_deg,
        "whole": describe(np.ones(len(q), bool)),
        "parts": {},
        "boxes": {},
    }
    if args.pose:
        result.update(pose=str(args.pose), pose_mtime=args.pose.stat().st_mtime)
    native = ids[q]
    owners = np.zeros(len(q), dtype=int)
    for part in parts:
        name = part["name"]
        if name in result["parts"]:
            raise ValueError("duplicate part name")
        owned = np.isin(native, part["vertices"]).all(1)
        owners += owned
        result["parts"][name] = describe(owned)
    result["unassigned_quads"] = int(np.sum(owners == 0))
    result["overlapping_quads"] = int(np.sum(owners > 1))
    for name, *values in args.box:
        box = np.array(values, float)
        if not np.isfinite(box).all() or box[3:].min() <= 0 or name in result["boxes"]:
            raise ValueError(
                "boxes need unique names, finite centres and positive half extents"
            )
        mask = (abs(centres - box[:3]) <= box[3:]).all(1)
        result["boxes"][name] = {"box_mm": box.tolist(), **describe(mask)}
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "document", type=Path, help="native version 1 JSON with quads in metres"
    )
    parser.add_argument(
        "--pose",
        type=Path,
        help="second native document with matching vertex and face IDs and winding",
    )
    parser.add_argument(
        "--box",
        action="append",
        default=[],
        nargs=7,
        metavar=("NAME", "X", "Y", "Z", "RX", "RY", "RZ"),
        help="select rest face centres by box centre and half extents in mm, repeatable",
    )
    parser.add_argument(
        "--top", type=int, default=3, help="locations per ranked metric (default 3)"
    )
    parser.add_argument(
        "--turn-deg",
        type=float,
        default=90,
        help="count interior edge normal turns strictly above this angle (default 90)",
    )
    args = parser.parse_args()
    if not 0 <= args.turn_deg <= 180 or args.top < 1:
        parser.error("expected angle in [0,180] and positive top count")
    try:
        print(json.dumps(audit(args), allow_nan=False))
    except (OSError, ValueError, KeyError, TypeError, IndexError) as exc:
        parser.error(str(exc))
