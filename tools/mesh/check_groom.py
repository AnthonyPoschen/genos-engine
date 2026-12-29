"""Inspect the frontal hair sweep and residual chin paint on a B19-family head."""

import argparse
import json
from pathlib import Path

import numpy as np


def sweep(mesh, part_x_mm):
    """Read four pairs per root-first scalp ribbon in the B19 coordinate frame."""
    scalp = next((part for part in mesh["parts"] if part["name"] == "Scalp"), None)
    if not scalp or not scalp["vertices"] or len(scalp["vertices"]) % 8:
        raise ValueError("Expected a Scalp part with eight vertices per strip")
    positions = {i: p for i, *p in mesh["vertices"]}
    faces = {tuple(q) for _, q in mesh["faces"]}
    ids = np.array(scalp["vertices"]).reshape(-1, 8)
    quads = ids[:, [[0, 2, 3, 1], [2, 4, 5, 3], [4, 6, 7, 5]]]
    if any(tuple(q) not in faces for q in quads.reshape(-1, 4)):
        raise ValueError("Scalp does not follow the paired ribbon order")
    points = np.array([positions[i] for i in ids.ravel()]).reshape(-1, 4, 2, 3)
    centres = points.mean(axis=2) * 1000 - [0, 1684, 0]
    x, y, z = centres[:, 0].T
    dx = centres[:, -1, 0] - x
    # Keep the frontal cap. Omit the part itself and the temples.
    cap = (abs(x) < 50) & (y > 30) & (z > 73)
    result = {}
    for label, sign in [("left", -1), ("right", 1)]:
        selection = cap & (sign * (x - part_x_mm) > 5)
        if not selection.any():
            raise ValueError(f"No {label} samples. Check the frame and part position.")
        result[label] = {
            "strips": int(selection.sum()),
            "median_dx_mm": round(float(np.median(dx[selection])), 2),
            "outward": int((sign * dx[selection] > 0).sum()),
        }
    return result


def chin(mesh, image):
    """Sample albedo at quad UV centres on the chin and upper cheeks."""
    head = next(part for part in mesh["parts"] if part["name"] == "Head")
    ids = set(head["vertices"])
    p = {i: v for i, *v in mesh["vertices"] if i in ids}
    uv = {(i, j): (u, v) for i, j, u, v in mesh["uvs"] if j in ids}
    values = [[], []]
    for i, q in mesh["faces"]:
        if q[0] not in ids:
            continue
        x, y, z = np.mean([p[j] for j in q], axis=0) * 1000 - [0, 1684, 0]
        cheek = 22 <= abs(x) < 42 and -25 <= y < -15
        if z <= 84 or not (cheek or (abs(x) < 22 and -130 <= y < -110)):
            continue
        u, v = np.mean([uv[i, j] for j in q], axis=0)
        values[int(cheek)].append(
            image[int(v * image.shape[0]), int(u * image.shape[1]), 0]
        )
    lower, upper = values
    if not lower or not upper:
        raise ValueError("Missing chin samples. Check the frame.")
    reference = float(np.median(upper))
    return {
        "samples": len(lower),
        "cheek_red": reference,
        "chin_red": float(np.median(lower)),
        "dark": int((np.array(lower) < 0.65 * reference).sum()),
    }


def main():
    import subprocess
    import tempfile

    from PIL import Image

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "portraits",
        nargs="+",
        type=Path,
        help="B19-family .gmesh portraits in the engine checkout",
    )
    parser.add_argument(
        "--part-x-mm",
        required=True,
        type=float,
        help="Signed part position in mm from midline, positive toward image right",
    )
    args = parser.parse_args()
    root = Path("genos-debug")
    root.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        for path in args.portraits:
            dest = Path(tmp) / path.with_suffix(".json").name
            cmd = json.dumps({"command": "save", "path": str(dest)})
            subprocess.run(
                ["target/release/examples/mesh_do", path, cmd, "--no-save", "--full"],
                stdout=subprocess.DEVNULL,
                check=True,
            )
            mesh = json.loads(dest.read_text())["mesh"]
            try:
                result = sweep(mesh, args.part_x_mm)
                with Image.open(mesh["texture"]) as im:
                    result["chin"] = chin(mesh, np.asarray(im.convert("RGB")))
            except (ValueError, KeyError, IndexError, StopIteration, OSError) as error:
                parser.error(
                    f"{path}: invalid portrait, texture or sampling frame ({error})"
                )
            print(json.dumps({"path": str(path), **result}))


if __name__ == "__main__":
    main()
