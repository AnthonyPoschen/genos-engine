#!/usr/bin/env python3
"""Check glove intersections on the dressed soldier's raw free-hand cycles.
Requires NumPy, SciPy and cargo build --release -p genos-meshkernel --example mesh_do.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np
from scipy.spatial import cKDTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_locomotion import Skeleton, free_hands, world  # noqa: E402
from layer_gaps import load, part_faces, tris  # noqa: E402

KIT = ["trousers", "holster", "pouch_dump", "pouch_side_l", "pouch_side_r",
       "belt", "pouch_front_l", "pouch_front_c", "pouch_front_r"]


def pierces(edges, faces):
    """Möller–Trumbore on the three segments of each candidate triangle."""
    a, b, c = faces.transpose(1, 0, 2)
    e1, e2 = (b - a)[:, None], (c - a)[:, None]
    origin = edges - a[:, None]
    direction = np.roll(edges, 1, axis=1) - edges
    h = np.cross(direction, e2)
    det = (h * e1).sum(-1)
    valid = np.abs(det) > 1e-13
    det[~valid] = 1
    u = (origin * h).sum(-1) / det
    q = np.cross(origin, e1)
    v = (direction * q).sum(-1) / det
    t = (q * e2).sum(-1) / det
    return (valid & (u >= 0) & (v >= 0) & (u + v <= 1) & (t > 0) & (t < 1)).any(1)


def crossings(gloves, kit):
    """Return indices of crossed kit triangles. Cull by sphere, then box."""
    a, b = gloves.mean(1), kit.mean(1)
    ra = np.linalg.norm(gloves - a[:, None], axis=2).max()
    rb = np.linalg.norm(kit - b[:, None], axis=2).max(1)
    pairs = cKDTree(a).query_ball_point(b, rb + ra)
    i = np.repeat(np.arange(len(b)), [len(k) for k in pairs])
    x, y = gloves[np.concatenate(pairs).astype(int)], kit[i]
    overlap = ((x.max(1) >= y.min(1)) & (y.max(1) >= x.min(1))).all(1)
    x, y = x[overlap], y[overlap]
    return i[overlap][pierces(x, y) | pierces(y, x)]


def checker(sk, path):
    ids, pos, index, faces, parts = load(path)
    bones = list(sk.bones)
    joints = np.zeros((len(ids), 4), int)
    weights = np.zeros_like(joints, float)
    for vertex, influences in json.loads(path.read_text())["mesh"]["weights"]:
        for j, (bone, weight) in enumerate(influences):
            joints[index[vertex], j] = bones.index(bone)
            weights[index[vertex], j] = weight
    groups = [tris(part_faces(index, faces, parts, name)[0]) for name in ["gloves", *KIT]]
    if any(len(group) == 0 for group in groups):
        raise ValueError("expected triangles for gloves and every kit part")
    used, local = np.unique(np.vstack(groups), return_inverse=True)
    gloves, kit = np.split(local.reshape(-1, 3), [len(groups[0])])
    labels = np.repeat(KIT, [len(group) for group in groups[1:]])
    points = np.column_stack((pos[used], np.ones(len(used))))
    weights, joints = weights[used], joints[used]
    if not np.allclose(weights.sum(axis=1), 1, atol=0.001):
        raise ValueError("expected normalized skin weights")

    def check(pose):
        matrices = np.array([np.column_stack(pose[bone]) for bone in bones])
        p = np.einsum("ij,ijab,ib->ia", weights, matrices[joints], points)
        return np.unique(labels[crossings(p[gloves], p[kit])])

    return check


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("clips", nargs="*", type=Path, help="clip sets (default locomotion and directional)")
    parser.add_argument("--only", nargs="+", help="clip names to check (default all free-hand cycles)")
    parser.add_argument("--samples", type=int, default=24, help="phases per cycle (default 24)")
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    mesh = Path("assets/source/soldier/dressed_cage.gmesh")
    rig = Path("assets/rigs/humanoid.skeleton")
    paths = args.clips or [Path(f"assets/anims/humanoid_{name}.clips") for name in ("locomotion", "directional")]
    for path in [mesh, rig, *paths]:
        print(f"{path} mtime {path.stat().st_mtime}")
    clips = {c["name"]: c for path in paths for c in json.loads(path.read_text())["clips"] if free_hands(c)}
    if not clips or (args.only and set(args.only) - clips.keys()):
        parser.error("missing free-hand clips")
    sk = Skeleton(rig, virtual=False)
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / mesh.with_suffix(".json").name
        command = json.dumps([dict(command="save", path=str(path))])
        subprocess.run(["target/release/examples/mesh_do", mesh, command, "--no-save"],
                       stdout=subprocess.DEVNULL, check=True)
        check = checker(sk, path)
    failures = 0
    for name in args.only or clips:
        clip = clips[name]
        for i in range(args.samples):
            at = i * clip["duration"] / args.samples
            hits = check(world(sk, clip, at))
            if len(hits):
                print(f"FAIL {name} {i}/{args.samples} at {at:.4f} s: {', '.join(hits)}")
                failures += 1
    print(f"{failures} crossing samples in {len(args.only or clips)} clips at {args.samples} phases")
    return int(failures > 0)


if __name__ == "__main__":
    sys.exit(main())
