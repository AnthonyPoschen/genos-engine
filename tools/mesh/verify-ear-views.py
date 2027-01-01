"""Compare the right ear against registered validation rays after one subdivision."""

import argparse
import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree


def surface(path):
    mesh = json.loads(path.read_text())["mesh"]
    points = [(-1000 * x, 1000 * y - 1656, 1000 * z) for _, x, y, z in mesh["vertices"]]
    faces = [[v - 1 for v in reversed(face)] for _, face in mesh["faces"]]
    data = bpy.data.meshes.new("Ear test")
    data.from_pydata(points, [], faces)
    data.update()
    obj = bpy.data.objects.new("Portrait", data)
    bpy.context.scene.collection.objects.link(obj)
    obj.modifiers.new("Surface", "SUBSURF").levels = 1
    tree = BVHTree.FromObject(obj, bpy.context.evaluated_depsgraph_get())
    bpy.data.objects.remove(obj, do_unlink=True)
    bpy.data.meshes.remove(data)
    return tree


def measure(tree, rays):
    direction = rays[0]
    if not np.isclose(np.linalg.norm(direction), 1) or len(rays) < 2:
        raise ValueError("expected a unit direction followed by target points")
    depth = [tree.ray_cast(row + 75 * direction, -direction)[3] for row in rays[1:]]
    errors = [10 if d is None else min(abs(d - 75), 10) for d in depth]
    return {
        "rays": len(errors),
        "misses": depth.count(None),
        "mean_mm": round(float(np.mean(errors)), 4),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path, help="native reference head JSON")
    parser.add_argument("candidate", type=Path, help="native candidate head JSON")
    parser.add_argument(
        "validation", type=Path, help="NPZ of named direction and XYZ rows, mm"
    )
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    old, new = surface(args.baseline), surface(args.candidate)
    with np.load(args.validation, allow_pickle=False) as views:
        if len(views.files) < 2:
            raise ValueError("expected multiple validation views")
        passed = True
        for name, rays in views.items():
            before, after = measure(old, rays), measure(new, rays)
            print(json.dumps({"view": name, "baseline": before, "candidate": after}))
            passed &= (
                after["mean_mm"] < before["mean_mm"]
                and after["misses"] <= before["misses"]
            )
        if not passed:
            raise ValueError(
                "expected lower capped error without more misses in each view"
            )


if __name__ == "__main__":
    main()
