"""Build Dunlin's native mesh from measured garment sections."""

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from atlas import bake
from extremities import boot, glove
from forms import pieces
from layers import base_shirt, blouse_details, limbs, patrol_cap, sunglasses
from portrait import head, helmet
from preview import export_glb
from uniform import equipment, leg, sleeve, trousers, vest
from wardrobe import wardrobe


def document():
    mesh = {
        "vertices": [],
        "faces": [],
        "weights": [],
        "bones": [],
        "parts": [],
        "uvs": [],
        "objects": [],
        "slots": [],
        "seams": [],
        "part_seams": [],
        "selection": {"mode": "face", "vertices": [], "edges": [], "faces": []},
        "references": [],
        "clips": [],
    }
    parts = {}
    for name, _, vertices, triangles in pieces:
        part = parts.setdefault(
            name,
            {
                "name": name,
                "parent": None,
                "relation": {"kind": "unique"},
                "vertices": [],
            },
        )
        base = len(mesh["vertices"]) + 1
        for index, pos in enumerate((vertices / 1000).round(8).tolist(), base):
            mesh["vertices"].append([index, *pos])
            part["vertices"].append(index)
        mesh["faces"].extend(
            [i, f]
            for i, f in enumerate((triangles + base).tolist(), len(mesh["faces"]) + 1)
        )
    # The hand and the forearm share one ring inside both cuffs. Hides
    # select whole faces, so each region must own that boundary ring.
    forearms = {
        "name": "forearms",
        "parent": None,
        "relation": {"kind": "unique"},
        "vertices": [],
    }
    for name in ("hand_l", "hand_r"):
        hand = parts[name]
        ids = hand["vertices"]
        forearms["vertices"].extend(
            i for i in ids if mesh["vertices"][i - 1][2] >= 0.913
        )
        hand["vertices"] = [i for i in ids if mesh["vertices"][i - 1][2] <= 0.913]
    parts["forearms"] = forearms
    mesh["slots"] = wardrobe(parts)
    # Regions share their parent's vertices and only hide whole faces.
    # Keep the transition rings inside both possible sleeve openings.
    for parent, region, covered in [
        ("face", "under_shirt", lambda x, y, z: y < 1.475),
        ("face", "under_collar", lambda x, y, z: y < 1.494),
        (
            "coat",
            "under_sleeves",
            lambda x, y, z: abs(x) > 0.158 and abs(z) < 0.077 and 1.302 < y < 1.449,
        ),
        ("coat", "under_vest", lambda x, y, z: 1.112 < y < 1.44),
    ]:
        parts[region] = {
            "name": region,
            "parent": parent,
            "relation": {"kind": "unique"},
            "vertices": [
                i
                for i in parts[parent]["vertices"]
                if covered(*mesh["vertices"][i - 1][1:])
            ],
        }

    mesh["parts"] = list(parts.values())
    return {"format": "genos-mesh-document", "version": 1, "mesh": mesh}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/dunlin"),
        help="Output folder (default genos-debug/dunlin)",
    )
    parser.add_argument(
        "--mesh-do",
        default="target/release/examples/mesh_do",
        help="Genos mesh_do executable",
    )
    parser.add_argument(
        "--size",
        type=int,
        choices=(2048, 4096),
        default=4096,
        help="Atlas side in pixels (default 4096)",
    )
    parser.add_argument(
        "--clay", action="store_true", help="Skip UVs and maps for a form study"
    )
    args = parser.parse_args()
    head()
    helmet()
    sunglasses()
    patrol_cap()
    base_shirt()
    vest()
    blouse_details()
    trousers()
    trousers(shorts=True)
    equipment()
    for s, label in [(-1, "r"), (1, "l")]:
        limbs(s, label)
        leg(s, label)
        sleeve(s, label)
        glove(s, label)
        boot(s, label)
    doc = document()
    args.out.mkdir(exist_ok=True, parents=True)
    dest = args.out / ("dunlin_clay.gmesh" if args.clay else "dunlin.gmesh")
    if args.out.resolve() == Path("assets/characters/dunlin").resolve():
        if args.clay:
            parser.error("Use a scratch directory for clay")
        manifest = json.loads((args.out / "dunlin.manifest").read_text())
        doc["key"] = next(
            f["key"]
            for f in manifest["files"]
            if Path(f["path"]).resolve() == dest.resolve()
        )
    commands = []
    if not args.clay:
        uv = bake(pieces, doc, args.out, args.size)
        export_glb(doc, args.out, uv)
    for view, crop in [("front", [67, 0, 492, 1024]), ("side", [583, 0, 360, 1024])]:
        commands.append(
            {
                "command": "reference_set",
                "name": "dunlin_" + view,
                "view": view,
                "path": "assets/source/dunlin/uniform.png",
                "crop": crop,
                "mirror": view == "side",
                "source": "generated: Dunlin, U.S. Army, Iraq 2003. See assets/source/dunlin/CREDITS.md",
                "licence": "own (generated for this project)",
            }
        )
    commands.append({"command": "save", "path": str(dest)})
    with tempfile.TemporaryDirectory() as temp:
        src = Path(temp) / (dest.stem + ".json")
        src.write_text(json.dumps(doc, separators=(",", ":")))
        subprocess.run(
            [args.mesh_do, src, json.dumps(commands), "--no-save"],
            check=True,
            stdout=subprocess.DEVNULL,
        )
    result = json.loads(
        subprocess.check_output([args.mesh_do, dest, "--no-save"], text=True)
    )
    if result["failures"] or result["triangles"] != len(doc["mesh"]["faces"]):
        raise ValueError(result)
    print(result)


if __name__ == "__main__":
    main()
