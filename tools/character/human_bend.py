#!/usr/bin/env python3
"""Measure an elbow or knee on a saved Genos skin in one or more clip poses."""

import argparse
import itertools
import json
import subprocess
import tempfile
from collections import defaultdict
from pathlib import Path

import numpy as np


def _unit(v):
    length = np.linalg.norm(v, axis=-1, keepdims=True)
    if np.any(length < 1e-9) or not np.isfinite(length).all():
        raise ValueError("Degenerate bone, face or bend plane. Choose a bent pose with a continuous skin.")
    return v / length


def _heads(bones, names):
    heads = {b["name"]: b["position"] for b in bones}
    return 1000 * np.array([heads[name] for name in names], dtype=float)


def _patch(mesh, part, center, axis, radius, half):
    """Keep the connected skin nearest the rest pivot, including both sides of the crease."""
    allowed = None
    if part is not None:
        allowed = set({p["name"]: p["vertices"] for p in mesh["parts"]}[part])
    vertices = [v for v in mesh["vertices"] if allowed is None or v[0] in allowed]
    if not vertices:
        raise ValueError("Missing skin vertices")
    ids = np.array([v[0] for v in vertices])
    rest = 1000 * np.array([v[1:] for v in vertices]) - center
    along = rest @ axis
    radial = np.linalg.norm(rest - np.outer(along, axis), axis=1)
    near = (radial < 1.9 * radius) & (abs(along) < max(3.65 * radius, half + radius))
    index = {int(ids[i]): i for i in np.flatnonzero(near)}
    faces = []
    neighbours = defaultdict(set)
    for _, face_ids in mesh["faces"]:
        if all(v in index for v in face_ids):
            f = [index[v] for v in face_ids]
            faces.append(f)
            for i in f:
                neighbours[i].update(f)
    if not faces:
        raise ValueError("No skin around the joint. Check the part and radius.")
    seed = min(neighbours, key=lambda i: radial[i] ** 2 + along[i] ** 2)
    found = {seed}
    queue = [seed]
    while queue:
        for vertex in neighbours[queue.pop()] - found:
            queue.append(vertex)
            found.add(vertex)
    keep = sorted(found)
    mapping = {v: i for i, v in enumerate(keep)}
    patch = [[mapping[i] for i in f] for f in faces if f[0] in found]
    return ids[keep], rest[keep], along[keep], patch


def _band(rest, posed, along, faces, half):
    """Close each boundary with a centroid fan for volume only."""
    band = [f for f in faces if abs(along[f].mean()) < half]
    edges = {}
    for i, f in enumerate(band):
        for a, b in zip(f, f[1:] + f[:1]):
            if (a, b) in edges or a == b:
                raise ValueError("Inconsistent winding or non-manifold skin")
            edges[a, b] = i
    pairs = [(i, edges[b, a]) for (a, b), i in edges.items() if a < b and (b, a) in edges]
    ends = np.array([(a, b) for a, b in edges if (b, a) not in edges])
    if not pairs or not len(ends):
        raise ValueError("Missing band or end caps. Check the half-band and radius.")
    upper = along[ends[:, 0]] < 0
    caps = [ends[upper], ends[~upper]]
    for cap in caps:
        # Each end must be one closed loop. Extra holes invalidate the volume.
        following = dict(cap)
        start = vertex = cap[0, 0] if len(cap) else None
        while vertex in following:
            vertex = following.pop(vertex)
        if len(cap) < 3 or following or vertex != start or len(np.unique(cap[:, 0])) != len(cap):
            raise ValueError("Open joint band. Select an unbroken skin and check the radius.")
    # The last corner repeats on shorter faces, so padding adds no area.
    width = max(map(len, band))
    corners = np.array([f + [f[-1]] * (width - len(f)) for f in band])
    live = corners != np.roll(corners, -1, axis=1)

    def geometry(points):
        p = points - points[corners].mean((0, 1))
        v = p[corners]
        end = np.roll(v, -1, axis=1)
        n = np.cross(v, end).sum(1)
        center = v.mean(axis=1, where=live[:, :, None])
        volume = (center * n).sum()
        for cap in caps:
            u, w = p[cap].transpose(1, 0, 2)
            volume -= (np.cross(u, w) * u.mean(0)).sum()
        return volume / 6, _unit(n), np.linalg.norm((end - v)[live], axis=1)

    rest_volume, _, lengths = geometry(rest)
    volume, normals, bent = geometry(posed)
    if abs(rest_volume) < 1e-9 or min(lengths.min(), bent.min()) < 1e-9:
        raise ValueError("Zero rest volume or collapsed edge")
    i, j = np.array(pairs).T
    cosine = (normals[i] * normals[j]).sum(1)
    return {
        "volume_ratio": float(volume / rest_volume),
        "max_fold_deg": float(np.degrees(np.arccos(np.clip(cosine.min(), -1, 1)))),
        "stretch": float((bent / lengths).max()),
        "compression": float((lengths / bent).max()),
    }


