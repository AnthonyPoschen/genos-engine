"""Rebuild the sockets, nostrils and oral cavity of a static B11 quad portrait."""

import argparse
import json
import re
from pathlib import Path

import numpy as np
import portrait_dental
import portrait_forehead
import portrait_mouth
import portrait_nose
import portrait_orbits
from portrait_surface import relax_angles


def read(path):
    doc = json.loads(path.read_text())
    mesh = doc["mesh"]
    if doc["format"] != "genos-mesh-document" or doc["version"] != 1:
        raise ValueError("expected native version 1")
    for data, fields in [
        (doc, {"format", "version", "key", "mesh"}),
        (mesh, {"vertices", "faces", "parts", "next_vertex", "next_face", "selection"}),
    ]:
        for key, value in data.items():
            if value and key not in fields:
                raise ValueError(f"unsupported field {key}")
    if (
        (mesh["next_vertex"], mesh["next_face"]) != (60523, 60517)
        or any(i != j for i, (j, *_) in enumerate(mesh["vertices"], 1))
        or len(mesh["vertices"]) != 60522
        or len(mesh["faces"]) != 60516
    ):
        raise ValueError("expected an unmodified B11 cage")
    return doc


def run(args):
    paths = [args.document]
    if args.forehead_from:
        paths.append(args.forehead_from)
    target = args.out / "head.json"
    if any(
        target.resolve() == p.resolve() or (target.exists() and target.samefile(p))
        for p in paths
    ):
        raise ValueError("output would replace an input")
    doc = read(args.document)
    if not re.fullmatch("[0-9a-f]{16}", args.key) or args.key == doc["key"]:
        raise ValueError("expected a fresh lowercase hex key")
    doc["key"] = args.key
    report = {
        "source_mtime": args.document.stat().st_mtime,
        "before": portrait_forehead.measure(doc),
    }
    if args.forehead_from:
        portrait_forehead.restore(doc, read(args.forehead_from))
    report["orbits"] = portrait_orbits.build(doc)
    report["nose"] = portrait_nose.build(doc)
    report["mouth"] = portrait_mouth.build(doc)
    # Separate thin commissure triangles without moving teeth or the nose.
    m = doc["mesh"]
    xyz = np.array(m["vertices"])[:, 1:] * 1000
    x, y, z = xyz.T
    move = (abs(x) < 27) & (abs(y - 1614) < 9) & (z > 110)
    faces = np.array([q for _, q in m["faces"]]) - 1
    relax_angles(xyz, faces[move[faces].any(1)], move)
    for i in np.flatnonzero(move):
        m["vertices"][i][1:] = (xyz[i] / 1000).tolist()
    report["dental"] = portrait_dental.build(doc)
    portrait_mouth.open_jaw(doc, args.jaw)
    portrait_dental.open_jaw(doc, args.jaw)
    report["after"] = portrait_forehead.measure(doc)
    m = doc["mesh"]
    # Every replacement patch must reuse the boundary with opposite winding.
    q = np.array([row for _, row in m["faces"]])
    a, b = q.ravel(), np.roll(q, 1, axis=1).ravel()
    n = m["next_vertex"]
    edges = np.sort(a * n + b)
    if (
        q.shape[1] != 4
        or a.min() < 1
        or a.max() >= n
        or np.any(a == b)
        or np.any(np.diff(edges) == 0)
        or not np.array_equal(edges, np.sort(b * n + a))
    ):
        raise ValueError("broken quad seam")
    report["quads"] = len(q)
    data = json.dumps(doc, separators=(",", ":"), allow_nan=False)
    args.out.mkdir(exist_ok=True, parents=True)
    target.write_text(data)
    print(json.dumps(report, allow_nan=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "document", type=Path, help="registered B11 static head JSON in metres"
    )
    parser.add_argument(
        "--key", required=True, help="fresh 16-digit lowercase hex document key"
    )
    parser.add_argument(
        "--forehead-from",
        type=Path,
        help="same subject before fitting, with identical topology",
    )
    parser.add_argument(
        "--jaw", type=float, default=0, help="jaw fraction 0 (rest) to 1 (six degrees)"
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/anatomy"),
        help="directory for head.json (genos-debug/anatomy)",
    )
    try:
        run(parser.parse_args())
    except (OSError, ValueError, TypeError, IndexError, KeyError) as exc:
        parser.error(str(exc))
