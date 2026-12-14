"""Build Dunlin's native mesh from measured garment sections."""

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from atlas import bake
from extremities import boot
from forms import pieces, surface_z
from hands import glove
from layers import blouse_details, limbs, patrol_cap, sunglasses
from motion import animate
from portrait import head, helmet
from preview import export_glb
from rig import bind
from shoulders import shirt
from uniform import equipment, leg, sleeve, trousers, vest
from wardrobe import wardrobe


def document(hands):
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
    skin = {}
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
        # The ear and face use different projections. Give their boundary
        # the same vertex IDs so normals continue across the join.
        ids = []
        for pos in (vertices / 1000).round(8).tolist():
            index = skin.get(tuple(pos)) if name in ("ear_l", "ear_r") else None
            if index is None:
                index = len(mesh["vertices"]) + 1
                mesh["vertices"].append([index, *pos])
            if name == "face":
                skin[tuple(pos)] = index
            ids.append(index)
        part["vertices"].extend(ids)
        mesh["faces"].extend(
            [i, f]
            for i, f in enumerate(
                np.array(ids)[triangles].tolist(), len(mesh["faces"]) + 1
            )
        )
    joints = bind(mesh, parts, hands)
    mesh["clips"] = animate(joints)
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
    # Fit the pad surfaces to the same thickness over either top. Keep the
    # blouse as the rest shape used by the default GLB.
    ids = parts["shoulder"]["vertices"]
    x, _, z = np.array([mesh["vertices"][i - 1][1:] for i in ids]).T * 1000
    offset = surface_z("tee", x, z, 1, 1) - surface_z("coat", x, z, 1, 1)
    mesh["correctives"] = [
        {
            "name": "pads_on_tee",
            "driver": "slots",
            "deltas": [
                [i, 0, float(d / 1000), 0] for i, d in zip(ids, offset, strict=True)
            ],
        }
    ]
    # Regions share their parent's vertices and only hide whole faces.
    # Hide only the torso area covered by both sides of the vest.
    for parent, region, covered in [
        ("face", "under_shirt", lambda x, y, z: y < 1.475),
        ("face", "under_collar", lambda x, y, z: y < 1.494),
        ("coat", "under_vest", lambda x, y, z: abs(x) < 0.125 and 1.112 < y < 1.44),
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
    sunglasses()
    patrol_cap()
    shirt(blouse=False)
    shirt(blouse=True)
    helmet()
    vest()
    blouse_details()
    trousers()
    trousers(shorts=True)
    equipment()
    hands = {}
    for s, label in [(-1, "r"), (1, "l")]:
        limbs(s, label)
        leg(s, label)
        sleeve(s, label)
        hands.update(glove(s, label))
        boot(s, label)
    doc = document(hands)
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
        uv = bake(pieces, doc, args.out, args.size, hands)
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