def _contact(posed, along, faces, radius, clearance):
    """Cast parallel rays between opposing surfaces. A negative gap means overlap."""
    tris = np.array([(f[0], j, k) for f in faces for j, k in itertools.pairwise(f)])
    side = along[tris].mean(1)
    a, b, c = posed[tris].transpose(1, 0, 2)
    v, w = b - a, c - a
    normal = np.cross(v, w)
    # Omit the root itself and faces nearly parallel to a ray.
    active = (abs(side) > 0.1 * radius) & (abs(normal[:, 1]) > 0.1 * np.linalg.norm(normal, axis=1))
    step = 0.025 * radius
    depths = np.arange(0.38, 3.32, 0.025) * radius
    sections = np.linspace(-0.9, 0.9, 31) * radius
    gap = np.full((len(sections), len(depths)), np.inf)
    xmin, xmax = posed[tris, 0].min(1), posed[tris, 0].max(1)
    for row, x in enumerate(sections):
        idx = active & (xmin <= x) & (xmax >= x)
        if not idx.any():
            continue
        dx = x - a[idx, 0]
        dz = depths[:, None] - a[idx, 2]
        det = -normal[idx, 1]
        i = (dx * w[idx, 2] - dz * w[idx, 0]) / det
        j = (dz * v[idx, 0] - dx * v[idx, 2]) / det
        hit = (i >= -1e-6) & (j >= -1e-6) & (i + j <= 1.000001)
        upper = side[idx] < 0
        y = a[idx, 1] + i * v[idx, 1] + j * w[idx, 1]
        gap[row] = np.where(hit & upper, y, np.inf).min(1) - np.where(hit & ~upper, y, -np.inf).max(1)
    # A missed ray or crossing splits the run. Report the length of one continuous seam.
    close = (gap >= 0) & (gap <= clearance)
    runs = []
    for line in close[[8, 15, 22]]:
        boundaries = np.flatnonzero(np.diff(np.r_[False, line, False]))
        runs.append(float((boundaries[1::2] - boundaries[::2]).max(initial=0) * step))
    return {
        "min_gap_mm": float(gap.min()) if np.isfinite(gap).any() else None,
        "runs_mm": runs,
        "center_run_mm": runs[1],
    }


def measure_bend(
    mesh, sample, bone, *, radius_mm, half_band_mm, clearance_mm=3.0, part=None, proximal=None, distal=None
):
    """Use a native document's mesh and one unmodified sample_clip reply.

    Distances in the mesh and reply are metres. Set radius_mm to half the
    joint thickness. The capped band extends half_band_mm in each direction.
    Runs are measured at -0.42, 0 and +0.42 radii across the bend plane.
    Inspect both silhouettes as well. Finite samples can miss a crossing.
    """
    if not all(np.isfinite(x) and x > 0 for x in (radius_mm, half_band_mm, clearance_mm)):
        raise ValueError("Radius, half-band and clearance must be positive and finite")
    stem, _, side = bone.rpartition("_")
    if stem in ("shin", "forearm") and side in ("l", "r"):
        parent, child = ("thigh", "foot") if stem == "shin" else ("upper_arm", "hand")
        proximal = proximal or f"{parent}_{side}"
        distal = distal or f"{child}_{side}"
    if not proximal or not distal:
        raise ValueError("Supply --proximal and --distal for a custom bone chain")
    chain = (proximal, bone, distal)
    top, pivot, tip = _heads(mesh["bones"], chain)
    axis = _unit(tip - top)
    ids, rest, along, faces = _patch(mesh, part, pivot, axis, radius_mm, half_band_mm)
    top, pivot, tip = _heads(sample["bones"], chain)
    up, down = _unit(top - pivot), _unit(tip - pivot)
    vertical, inward = _unit(up - down), _unit(up + down)
    frame = np.array([np.cross(vertical, inward), vertical, inward])
    xyz = {v["id"]: v["position"] for v in sample["vertices"]}
    posed = (1000 * np.array([xyz[i] for i in ids]) - pivot) @ frame.T
    return {
        "bone": bone,
        "clip": sample["clip"],
        "time": sample["time"],
        "angle_deg": float(np.degrees(np.arccos(np.clip(-up @ down, -1, 1)))),
        **_band(rest, posed, along, faces, half_band_mm),
        **_contact(posed, along, faces, radius_mm, clearance_mm),
    }


