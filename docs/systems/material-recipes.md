# Material recipes

Status: built. The mesh build (`genos-mesh-build`, MCP `build_game_mesh`) bakes a full PBR set from part materials. Skill: [`skills/pbr-materials/SKILL.md`](../../skills/pbr-materials/SKILL.md).

## Goal

Every built mesh ships a full PBR set: base colour, a tangent-space normal map, and a packed ORM map (R ambient occlusion, G roughness, B metallic). A material is a parameterised recipe, not a painted image. An author or an agent changes the colour, the wear or the dirt of a material and builds again. A game changes the tint of a material region at run time without a build.

The first users are a high-detail soldier and separate weapon meshes (an M4 with attachments). One recipe library serves all of them.

## Intent

- A part of a mesh document names its material. The faces of the part take that material. A child part without a material takes the material of its nearest parent that has one, as part colours do.
- A part material is a **material name** (a word, such as `skin`) or an **asset reference** to a material recipe file (`{"path", "key"}`, ADR 0047). The build finds a name as `<materials dir>/<name>.recipe`. The default materials directory is `assets/materials`.
- A **material recipe** is a plain JSON file with the extension `.recipe` (format `genos-material-recipe`). It is a new asset kind, `material_recipe`. The older line-based `.material` file stays the `material` kind.
- A recipe holds a base colour, a roughness and a metallic value, a **detail pattern** and its scale, and named **material parameters**. Each parameter has a name, a default, and a range, as the animator parameters do.
- The bake is deterministic. The same mesh, recipes, parameters and options give the same bytes.
- A texel shows one material. The bake never blends two materials in one texel, so a parameter change of one material changes only the texels of that material.

## Recipe file

```json
{
  "format": "genos-material-recipe",
  "version": 1,
  "key": "…",
  "base_color": [0.33, 0.31, 0.24],
  "roughness": 0.85,
  "metallic": 0.0,
  "pattern": "fabric_weave",
  "wear_color": [0.55, 0.52, 0.44],
  "wear_roughness": 0.9,
  "wear_metallic": 0.0,
  "dirt_color": [0.10, 0.08, 0.06],
  "camo": { "colors": [[…], […]], "scale": 0.12 },
  "tintable": true,
  "params": [
    { "name": "wear", "default": 0.3, "min": 0, "max": 1 },
    { "name": "tint", "default": [1, 1, 1] }
  ]
}
```

Colours are linear RGB, each channel 0 to 1. Lengths are metres.

| Field | Meaning | Default |
|---|---|---|
| `base_color`, `roughness`, `metallic` | The clean surface. Required. | — |
| `pattern` | The detail pattern: `none`, `fabric_weave`, `nylon_webbing`, `polymer_grain`, `stipple`, `knurling`, `brushed_metal`, `parkerized`, `rubber`, `leather`, `skin`. | `none` |
| `wear_color`, `wear_roughness`, `wear_metallic` | What edge wear shows. | the base, lighter, same roughness and metallic |
| `dirt_color` | What dirt in a cavity shows. | `[0.1, 0.085, 0.07]` |
| `camo` | Optional macro pattern: two to six `colors` picked by smooth noise of the period `scale`. | none |
| `tintable` | The material gets a tint mask channel. | `false` |
| `params` | Overrides of the parameter defaults and ranges. | the built-in ones |

### Material parameters

| Name | Range | Default | Effect |
|---|---|---|---|
| `tint` | each channel 0 to 1 | `[1, 1, 1]` | Multiplies the base colour (build time). |
| `wear` | 0 to 1 | 0.25 | Edge wear on convex curvature. 0 is none. |
| `dirt` | 0 to 1 | 0.3 | Dirt in cavities (concave curvature and low AO). 0 is none. |
| `roughness_variation` | 0 to 1 | 0.3 | How much the pattern and noise move the roughness. |
| `pattern_scale` | 0.0002 to 1 m | per pattern | The period of the detail pattern. |
| `pattern_strength` | 0 to 1 | 0.5 | How much the pattern moves the base colour. |

A recipe may change a default or narrow a range. A default outside its range is an error. An unknown parameter name is an error. A parse error names the field, for example `params[1].default: 1.4 is outside 0 to 1`.

A build-time override is `--param <material>.<name>=<value>` on `genos-mesh-build`, or `params` on MCP `build_game_mesh`. A value outside the range is an error.

## Bake

The existing high-to-low bake casts one ray per texel from the low cage to the high master. That ray now also carries the material of the face it hits.

1. Faces to materials. The build reads the part materials on the master. A texel whose high face has no material takes the material of its low face. A face of no material part takes its part colour, or neutral grey.
2. Material ID map. One material index per texel, before padding. Padding copies the nearest covered texel's index and colours; it never averages two materials.
3. Per texel, from the recipe and the baked AO, curvature and cavity:
   - base colour = recipe base (or camo colour) × pattern × `tint`;
   - edge wear blends to the wear colour, roughness and metallic where convex curvature passes `1 − wear`;
   - dirt blends to the dirt colour, raises roughness and clears metallic where cavity × `dirt` is high;
   - cavity = concave curvature + (1 − AO), clamped to 0 to 1;
   - a pattern finer than two texels fades out, so a 4096 bake and a 512 bake of the same recipe do not alias.
4. Outputs, at `--size` (4096 works):

