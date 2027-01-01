"""Matched one-subdivision first-hit depths in mm, from B11 camera directions."""

import argparse
import csv
import runpy
import sys
from pathlib import Path

import numpy as np

out = Path("genos-debug/portrait-comparison")
root = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("candidate", type=Path, help="candidate native JSON")
parser.add_argument("--out", type=Path, default=out, help="directory for residuals.csv")
parser.add_argument(
    "--b15",
    action="store_true",
    help="compare with B15 and measure depth relative to its surface instead of B12",
)
args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
probe = runpy.run_path(str(root / "tools/mesh/verify-face-views.py"))
source = root / "assets/source/dunlin-b11"
paths = {
    k: root / f"assets/built/dunlin-{k.lower()}/head.json"
    for k in ("B12", "B13", "B14")
}
baseline = "B15" if args.b15 else "B12"
if args.b15:
    paths[baseline] = root / "assets/built/dunlin-b15/head.json"
paths["candidate"] = args.candidate.resolve()
for label, path in paths.items():
    print(label, path, path.stat().st_mtime)
trees = {label: probe["surface"](path) for label, path in paths.items()}
angles = {"front": (0, 0), "three": (-28, 9), "low": (32, -24), "profile": (-71, -6)}
rows = []
with np.load(source / "scan-fit.npz") as fit, np.load(source / "scan-test.npz") as test:
    for name, angle in angles.items():
        a, e = np.radians(angle)
        d = np.array([np.sin(a) * np.cos(e), np.sin(e), np.cos(a) * np.cos(e)])
        u = np.array([np.cos(a), 0, -np.sin(a)])
        v = np.cross(d, u)
        grid = (
            [0, 1655, 115]
            + d * 180
            + np.arange(-85, 85)[:, None, None] * u
            + np.arange(-105, 105)[None, :, None] * v
        )
        points = np.array(
            [
                tuple(hit)
                for origin in grid.reshape(-1, 3)
                if (hit := trees[baseline].ray_cast(origin, -d)[0]) is not None
            ]
        )
        for target, p in [
            ("Lee", fit["front"][:, :3] if name == "front" else test[name]),
            (baseline, points),
        ]:
            masks = probe["regions"](p)
            if target == baseline:
                x, y, z = p.T
                masks["eye_zone"] = (
                    np.hypot((abs(x) - 31.5) / 16, (y - 1684) / 10) <= 1.05
                ) & (z > 82)
            use = np.logical_or.reduce(list(masks.values()))
            for label, tree in trees.items():
                depth = np.array(
                    [
                        np.nan if t is None else t
                        for row in p[use]
                        for t in [tree.ray_cast(row + 180 * d, -d)[3]]
                    ]
                )
                errors = np.minimum(12, np.nan_to_num(np.abs(depth - 180), nan=12))
                for region, mask in masks.items():
                    region_mask = mask[use]
                    misses = np.isnan(depth[region_mask]).sum()
                    rays = region_mask.sum()
                    assert rays > 100
                    rows.append(
                        {
                            "target": target,
                            "view": name,
                            "region": region,
                            "model": label,
                            "rays": rays,
                            "misses": misses,
                            "visible_pct": round(100 * (1 - misses / rays), 3),
                            "mean_mm": round(errors[region_mask].mean(), 4),
                        }
                    )
args.out.mkdir(parents=True, exist_ok=True)
with (args.out / "residuals.csv").open("w") as fh:
    w = csv.DictWriter(fh, fieldnames=list(rows[0]), lineterminator="\n")
    w.writeheader()
    w.writerows(rows)
for target in ("Lee", baseline):
    print(target, *trees, "[mm / misses / total rays]")
    for region in ("whole", "orbits", "eye_zone", "cheeks", "nose", "lips"):
        table = []
        for label in trees:
            subset = [
                row
                for row in rows
                if (row["target"], row["region"], row["model"])
                == (target, region, label)
            ]
            if not subset:
                continue
            table.append(
                f"{np.mean([r['mean_mm'] for r in subset]):.3f}/{sum(r['misses'] for r in subset)}/{sum(r['rays'] for r in subset)}"
            )
        if table:
            print(region, *table)