def _sample(args):
    commands = []
    if not args.document.is_file():
        raise ValueError(f"Missing document {args.document}")
    if args.clips:
        clips = json.loads(args.clips.read_text())["clips"]
        matches = [clip for clip in clips if clip["name"] == args.clip]
        if len(matches) != 1:
            raise ValueError(f"Expected one clip named {args.clip} in {args.clips}")
        clip = matches[0]
        commands.append(
            {"command": "set_clip", "name": args.clip, "duration": clip["duration"], "tracks": clip["tracks"]}
        )
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / args.document.with_suffix(".json").name
        commands.append({"command": "save", "path": str(path)})
        commands.extend({"command": "sample_clip", "name": args.clip, "time": t} for t in args.time)
        result = subprocess.run(
            [args.mesh_do, args.document, "-", "--no-save", "--full"],
            input=json.dumps(commands),
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode:
            raise ValueError((result.stderr or result.stdout)[:600])
        mesh = json.loads(path.read_text())["mesh"]
        return mesh, json.loads(result.stdout.splitlines()[0])["replies"][-len(args.time) :]


def _finite(text):
    value = float(text)
    if not np.isfinite(value):
        raise argparse.ArgumentTypeError("expected a finite number")
    return value


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Write a JSON array to stdout. Exit 1 on a missed limit, 2 on invalid input.",
    )
    tool = Path(__file__).resolve().parents[2] / "target/release/examples/mesh_do"
    parser.add_argument("document", type=Path, help="native .gmesh or JSON mesh document")
    parser.add_argument(
        "--mesh-do", type=Path, default=tool, help="mesh_do executable (default: release example)"
    )
    parser.add_argument("--clips", type=Path, help="sample this external .clips file instead of inline clips")
    parser.add_argument("--clip", required=True, help="clip name")
    parser.add_argument(
        "--time", required=True, type=_finite, action="append", help="seconds into clip, repeat for each sample"
    )
    parser.add_argument("--bone", required=True, help="joint bone, e.g. forearm_l or shin_r")
    parser.add_argument("--part", help="restrict the rest skin to vertices of this part")
    parser.add_argument("--proximal", help="upper arm or thigh bone for custom chains")
    parser.add_argument("--distal", help="hand or foot bone for custom chains")
    parser.add_argument("--radius-mm", type=_finite, required=True, help="half the joint thickness in mm")
    parser.add_argument(
        "--half-band-mm",
        type=_finite,
        required=True,
        help="distance each way along the limb for the volume and strain band",
    )
    parser.add_argument(
        "--clearance-mm", type=_finite, default=3, help="largest gap counted as near contact (default: 3 mm)"
    )
    parser.add_argument(
        "--min-run-mm", type=_finite, help="minimum continuous near-contact length on the centre section"
    )
    parser.add_argument(
        "--min-gap-mm", type=_finite, help="minimum signed gap on the sampled grid (negative means crossing)"
    )
    parser.add_argument("--max-fold-deg", type=_finite, help="maximum angle between adjacent face normals")
    args = parser.parse_args()
    reports = []
    try:
        mesh, samples = _sample(args)
        for t, sample in zip(args.time, samples, strict=True):
            if not 0 <= t <= sample["duration"]:
                raise ValueError(f"Time {t} outside {args.clip}")
            report = measure_bend(
                mesh,
                sample,
                args.bone,
                radius_mm=args.radius_mm,
                half_band_mm=args.half_band_mm,
                clearance_mm=args.clearance_mm,
                part=args.part,
                proximal=args.proximal,
                distal=args.distal,
            )
            failures = []
            if args.min_run_mm is not None and report["center_run_mm"] < args.min_run_mm:
                failures.append(f"center_run_mm below {args.min_run_mm}")
            if args.min_gap_mm is not None:
                if report["min_gap_mm"] is None:
                    failures.append("No opposing surfaces in the sampled grid")
                elif report["min_gap_mm"] < args.min_gap_mm:
                    failures.append(f"min_gap_mm below {args.min_gap_mm}")
            if args.max_fold_deg is not None and report["max_fold_deg"] > args.max_fold_deg:
                failures.append(f"max_fold_deg above {args.max_fold_deg}")
            reports.append(dict(report, failures=failures))
        print(json.dumps(reports, allow_nan=False, indent=2))
    except (ValueError, OSError, KeyError, IndexError, TypeError) as error:
        parser.error(str(error))
    return int(any(row["failures"] for row in reports))


if __name__ == "__main__":
    raise SystemExit(main())
