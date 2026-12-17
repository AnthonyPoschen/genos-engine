#!/usr/bin/env python3
"""Measure the bind surface or find the worst skin deformations across a native Genos clip."""

import argparse
import heapq
import itertools
import json
import math
import subprocess
import tempfile
from pathlib import Path

from deformation import DeformationScan

DEFAULT_TOOL = Path(__file__).resolve().parents[2] / "target/release/examples/mesh_do"


def finite(text):
    value = float(text)
    if not math.isfinite(value):
        raise ValueError("Expected a finite number")
    return value


def limits(items):
    result = {}
    for spec in items:
        name, _, raw = spec.partition("=")
        if not name or not raw or name in result:
            raise ValueError("Supply each limit once as METRIC=MAX")
        result[name] = finite(raw)
        if result[name] < 0:
            raise ValueError(f"Negative limit for {name}")
    return result


def schedule(clip, times, fps):
    duration = clip["duration"]
    if times:
        if min(times) < 0 or max(times) > duration:
            raise ValueError(f"Choose times from 0 to {duration} seconds")
        return iter(sorted(set(times)))
    frames = {0.0, duration}
    frames.update(k["time"] for track in clip["tracks"] for k in track["keys"])
    if fps is None:
        return iter(sorted(frames))
    if fps <= 0:
        raise ValueError("--fps must be positive")
    grid = (i / fps for i in range(math.ceil(duration * fps)))
    return (t for t, _ in itertools.groupby(heapq.merge(sorted(frames), grid)))


def native(tool, path, commands):
    reply = subprocess.run(
        [tool, path, "-", "--no-save", "--full"],
        input=json.dumps(commands),
        capture_output=True,
        text=True,
        check=False,
    )
    if reply.returncode:
        raise ValueError((reply.stderr or reply.stdout)[:600])
    return json.loads(reply.stdout.splitlines()[0])["replies"]


def load(args, temp):
    if not args.document.is_file():
        raise ValueError(f"Missing mesh {args.document}")
    commands = []
    if args.clips:
        clips = json.loads(args.clips.read_text())["clips"]
        chosen = find_clip(clips, args.clip)
        commands.append(
            {
                "command": "set_clip",
                "name": args.clip,
                "tracks": chosen["tracks"],
                "duration": chosen["duration"],
            }
        )
    commands.append({"command": "save", "path": str(temp)})
    native(args.mesh_do, args.document, commands)
    return json.loads(temp.read_text())


def find_clip(clips, name):
    matches = [c for c in clips if c["name"] == name]
    if len(matches) != 1:
        raise ValueError(f"Expected one clip named {name}. Use --clips for an external set.")
    return matches[0]


def sampling_copy(doc, clip, ids):
    """Skin only the selected vertices, keeping the original IDs and all driving bones."""
    mesh = doc["mesh"]
    # Active clothing shapes can alter the bind surface before skinning.
    if any(o.get("shapes") for s in mesh["slots"] for o in s["options"]):
        return doc
    keep = set(ids)
    subset = {
        "vertices": [v for v in mesh["vertices"] if v[0] in keep],
        "weights": [w for w in mesh["weights"] if w[0] in keep],
        "bones": mesh["bones"],
        "clips": [clip],
        "correctives": [
            dict(c, deltas=deltas)
            for c in mesh["correctives"]
            if (deltas := [d for d in c["deltas"] if d[0] in keep])
        ],
        "faces": [],
        "uvs": [],
        "objects": [],
        "seams": [],
        "parts": [],
        "slots": [],
        "references": [],
        "selection": {"mode": "face", "vertices": [], "edges": [], "faces": []},
    }
    return {"format": doc["format"], "version": doc["version"], "mesh": subset}


