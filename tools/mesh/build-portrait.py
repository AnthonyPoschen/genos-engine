"""Build a packed B19-family studio and native head from a frontal photo recipe."""

import argparse
import json
import re
import secrets
import subprocess
import tempfile
from pathlib import Path
from shutil import copyfile

import numpy as np
from PIL import Image
from portrait_skin import bake

DEFAULTS = {
    "temple_inset_mm": 0,
    "native_skin": 0,
    "cavity_shade": 0,
    "profile_shift_mm": 0,
    "profile_strength": 1,
    "lip_seal": 0,
    "lid_wrap": 0,
    "sclera_rgb": [197, 183, 172],
    "ear_tuck": 0,
    "ear_drop_mm": 0,
    "crown_drop_mm": 0,
    "forehead_scale": 1,
    "bridge_depth_mm": 0,
    "lip_roll": 0,
    "lip_close_mm": 0,
    "upper_lip_mm": 0,
    "lower_lip_mm": 0,
    "seam_inset_mm": 0,
    "chin_inset_mm": 0,
    "ear_inset_mm": 0,
    "tip_depth_mm": 0,
    "tip_drop_mm": 0,
    "bridge_relax": 0,
    "lip_radius_mm": 7.4,
    "lip_tint": [0.86, 0.67, 0.73],
    "lower_lip_tint": [0, 0, 0],
    "hairline_curve": [83, 85, 91, 84, 72, 54, 38],
    "brow_height_mm": 13,
    "brow_arch_mm": 3,
    "hair_scatter": 0.085,
    "skin_rgb": [186, 131, 106],
    "iris_rgb": [70, 76, 65],
    "hair_rgb": [50, 34, 28],
    "detail": 0.56,
    "part_x_mm": 23,
    "hairline_mm": 83,
    "sideburn_mm": -11,
    "hair_length": 1,
    "brow_density": 1,
    "scalp_count": 8700,
    "nose_drop_mm": 44,
    "mouth_drop_mm": 70,
    "chin_drop_mm": 121,
    "nose_depth_mm": 0,
    "mouth_depth_mm": 0,
    "chin_depth_mm": 0,
    "cheek_scale": 1,
    "jaw_scale": 1,
    "nose_scale": 1,
    "mouth_scale": 1,
    "lip_scale": 1,
}


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Required JSON fields: name, pupils [[left_x,y],[right_x,y]] in pixels. Defaults: "
        + json.dumps(DEFAULTS),
    )
    parser.add_argument("photo", type=Path, help="Frontal upright photograph")
    parser.add_argument("recipe", type=Path, help="JSON settings for the B19 cage")
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/portrait-build"),
        help="Output folder in checkout for studio, maps, resolved settings and native mesh",
    )
    parser.add_argument(
        "--profile",
        type=Path,
        help="Side contour CSV, ascending height above eyes and forward depth in mm",
    )
    args = parser.parse_args()
    out = args.out.resolve().relative_to(Path.cwd())
    recipe = json.loads(args.recipe.read_text())
    if not isinstance(recipe, dict):
        parser.error("Expected a JSON object")
    cfg = DEFAULTS | recipe
    for key, default in DEFAULTS.items():
        value = cfg[key]
        if key == "part_x_mm" and value is None:
            continue
        if isinstance(default, list):
            if not isinstance(value, list) or len(value) != len(default):
                parser.error(f"{key} needs {len(default)} numbers")
            numbers = value
        else:
            numbers = [value]
        if not all(type(x) in (int, float) and np.isfinite(x) for x in numbers):
            parser.error(f"Invalid number for {key}")
        if key.endswith("_rgb") and not all(0 <= x <= 255 for x in numbers):
            parser.error(f"{key} must be in 0..255")
    if (
        type(cfg["bridge_relax"]) != int
        or not 0 <= cfg["bridge_relax"] <= 100
        or cfg["lip_radius_mm"] <= 0
    ):
        parser.error("Use 0–100 bridge iterations and a positive lip radius")
    unknown = set(cfg) - set(DEFAULTS) - {"name", "pupils"}
    if unknown:
        parser.error(f"Unknown fields {unknown}")
    name = cfg.get("name", "")
    if (
        not isinstance(name, str)
        or not re.fullmatch("[A-Za-z][A-Za-z0-9_]{0,39}", name)
        or name
        in [
            "Scalp",
            "Brows",
            "Hair",
            "Camera",
            "Area",
        ]
    ):
        parser.error("Choose a short unique portrait name")
    with Image.open(args.photo) as im:
        eyes = np.array(cfg.get("pupils"), float)
        if eyes.shape != (2, 2) or not (
            eyes[0, 0] < eyes[1, 0] and np.all((eyes >= 0) & (eyes < im.size))
        ):
            parser.error("Two pupils inside the photo are required, image left first")
    if (
        not 0 <= cfg["detail"] <= 1
        or not 0.1 <= cfg["hair_length"] <= 2
        or not 0 <= cfg["brow_density"] <= 3
        or not isinstance(cfg["scalp_count"], int)
        or not 0 <= cfg["scalp_count"] <= 30000
    ):
        parser.error("Invalid detail, length, density or strip budget")
    out.mkdir(exist_ok=True, parents=True)
    meta = out / "settings.json"
    previous = json.loads(meta.read_text()) if meta.exists() else {}
    if previous.get("name") != name and (
        previous
        or any(
            (out / f).exists()
            for f in (
                "colour.png",
                "normal.png",
                "roughness.png",
                name + ".blend",
                name + ".gmesh",
            )
        )
    ):
        parser.error("Choose a separate output directory")
    if not all(
        0 <= cfg[key] <= 1 for key in ("profile_strength", "lip_seal", "lid_wrap")
    ):
        parser.error("Expected profile_strength, lip_seal and lid_wrap between 0 and 1")
    if cfg["lip_seal"] and not args.profile:
        parser.error("lip_seal requires --profile")
    if any(cfg[k] not in (0, 1) for k in ("native_skin", "cavity_shade")):
        parser.error("native_skin and cavity_shade must be zero or one")
    if (out / "colour_roughness.png").exists() and not cfg["native_skin"]:
        parser.error(
            "Use a separate directory to avoid reusing an existing native roughness map"
        )
    if args.profile:
        cfg["profile"] = str(args.profile.resolve().relative_to(Path.cwd()))
    cfg["texture"] = str(out / "colour.png")
    cfg["key"] = previous.get("key", secrets.token_hex(8))
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        work = Path(tmp)
        (work / "settings.json").write_text(json.dumps(cfg, indent=2) + "\n")

        def stage(step):
            subprocess.run(
                [
                    "blender",
                    "-b",
                    "assets/source/dunlin-b19/Evan.blend",
                    "-t",
                    "10",
                    "--python-exit-code",
                    "1",
                    "-P",
                    Path(__file__).with_name("portrait_scene.py"),
                    "--",
                    step,
                    work,
                ],
                check=True,
            )

        stage("unwrap")
        bake(work, args.photo, cfg)
        stage("export")
        for file in work.glob("*.png"):
            copyfile(file, out / file.name)
        cmd = json.dumps({"command": "save", "path": str(out / (name + ".gmesh"))})
        subprocess.run(
            [
                "target/release/examples/mesh_do",
                work / (name + ".json"),
                cmd,
                "--no-save",
                "--full",
            ],
            check=True,
        )
        for file in ["settings.json", name + ".blend"]:
            copyfile(work / file, out / file)


if __name__ == "__main__":
    main()
