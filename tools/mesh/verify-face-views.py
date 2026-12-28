"""Check three registered views of a fitted face against the B11 scan."""

import argparse
import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree


def surface(path):
    m = json.loads(path.read_text())["mesh"]
    me = bpy.data.meshes.new("face")
    me.from_pydata(
        [np.array(p) * 1000 for i, *p in m["vertices"]],
        [],
        [[i - 1 for i in q] for _, q in m["faces"]],
    )
    me.update()
    o = bpy.data.objects.new("face", me)
    bpy.context.collection.objects.link(o)
    o.modifiers.new("Sub", "SUBSURF").levels = 1
    tree = BVHTree.FromObject(o, bpy.context.evaluated_depsgraph_get())
    bpy.data.objects.remove(o, do_unlink=True)
    bpy.data.meshes.remove(me)
    return tree


def regions(p):
    x, y, z = p.T
    x = abs(x)
    r = np.hypot((x - 31.5) / 16, (y - 1684) / 10)
    area = (z > 82) & (y >= 1577) & (y <= 1730) & (x < 57) & (r > 1.05)
    nose = (x < 21) & (y > 1636) & (y < 1698)
    lips = (x < 30) & (y >= 1599) & (y <= 1636)
    sockets = (r <= 2.35) & ~nose
    cheek = (x >= 21) & (y >= 1610) & (y <= 1676) & ~lips & ~sockets
    return {
        k: area & v
        for k, v in {
            "nose": nose,
            "lips": lips,
            "orbits": sockets,
            "cheeks": cheek,
            "whole": area,
        }.items()
    }


def measure(tree, points, direction):
    depth = [tree.ray_cast(row + 180 * direction, -direction)[3] for row in points]
    err = np.array([min(12, abs(t - 180)) if t is not None else 12 for t in depth])
    return {
        part: {
            "rays": int(ix.sum()),
            "misses": int(sum(t is None for t in np.array(depth)[ix])),
            "mean_mm": round(float(err[ix].mean()), 4),
        }
        for part, ix in regions(points).items()
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "baseline", type=Path, help="registered native baseline head JSON"
    )
    parser.add_argument("candidate", type=Path, help="fitted native head JSON")
    parser.add_argument(
        "validation",
        type=Path,
        help="NPZ with B11 three, low and profile XYZ samples in mm",
    )
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    old, new = surface(args.baseline), surface(args.candidate)
    passed = True
    with np.load(args.validation, allow_pickle=False) as samples:
        for k, az, el in [("three", -28, 9), ("low", 32, -24), ("profile", -71, -6)]:
            a, e = np.radians([az, el])
            d = np.array([np.sin(a) * np.cos(e), np.sin(e), np.cos(a) * np.cos(e)])
            p = samples[k]
            if (
                not np.isfinite(p).all()
                or min(mask.sum() for mask in regions(p).values()) < 100
            ):
                raise ValueError("insufficient region coverage")
            before, after = measure(old, p, d), measure(new, p, d)
            print(json.dumps({"view": k, "before": before, "after": after}), flush=True)
            passed &= all(after[r]["mean_mm"] < before[r]["mean_mm"] for r in before)
    if not passed:
        raise ValueError("expected lower capped error in every region and view")


if __name__ == "__main__":
    main()
