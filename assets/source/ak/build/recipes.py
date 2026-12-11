"""recipes.py ROOT: write the AK material recipes into ROOT/assets/materials/.

The recipes are the record; this script only keeps their text in one place
while they are tuned. Run `genos-assets sync` and `genos-assets check` after.
"""
import json
import os
import sys

R = {
    "blued_steel": {
        "description": "Blued (black oxide) steel: AK-pattern barrels, gas blocks, sights, muzzle devices, pins and steel magazines. A thin dark blue-black oxide on steel, so it is metal with a soft sheen. Wear rubs the oxide off high and handled edges to bright grey steel; dirt is brown-black grime and oil in the recesses.",
        "base_color": [0.032, 0.034, 0.042], "roughness": 0.5, "metallic": 1, "pattern": "brushed_metal",
        "wear_color": [0.46, 0.46, 0.47], "wear_roughness": 0.24, "wear_metallic": 1, "dirt_color": [0.045, 0.035, 0.024],
        "params": [{"name": "wear", "default": 0.2, "min": 0, "max": 1}, {"name": "dirt", "default": 0.3, "min": 0, "max": 1},
                   {"name": "pattern_strength", "default": 0.45, "min": 0, "max": 1}, {"name": "roughness_variation", "default": 0.45, "min": 0, "max": 1}]},
    "wood_laminate": {
        "description": "Laminated birch with a red-brown stain and varnish (AKM-pattern buttstocks and handguards): plies about 1.2 mm thick glued parallel to the sides, so a curved face cuts them into contour stripes. Satin varnish. Wear rubs the stain and varnish off handled areas and edges to light raw wood (not metal); dirt is dark grime.",
        "base_color": [0.12, 0.035, 0.018], "roughness": 0.42, "metallic": 0, "pattern": "wood_laminate",
        "wear_color": [0.38, 0.21, 0.1], "wear_roughness": 0.72, "wear_metallic": 0, "dirt_color": [0.05, 0.035, 0.022],
        "params": [{"name": "wear", "default": 0.2, "min": 0, "max": 1}, {"name": "dirt", "default": 0.3, "min": 0, "max": 1},
                   {"name": "pattern_scale", "default": 0.0012}, {"name": "pattern_strength", "default": 0.9, "min": 0, "max": 1},
                   {"name": "roughness_variation", "default": 0.2, "min": 0, "max": 1}, {"name": "relief", "default": 0.03, "min": 0, "max": 1}]},
    "wood_plain": {
        "description": "Solid hardwood (birch or beech) with a dark red-brown shellac (plain AK-pattern furniture): growth rings and fibres along the part's length. Satin finish. Wear rubs the shellac off handled areas and edges to light raw wood; dirt is dark grime.",
        "base_color": [0.16, 0.055, 0.024], "roughness": 0.45, "metallic": 0, "pattern": "wood_grain",
        "wear_color": [0.44, 0.27, 0.13], "wear_roughness": 0.7, "wear_metallic": 0, "dirt_color": [0.05, 0.035, 0.022],
        "params": [{"name": "wear", "default": 0.2, "min": 0, "max": 1}, {"name": "dirt", "default": 0.3, "min": 0, "max": 1},
                   {"name": "pattern_scale", "default": 0.0035}, {"name": "pattern_strength", "default": 0.85, "min": 0, "max": 1},
                   {"name": "roughness_variation", "default": 0.2, "min": 0, "max": 1}, {"name": "relief", "default": 0.03, "min": 0, "max": 1}]},
    "bakelite": {
        "description": "Glass-filled phenolic resin (bakelite): red-brown AK-pattern pistol grips and magazines. A deep plum-brown, moulded with a satin sheen. Wear polishes edges to a lighter orange-brown (not metal); dirt is dark grime.",
        "base_color": [0.12, 0.035, 0.022], "roughness": 0.38, "metallic": 0, "pattern": "polymer_grain",
        "wear_color": [0.32, 0.11, 0.05], "wear_roughness": 0.3, "wear_metallic": 0, "dirt_color": [0.05, 0.035, 0.022],
        "params": [{"name": "wear", "default": 0.2, "min": 0, "max": 1}, {"name": "dirt", "default": 0.25, "min": 0, "max": 1},
                   {"name": "pattern_strength", "default": 0.3, "min": 0, "max": 1}, {"name": "relief", "default": 0.08, "min": 0, "max": 1}]},
}

root = sys.argv[1]
for name, body in R.items():
    path = os.path.join(root, "assets/materials", name + ".recipe")
    doc = {"format": "genos-material-recipe", "version": 1}
    if os.path.exists(path):
        old = json.load(open(path))
        if "key" in old:
            doc["key"] = old["key"]
    doc.update(body)
    with open(path, "w") as f:
        f.write(json.dumps(doc, indent=2) + "\n")
    print("wrote", path)
