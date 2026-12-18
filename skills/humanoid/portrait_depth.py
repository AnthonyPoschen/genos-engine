"""Probe facial depths on a +Z-facing native document against registered portrait pixels."""

import argparse
import json
import math
import subprocess
import sys
from pathlib import Path


def targets(spec):
    f, s = spec["front"], spec["side"]
    direction = {"right": 1, "left": -1}[s["facing"]]
    if min(f["px_per_mm"], s["px_per_mm"]) <= 0:
        raise ValueError("Portrait scales must be positive")
    for name, u, v, side_u, side_v, kind in spec["landmarks"]:
        if kind not in ("outline", "rear", "paired", "estimate"):
            raise ValueError(f"{name} has unknown landmark type {kind}")
        x = (u - f["centre_u"]) / f["px_per_mm"]
        y = spec["eye_height_mm"] + (f["eye_v"] - v) / f["px_per_mm"]
        other_y = spec["eye_height_mm"] + (s["eye_v"] - side_v) / s["px_per_mm"]
        depth = spec["ear_depth_mm"] + direction * (side_u - s["ear_u"]) / s["px_per_mm"]
        if not all(math.isfinite(n) for n in (x, y, depth, other_y)):
            raise ValueError(f"{name} has non-finite coordinates")
        yield name, kind, x, y, depth, other_y - y


def measure(tool, doc, rows):
    requests = [
        {
            "command": "probe",
            "center": [0, 0, 0],
            "yaw": 180 if kind == "rear" else 0,
            "at": [(-x if kind == "rear" else x) / 1000, y / 1000],
        }
        for _, kind, x, y, _, _ in rows
    ]
    # A frontal ray can hit the cheek before a proposed jaw or eye point.
    # Check the other view independently before interpreting a large residual.
    for _, kind, x, y, target, _ in rows:
        if kind in ("paired", "estimate"):
            sign = 1 if x >= 0 else -1
            requests.append(
                {
                    "command": "probe",
                    "center": [0, 0, 0],
                    "yaw": sign * 90,
                    "at": [-sign * target / 1000, y / 1000],
                }
            )
    if not requests:
        raise ValueError("No landmarks to probe")
    run = subprocess.run(
        [tool, doc, "-", "--no-save", "--full"],
        input=json.dumps(requests),
        text=True,
        capture_output=True,
        check=False,
    )
    if run.returncode:
        raise SystemExit(run.stderr or run.stdout)
    replies = json.loads(run.stdout)["replies"]
    if len(replies) != len(requests):
        raise ValueError("Incomplete probe results")
    side_hits = iter(replies[len(rows) :])
    for row, hit in zip(rows, replies[: len(rows)], strict=True):
        name, kind, x, y, target, dy = row
        z = hit["point"][2] * 1000 if hit.get("hit") else None
        side_delta = None
        if kind in ("paired", "estimate"):
            side = next(side_hits)
            if side.get("hit"):
                side_delta = abs(side["point"][0]) * 1000 - abs(x)
        yield {
            "name": name,
            "kind": kind,
            "x": x,
            "y": y,
            "dy": dy,
            "target": target,
            "z": z,
            "delta": None if z is None else z - target,
            "side_delta": side_delta,
            "part": hit.get("part"),
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("doc", help="Uncovered mesh in metres (.json or .gmesh)")
    parser.add_argument("registration", type=Path, help="Landmark JSON as described in HEAD.md")
    parser.add_argument("--mesh-do", default="mesh_do", help="Path to the mesh_do executable")
    parser.add_argument("--json", action="store_true", help="Emit all rows as JSON in mm")
    parser.add_argument(
        "--limit", type=float, help="Fail if an observed depth or height mismatch exceeds this many mm"
    )
    args = parser.parse_args()
    if args.limit is not None and (not math.isfinite(args.limit) or args.limit <= 0):
        parser.error("--limit must be a positive finite distance")
    spec = json.loads(args.registration.read_text())
    rows = list(targets(spec))
    parts = spec.get("expected_parts", {})
    if not isinstance(parts, dict) or not all(isinstance(v, str) and v for v in parts.values()):
        parser.error("expected_parts must map landmarks to nonempty mesh part names")
    missing = parts.keys() - {row[0] for row in rows}
    if missing:
        parser.error(f"expected_parts names unknown landmarks {sorted(missing)}")
    data = list(measure(args.mesh_do, args.doc, rows))
    if args.json:
        print(json.dumps(data, indent=2))
    else:
        print(
            "landmark            type            x       y      dy  target  actual   delta  sideDX  part (mm)"
        )
        for r in data:
            numbers = "".join(
                f"{r[col]:8.2f}" if r[col] is not None else "    MISS"
                for col in ("x", "y", "dy", "target", "z", "delta")
            )
            side = "       -" if r["side_delta"] is None else f"{r['side_delta']:8.2f}"
            print(f"{r['name']:20}{r['kind']:10}{numbers}{side}  {r['part']}")
    for r in data:
        expected = parts.get(r["name"])
        if expected is not None and r["part"] != expected:
            print(f"{r['name']} hit {r['part']!r}, expected {expected!r}", file=sys.stderr)
            raise SystemExit(1)
        if r["delta"] is None or not math.isfinite(r["delta"]):
            raise SystemExit(1)
        if (
            args.limit is not None
            and r["kind"] != "estimate"
            and max(abs(r["delta"]), abs(r["dy"])) > args.limit
        ):
            raise SystemExit(1)


if __name__ == "__main__":
    main()
