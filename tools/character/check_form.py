#!/usr/bin/env python3
"""Check named continuous surfaces and rest contacts on a saved Genos character."""

import argparse
import hashlib
import json
import math
import subprocess
import sys
from pathlib import Path


def contact(value):
    outer, separator, inner = value.partition(":")
    parts, under = outer.split(","), inner.split(",")
    if not separator or "" in parts + under:
        raise argparse.ArgumentTypeError("expected PART,...:UNDER,...")
    return {"command": "contact_check", "parts": parts, "under": under}


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("document", type=Path, help="native .gmesh or JSON document")
    parser.add_argument(
        "--mesh-do",
        default="target/release/examples/mesh_do",
        help="path to the mesh_do executable",
    )
    parser.add_argument(
        "--surface",
        action="append",
        required=True,
        help="one continuous part including children, repeat for each",
    )
    parser.add_argument(
        "--separate",
        action="append",
        default=[],
        help="detached child to exclude from a single surface, repeat for each",
    )
    parser.add_argument(
        "--contact",
        action="append",
        default=[],
        type=contact,
        help="PART,...:UNDER,... at rest, repeat for each mounting surface",
    )
    parser.add_argument(
        "--max-gap-mm",
        type=float,
        help="maximum sampled gap in millimeters, required for contact checks",
    )
    parser.add_argument(
        "--references",
        action="store_true",
        help="require consistent credited front and side views",
    )
    args = parser.parse_args()
    if args.separate and len(args.surface) != 1:
        parser.error("--separate applies to one --surface")
    if args.contact and (
        args.max_gap_mm is None
        or not math.isfinite(args.max_gap_mm)
        or args.max_gap_mm < 0
    ):
        parser.error("--contact requires a finite nonnegative --max-gap-mm")
    return args


def check(args):
    path = args.document
    with path.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()[:12]
    commands = [
        {"command": "evaluate", "body": part, "separate": args.separate}
        for part in args.surface
    ]
    commands.extend(args.contact)
    if args.references:
        commands.append({"command": "reference_check"})
    result = subprocess.run(
        [args.mesh_do, path, "-", "--no-save", "--full"],
        input=json.dumps(commands),
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode:
        raise ValueError(result.stderr.strip())
    data = json.loads(result.stdout)
    replies = data.get("replies", [data])
    failed = False
    for cmd, row in zip(commands, replies, strict=True):
        if cmd["command"] == "evaluate":
            body = row["body"]
            print(
                f"{body['part']}  islands {body['skin_islands']}  folds {body['folds']}  "
                f"degenerate {body['degenerate']}  slivers {body['sliver_fraction']:.2%}"
            )
            if row["ok"] is not True or body["faces"] == 0:
                failed = True
                print(*row["failures"], sep="\n")
        elif cmd["command"] == "contact_check":
            for name, part in zip(cmd["parts"], row["parts"], strict=True):
                gap = part["max_gap"] * 1000
                if name != part["part"] or not math.isfinite(gap):
                    raise ValueError(f"invalid contact result for {name}")
                print(
                    f"{name} on {','.join(cmd['under'])}  judged {part['judged']}  inside {part['inside']}  max {gap:.3f} mm"
                )
                if not part["judged"] or part["inside"] or gap > args.max_gap_mm:
                    failed = True
        else:
            refs = row["references"]
            views = {
                r["view"] for r in refs if r["source"].strip() and r["licence"].strip()
            }
            print("credited views", sorted(views), *row["problems"])
            if not row["consistent"] or not {"front", "side"} <= views:
                failed = True
    print("FAIL" if failed else "PASS", path, digest)
    return int(failed)


if __name__ == "__main__":
    try:
        sys.exit(check(arguments()))
    except (OSError, ValueError, TypeError, KeyError) as error:
        print("ERROR", error, file=sys.stderr)
        sys.exit(3)
