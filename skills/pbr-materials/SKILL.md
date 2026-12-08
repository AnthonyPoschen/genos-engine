---
name: pbr-materials
description: Use when a mesh needs materials, colours, wear or dirt, or a full PBR map set (base colour, normal, ORM). Assign a material recipe to each part, tune recipe parameters, bake with genos-mesh-build, read the maps and the legend, and set runtime tints on the mesh asset.
---

# PBR materials

A mesh gets its look from **material recipes**, not from painted images. Each part names a material. The mesh build bakes the recipes into maps. Change a parameter and build again. The record is `docs/systems/material-recipes.md`.

## 1. Assign a material to each part

Use the document command `set_part_material`:

```json
{"command": "set_part_material", "name": "stock", "material": "polymer_black"}
{"command": "set_part_material", "name": "receiver", "material": {"path": "assets/materials/anodized_aluminium.recipe"}}
{"command": "set_part_material", "name": "lid", "material": null}
```

- A **name** (letters, digits, `_`, `-`) is found by the build as `<materials dir>/<name>.recipe`. The default folder is `assets/materials`.
- A **reference** `{path, key}` points at one `.recipe` file. `genos-assets refs` then shows it in uses and used-by.
- A child part with no material takes its parent's. Set the material on the parent part (`body`, `rifle`) and override only the children that differ (`sling`, `scope_lens`).
- The reply gives `faces`: how many faces take that material now. Zero means the part has no whole faces; check the part first.
- Put the materials on the **master** (high) mesh. The bake ray carries the high face's material to the low texel. A face of the high mesh with no material takes its low face's.
- `part` and `parts` list each part's `material`.

## 2. Pick or make a recipe

The starter library is in `assets/materials/`:

| Recipe | Use |
|---|---|
| `multicam_fabric` | Uniform, plate carrier and pouch fabric (camo blotches, weave). Tintable. |
| `nylon_webbing` | Straps, MOLLE rows, slings. Tintable. |
| `polymer_black` | Grips, stocks, handguards, magazines. Tintable, but a tint on black stays near black. |
| `polymer_tan` | Coloured polymer furniture. Light grey base meant for tinting: the colour is 0.55 × `tint`. Default tint is flat dark earth. |
| `anodized_aluminium` | Receivers, rails, scope bodies. Metal. Tintable. |
| `parkerized_steel` | Barrels, bolts, pins. Matte coating; wear shows bare metal. |
| `rubber` | Butt pads, soles, eyecups. |
| `leather` | Boots, gloves, holsters. |
| `skin` | Hands, faces. Set the tone with `tint`. |
| `brass` | Cases and fittings. Metal. |
| `glass_lens` | Optic lenses. Opaque in the renderer. |

To make a variant, copy a recipe to a new file and change it. Then run `genos-assets sync` and `genos-assets check` (0 findings). The file is JSON with `format: "genos-material-recipe"`. A parse error names the field (`params[1].default: 1.4 is outside 0 to 1`).

## 3. Tune parameters

Every recipe has these material parameters. A recipe can change a default or narrow a range in `params`.

| Parameter | Range | Does |
|---|---|---|
| `tint` | `[r, g, b]`, each 0 to 1 | Multiplies the base colour at build time. |
| `wear` | 0 to 1 | Edge wear on convex edges of the high mesh, broken up by chip noise. Flat faces stay clean. Over 0.5 it adds some patches on open faces. 0 is none. |
| `dirt` | 0 to 1 | Dirt in cavities and low AO. 0 is none. |
| `roughness_variation` | 0 to 1 | How much the pattern moves the roughness. |
| `pattern_scale` | metres | The period of the detail pattern. |
| `pattern_strength` | 0 to 1 | How much the pattern moves the colour. |

For one build, override without editing the file:

```sh
genos-mesh-build m4 --param polymer_black.wear=0.5 --param multicam_fabric.tint=0.9,0.85,0.8
```

The material name in `--param` is its legend name: the recipe file stem. MCP `build_game_mesh` takes `params: {"polymer_black.wear": 0.5}` and `materials: "<folder>"`.

To look at one recipe fast, bake swatches:

```sh
cargo run --release -p genos-meshkernel --example material_swatches -- --size 1024 multicam_fabric polymer_black
```

It writes `./genos-debug/material-bake/built/swatches_*.png`.

## 4. Read the maps

`genos-mesh-build` writes these beside the mesh:

| File | Read it for |
|---|---|
| `<name>_albedo.png` | Base colour (sRGB). |
| `<name>_normal.png` | Tangent-space normal. |
| `<name>_orm.png` | R ambient occlusion, G roughness, B metallic. |
| `<name>_material_id.png` | One flat colour per material. A wrong colour is a wrong part material. |
| `<name>_tint_mask.png` | RGBA, one channel per tintable material. |
| `<name>_materials.json` | The legend: index, name, source file, ID colour, mask channel, texel count, parameter values. |

Checks after a build:

1. Each material in `build_report.json` `materials` has `texels` above 0. A material with 0 texels has no faces under any UV.
2. Metallic (ORM blue) is bright only on metal parts. If a fabric part is bright blue, its part has a metal material.
3. `default` with many texels means faces with no material and no part colour. Assign them.
4. A pattern finer than two texels fades out. To see it, raise `--size` or raise `pattern_scale`.
5. Metallic (ORM blue) is 0 or 255, except one texel at a wear line. A wide grey band in it is a bug.
6. Edge wear needs real edges on the high mesh. A smooth sculpt or an edge rounded wider than about 3 mm shows little wear at the default; raise `wear`. Wear lengths are metres.

`--size 4096` works. A 4096 bake of ten swatch boxes took 12.5 s and 2.6 GB peak memory (8 threads). Run it under `systemd-run --user --wait -q -p MemoryMax=8G`.

## 5. Runtime tint

A game recolours a tintable material without a new bake:

```json
{"command": "set_slot", "name": "gear", "maps": {"albedo": "assets/built/soldier/soldier_albedo.png", "orm": "assets/built/soldier/soldier_orm.png", "tint_mask": "assets/built/soldier/soldier_tint_mask.png"}, "tints": [[0.6, 0.65, 0.5], [1, 1, 1]]}
```

- `tints[c]` goes with mask channel `c` (R, G, B, A). The legend's `mask_channel` says which material has which channel.
- A tint multiplies the baked colour. White changes nothing. A tint cannot make a dark material light. For coloured furniture use `polymer_tan`, not `polymer_black`.
- Only the first four recipes with `tintable: true` get a channel. Worn edges are out of the mask, so the tint does not cover bare metal.
- The tint applies when the colour image loads. There is no per-instance GPU tint yet.

## Do not

- Do not paint colours into a texture by hand for a material that a recipe can make.
- Do not put two materials on one part. Split the part (`select_separate`) and give each part its own material.
- Do not raise a recipe default outside its range. Change the range in `params` first, on purpose.