| File | Content |
|---|---|
| `<name>_albedo.png` | Base colour (sRGB). |
| `<name>_normal.png` | Tangent-space normal (unchanged). |
| `<name>_orm.png` | R AO, G roughness, B metallic (linear). |
| `<name>_ao.png`, `<name>_curvature.png` | Unchanged inputs. |
| `<name>_material_id.png` | One flat colour per material (a probe). |
| `<name>_tint_mask.png` | RGBA: one channel per tintable material, 1 on that material, 0 under edge wear. |
| `<name>_materials.json` | The legend: index, name, source, ID colour, mask channel, texel count, parameter values. |

`build_report.json` lists the same files and each material's texel count.

## Runtime tint

What the engine has: the renderer `Surface` holds one colour atlas rect, one roughness and one metallic per surface. It has no mask, no per-instance colour, and no material parameter. `genos-meshasset` slots hold maps by name and do not draw.

What this change adds (the smallest correct step):

- `genos-meshasset`: a `tint_mask` map on a slot, and `tints` on a slot (up to four colours, R G B A in order).
- `genos_meshasset::apply_tint`: `out = base × mix(1, tint[c], mask[c])` per channel `c`, in linear light. A white tint changes nothing.
- The mesh viewer snapshot applies the slot's tints to the albedo when it loads the maps.

Limits of runtime tint:

- A tint multiplies the baked colour. It darkens or shifts the hue. It cannot make a dark material light. Bake a light base for a material that must take many colours.
- Four tintable materials per mesh. A fifth tintable material gets no channel; the legend says so.
- The tint is per asset slot, applied when the colour image loads. A change uploads the colour image again. There is no per-instance or per-draw tint on the GPU yet; that needs a material parameter in the G-buffer shade.

## Code

- `crates/assets/src/recipe.rs`: `Recipe`, `ParamDef`, `Pattern`, `Recipe::parse`, `Recipe::values`. `Kind::MaterialRecipe` in `lib.rs`; a recipe has no references.
- `crates/assets/src/extract.rs`: a mesh document's `mesh.parts[*].material` references are edges `parts[<name>].material`.
- `crates/meshkernel/src/parts.rs`: `Part::material`, `MaterialRef`, `Mesh::set_part_material`, `Mesh::face_materials`.
- `crates/meshkernel/src/save.rs` and `binary.rs`: the JSON part field `material`; the `.gmesh` auxiliary JSON field `part_materials`.
- `crates/meshkernel/src/material_bake.rs`: the material pass, the patterns and the outputs.
- `crates/meshkernel/src/bake_maps.rs`: the ray hit carries the face material.
- `crates/meshasset/src/tint.rs`: `apply_tint`.
- `assets/materials/*.recipe`: the starter library.

## Game use

- Build: assign materials with `set_part_material`, then `genos-mesh-build <name>`.
- Run time: set the slot `tints` and the `tint_mask` map on the mesh asset, then load the slot maps.

## Failure modes and probes

| Failure | Probe |
|---|---|
| A part names a material that has no file | The build fails and names the part and the path. `genos-assets check` reports `ref_missing` for a reference. |
| A recipe does not parse | The error names the field. `genos-assets check` reports `asset_unreadable`. |
| A face has the wrong material | `<name>_material_id.png` and the per-material texel counts in `build_report.json`. |
| Wear or dirt is too strong | The ORM and albedo maps; the parameter values in `<name>_materials.json`. |
| A pattern aliases | The pattern fades below two texels a period; the legend lists `pattern_scale`. |
| A runtime tint shows on worn edges | `<name>_tint_mask.png` is 0 under wear. |

Tunables: the material parameters, `--materials`, `--param`, `--size`.

To look at recipes, `cargo run --release -p genos-meshkernel --example material_swatches -- [--size N] [--param m.p=v] [<material>...]` bakes one rounded box per recipe into `./genos-debug/material-bake/built/`.

## Cost

Measured 8 Dec 2026 on the development box (release, 8 bake threads), ten swatch boxes (`material_swatches`):

| Size | Ray bake | Material pass | Total | Peak memory |
|---|---|---|---|---|
| 1024 | — | 57 ms | 0.7 s | — |
| 4096 | 9.0 s | 1.9 s | 12.5 s | 2.6 GB |

The texel samples (about 110 bytes a texel) are most of the memory; a 4096 bake holds 16.8 M of them. The PNGs are written uncompressed (a 4096 RGB map is 50 MB).

## Networking

- Replicated state: none. Recipes and baked maps are content. A runtime tint is game state that the game replicates as its own value.
- Authority: the build machine for the maps; the game server for a tint that changes in play.
- Prediction / rollback: none.
- Determinism: the bake is deterministic for the same inputs. Pattern noise hashes the texel's position bits, not a random source.
- Headless server: the server does not bake or load the maps. It can hold tint values as data.

## Limits

- Wear and dirt use baked curvature and AO only. No stroke painting, no hand masks.
- A `.gmesh` document's part materials are not read by `genos-assets refs` (binary references are not read yet; see asset references). A `.json` document's are.
- Per-part parameter overrides in the document are not stored. Make a second recipe file for a variant, or pass `--param`.
- The soldier assets are not rebuilt with materials in this change.

## Decisions

- [ADR 0014](../adr/0014-pbr-materials.md): ORM-style maps and a base colour factor.
- [ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md): a part material is an asset reference.
