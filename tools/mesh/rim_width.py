"""Measure an axis-aligned rectangular panel rim on a circular wall.

Use the original rim face IDs from select_inset. Catmull-Clark retains the
corner vertex IDs, so the same pairs also measure the smoothed transition.
"""
import argparse
import json
import math
from pathlib import Path


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path, help="Genos cage JSON after inset")
    parser.add_argument("--smooth", type=Path, help="Subdivided copy with original vertex IDs")
    parser.add_argument("--faces", type=int, nargs=2, required=True,
                        metavar=("FIRST", "LAST"), help="Inclusive contiguous rim face IDs")
    parser.add_argument("--origin", type=float, nargs=3, default=(0, 0, 0),
                        help="Point on the cylinder axis in mesh coordinates")
    parser.add_argument("--axis", choices="xyz", required=True, help="Cylinder axis")
    parser.add_argument("--width", type=float, required=True, help="Target width in mesh units")
    parser.add_argument("--relief", type=float, required=True, help="Signed target radial offset")
    parser.add_argument("--tolerance", type=float, required=True,
                        help="Maximum absolute error for either measure")
    args = parser.parse_args()
    if not all(map(math.isfinite, [*args.origin, args.width, args.relief, args.tolerance])):
        parser.error("Use finite coordinates and targets")
    if args.width <= 0 or args.tolerance < 0 or args.faces[0] > args.faces[1]:
        parser.error("Use positive width, nonnegative tolerance and ordered IDs")
    return args


def read(path):
    print(path, "mtime_ns", path.stat().st_mtime_ns)
    return json.loads(path.read_text())["mesh"]


def measure(args):
    base = read(args.base)
    target = read(args.smooth) if args.smooth else base
    axis = "xyz".index(args.axis)

    def polar(mesh):
        for i, *coords in mesh["vertices"]:
            h = coords.pop(axis)
            x, y = [a-b for a, b in zip(coords, args.origin[:axis]+args.origin[axis+1:])]
            yield i, (h, math.atan2(y, x), math.hypot(x, y))

    original = dict(polar(base))
    current = dict(polar(target))
    faces = dict(base["faces"])
    widths, offsets = [], []
    for face in range(args.faces[0], args.faces[1]+1):
        a, b, _, inner = faces[face]
        height, theta, radius = original[a]
        end, angle, r = original[b]
        if radius <= 0 or not math.isclose(radius, r, rel_tol=1e-6):
            raise ValueError(f"Expected cylindrical outer edge on face {face}")
        axial = abs(math.remainder(angle-theta, math.tau)) < 1e-6
        if axial == (abs(height-end) < 1e-6*radius):
            raise ValueError(f"Expected an axial or circular edge on face {face}")
        h, t, outer = current[a]
        z, u, inside = current[inner]
        widths.append(outer*abs(math.remainder(u-t, math.tau)) if axial else abs(z-h))
        offsets.append(inside-outer)
    passed = True
    for label, values, goal in (("width", widths, args.width), ("relief", offsets, args.relief)):
        error = max(abs(v-goal) for v in values)
        print(label, len(values), "samples, range", min(values), max(values), "max error", error)
        passed &= error <= args.tolerance
    return passed


if __name__ == "__main__":
    raise SystemExit(0 if measure(arguments()) else 1)