def samples(args, path, times, vertices):
    # Bound the total vertex replies held by mesh_do and Python at once.
    batch = min(64, max(1, 150_000 // vertices))
    while chunk := list(itertools.islice(times, batch)):
        jobs = [{"command": "sample_clip", "name": args.clip, "time": t} for t in chunk]
        yield from zip(chunk, native(args.mesh_do, path, jobs), strict=True)


def screen(args, temp):
    thresholds = limits(args.limit)
    doc = load(args, temp)
    mesh = doc["mesh"]
    scan = DeformationScan(mesh, part=args.part, bones=args.bone, bounds=args.bounds)
    if args.rest:
        sample = {"vertices": [{"id": i, "position": point} for i, *point in mesh["vertices"]]}
        poses = [(None, sample)]
    else:
        clip = find_clip(mesh["clips"], args.clip)
        times = schedule(clip, args.time, args.fps)
        subset = sampling_copy(doc, clip, scan.vertex_ids)
        if subset is not doc:
            temp.write_text(json.dumps(subset, separators=(",", ":")))
        poses = samples(args, temp, times, len(subset["mesh"]["vertices"]))
        del subset
    del doc, mesh
    metrics = {}
    count = 0
    peak_sample = None
    for time, sample in poses:
        count += 1
        try:
            measured = scan.measure(sample, thresholds)
        except ValueError as err:
            where = "Bind pose" if args.rest else f"{args.clip} at {time} s"
            raise ValueError(f"{where}, {err}") from err
        unknown = thresholds.keys() - measured.keys()
        if unknown:
            raise ValueError(f"Unknown limits {sorted(unknown)}. Choose from {sorted(measured)}")
        if args.heatmap and args.peak not in measured:
            raise ValueError(f"Unknown --peak {args.peak}. Choose from {sorted(measured)}")
        for name, finding in measured.items():
            row = metrics.setdefault(name, {"value": None, "measured": 0, "over_limit": 0})
            value = finding["value"]
            if value is None:
                continue
            row["measured"] += 1
            if name in thresholds and value > thresholds[name]:
                row["over_limit"] += 1
            if row["value"] is None or value > row["value"]:
                row.update(finding, time=time)
                if args.heatmap and name == args.peak:
                    peak_sample = sample
    failures = [name for name in thresholds if metrics[name]["over_limit"] or not metrics[name]["measured"]]
    report = {
        "clip": args.clip,
        "samples": count,
        "vertices": len(scan.vertex_ids),
        "limits": thresholds,
        "metrics": metrics,
        "failures": failures,
    }
    if args.heatmap:
        if peak_sample is None:
            raise ValueError(f"No measurements for --peak {args.peak}")
        from deformation_map import save_map

        path = (args.out or Path("genos-debug/deformation")) / "deformation.png"
        report["heatmap"] = save_map(
            scan,
            scan.points(peak_sample),
            path,
            clip=args.clip,
            time=metrics[args.peak]["time"],
            metric=args.peak,
            view=args.view or [-58, -10],
            limits=thresholds,
        )
    return report


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Print worst cases as JSON. Exit 1 for a failed limit, 2 for invalid input.",
    )
    parser.add_argument("document", type=Path, help="native .gmesh or JSON mesh document")
    parser.add_argument(
        "--mesh-do", type=Path, default=DEFAULT_TOOL, help="mesh_do binary (default release example)"
    )
    parser.add_argument("--clips", type=Path, help="external .clips file instead of inline clips")
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--clip", help="name of the clip to inspect")
    source.add_argument(
        "--rest", action="store_true", help="inspect the unposed bind surface once, without a clip"
    )
    parser.add_argument("--part", help="restrict to a mesh part")
    parser.add_argument(
        "--bone",
        action="append",
        default=[],
        help="each face vertex must have weight on at least one listed bone, repeat for more",
    )
    parser.add_argument(
        "--bounds",
        type=finite,
        nargs=6,
        metavar=("XMIN", "YMIN", "ZMIN", "XMAX", "YMAX", "ZMAX"),
        help="use only faces completely inside these bounds at rest, in metres",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--time", type=finite, action="append", help="inspect only these seconds, repeat for more poses"
    )
    mode.add_argument(
        "--fps", type=finite, help="add regular samples per second to all keys and both endpoints"
    )
    parser.add_argument(
        "--limit",
        action="append",
        default=[],
        metavar="METRIC=MAX",
        help="repeat to check stretch, compression, area_loss, area_gain, shear_deg, fold_deg, twist_deg, crowding, aspect, bend_deg or corner_deg",
    )
    parser.add_argument(
        "--heatmap",
        action="store_true",
        help="save one wireframe PNG for the bind pose and peak sample (requires Pillow)",
    )
    parser.add_argument(
        "--peak", metavar="METRIC", help="choose the peak sample for --heatmap (default stretch)"
    )
    parser.add_argument(
        "--view",
        type=finite,
        nargs=2,
        metavar=("YAW", "PITCH"),
        help="heat map camera in degrees (default -58 -10, front 0 0)",
    )
    parser.add_argument("--out", type=Path, help="heat map directory (default genos-debug/deformation)")
    args = parser.parse_args()
    if not args.heatmap and (args.peak is not None or args.view or args.out):
        parser.error("--peak, --view and --out require --heatmap")
    if args.peak is None:
        args.peak = "stretch"
    if args.rest and (args.clips or args.time or args.fps is not None):
        parser.error("--rest cannot be combined with --clips, --time or --fps")
    try:
        with tempfile.TemporaryDirectory() as tmp:
            report = screen(args, Path(tmp) / args.document.with_suffix(".json").name)
        print(json.dumps(report, indent=2, allow_nan=False))
    except (KeyError, ValueError, IndexError, TypeError, OSError, ArithmeticError, ImportError) as error:
        parser.error(str(error))
    return int(bool(report["failures"]))


if __name__ == "__main__":
    raise SystemExit(main())
