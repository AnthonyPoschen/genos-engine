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
| `pattern` | The detail pattern: `none`, `fabric_weave`, `nylon_webbing`, `polymer_grain`, `stipple`, `knurling`, `brushed_metal`, `parkerized`, `rubber`, `leather` (pebble cells), `skin`, `ripstop` (a grid of thick threads), `basket_weave` (Cordura), `mesh_fabric` (round holes in rows), `ribbed_knit` (elastic), `loop_pile` (hook-and-loop pile, suede nap), `hair` (strands along +y), `orange_peel` (paint), `molle` (MOLLE rows: 25 mm webbing every 38 mm with bar tacks, level along world +Y, on upright faces only), `lug_tread` (boot sole lugs on faces that look down, level ribs on the sole's sides). | `none` |
| `detail` | Optional second pattern at its own scale: `{pattern, scale (m), strength (0 to 2), relief (0 to 1)}`. A ripstop grid over a weave, a pebble under a nap. | none |
| `features` | Optional list of up to four more pattern layers, each as `detail`, added after it: MOLLE rows on a carrier's Cordura, lugs on a sole. A feature's scale defaults to its pattern's. | none |
| `wear_color`, `wear_roughness`, `wear_metallic` | What edge wear shows. | the base, lighter, same roughness and metallic |
| `dirt_color` | What dirt in a cavity shows. | `[0.1, 0.085, 0.07]` |
| `camo` | Optional macro pattern. `{colors, scale}`: two to six colours in bands of one smooth noise. `{layers}`: one to eight layers of shapes painted over `base_color` in order, each `{color, scale (m), coverage (0 to 1), warp (0 to 2, default 0.6), stretch ([x, y, z] multiples of scale, default [1, 1, 1]), edge (0 to 1, default 0.04: a printed edge; larger fades the colour across the shape, for a gradient between two fields), shape (`blob`, default, or `band`: hooked strokes along the blob outlines)}`. | none |
| `tintable` | The material gets a tint mask channel. | `false` |
| `params` | Overrides of the parameter defaults and ranges. | the built-in ones |

### Material parameters

| Name | Range | Default | Effect |
|---|---|---|---|
| `tint` | each channel 0 to 1 | `[1, 1, 1]` | Multiplies the base colour (build time). |
| `wear` | 0 to 1 | 0.25 | Edge wear on convex edges. 0 is none. Over 0.5 it also adds patches on open faces. |
| `dirt` | 0 to 1 | 0.3 | Dirt in cavities (concave curvature and low AO). 0 is none. |
| `roughness_variation` | 0 to 1 | 0.3 | How much the pattern and noise move the roughness. |
| `pattern_scale` | 0.0002 to 1 m | per pattern | The period of the detail pattern. |
| `pattern_strength` | 0 to 1 | 0.5 | How much the pattern moves the base colour: the colour is multiplied by `1 + 0.3 × strength × pattern`. A recipe may widen the range (mesh holes use 2). |
| `relief` | 0 to 1 | 0 | How far the pattern tilts the baked normal. The pattern is a height of `relief × 0.1 × pattern_scale`; at 1 a sine thread leans about 0.6. |

A recipe may change a default or narrow a range. A default outside its range is an error. An unknown parameter name is an error. A parse error names the field, for example `params[1].default: 1.4 is outside 0 to 1`.

A build-time override is `--param <material>.<name>=<value>` on `genos-mesh-build`, or `params` on MCP `build_game_mesh`. A value outside the range is an error.

## Bake

The existing high-to-low bake casts one ray per texel from the low cage to the high master. That ray now also carries the material of the face it hits.

1. Faces to materials. The build reads the part materials on the master. A texel whose high face has no material takes the material of its low face. A face of no material part takes its part colour, or neutral grey.
   The ray is the high surface nearest the low point along its normal: one ray outward up to the cage offset and one inward up to the maximum distance, each taking only faces that look along the low normal. A ray that starts at the cage and takes the first face it meets finds another part's face when two parts are closer than the cage offset (the default is 5% of the mesh's diagonal). That drew dotted lines of the other part's material, normal and AO inside an island.
2. Material ID map. One material index per texel, before padding. Padding copies the nearest covered texel's index and colours; it never averages two materials.
3. Edge field (`crates/meshkernel/src/edge_field.rs`). Each edge of the high mesh turns the surface by its dihedral angle, convex or concave. The **turning** near a point in a ball of radius `r` is the sum of each edge's angle times the share of a `2r` span the edge has inside the ball. A sharp 90 degree edge through the point turns π/2, a bevel of small steps turns about the same, and a flat face turns 0, however its triangles lie. The old input, a per-vertex curvature interpolated across each triangle, spread a box corner's curvature over the whole flat face; with chip noise on top that drew large bright patches on flat faces.
4. Per texel, from the recipe, the baked AO and the edge field at the point the ray hit:
   - base colour = recipe base (or camo colour) × pattern × `tint`;
   - **edge wear**: the wear field is `edge × exposure × (1 + 0.8 × chip) − (1.6 − 1.1 × wear)`, where `edge` is the convex turning in a ball of `0.5 mm + 5.5 mm × wear` less a third of the turning in a ball three times as wide (scaled back so a sharp edge keeps π/2). An even curve (a barrel, a rounded grip) turns the same in both balls and does not wear as a whole. `exposure` is `0.7 + 0.3 × AO`. `chip` is noise of 6 mm and 2.4 mm that breaks the edge line. A flat face has no turning, so no noise can wear it. Over wear 0.5, noise patches of 25 mm on open faces (high AO) join the field. At wear 1 the edges are bare and some face is bare; the part is not;
   - **one wear mask** sets the colour, the roughness and the metallic. The mask is 0 or 1. The texel the field crosses 0 in takes a share from the field's change to its next texels of the same material (one antialiased texel). A texel at an island's border is 0 or 1. So metallic is 0 or 1 except on that one texel;
   - **dirt** blends to the dirt colour and raises roughness where cavity × `dirt` is high. Cavity = concave turning in a 6 mm ball / (π/2) + (1 − AO), clamped to 0 to 1. Dirt at or over one half clears metallic (a film of dirt is not metal); under one half metallic stays;
   - a pattern finer than two texels fades out, so a 4096 bake and a 512 bake of the same recipe do not alias. The wear ball is never under two texels, so a coarse bake still draws an edge.
   - a flat pattern (a weave, webbing, knurling, ripstop) is drawn in the three axis planes and blended by the normal to the eighth power, so it turns with a curved surface. A solid pattern (grain, pile, pebble, hair) is 3D noise and has no planes;
   - **relief**: where `relief` (or the detail's `relief`) is above 0, the pattern is a height. Its change across half a texel along the texel's tangent and bitangent tilts the baked normal (a whiteout blend over the high mesh's normal). The padding then copies the tilted normals. With no relief the normal map is the high-to-low bake, byte for byte;
   - **layered camo**: each layer is domain-warped noise of three octaves at its `scale` (stretched per axis), cut at the value that a table of 16 384 samples puts `coverage` above. Its colour is painted over the colour so far, with a soft edge `edge` times the noise spread wide on each side (0.04: one hundredth of the noise spread). A `band` layer uses minus the size of the field plus 0.3 of a second field, so its shapes are short strokes with lobes (the hooks of a dark print layer), with its own coverage table. `camo_base` gives the print alone at a point; `examples/camo_swatch` draws it on a flat upright cloth for `tools/character/soldier_tex/camo_check.py`, which compares the colour shares, the shape widths and the orientation with OCP reference photographs. The layers use the low surface point, so one camo runs on across UV seams.
5. Outputs, at `--size` (4096 works):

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

### Materials with no wear

The wear pass reads an edge field without the faces of materials whose `wear` is 0 (`EdgeField::build_filtered`). A marking, a lens or skin is often a separate shell sitting on a part; its edges used to enter the part's wear field, so the part wore a bright halo round every letter. Dirt still reads the full field, so a marking collects grime. `stamped_marking` is the recipe for stamped and engraved markings.

### Normals the bake and the draw agree on

The bake writes the high surface's normal relative to the low surface's normal and tangent frame, so the low normals must be the ones the renderer interpolates. All three paths use one rule, `genos_meshkernel::shade::HARD_EDGE_DEGREES` (55 degrees) and `Mesh::corner_normals`: a corner's normal is the area-weighted mean of the faces round its vertex that turn by at most 55 degrees from its own face. Curves and bevels shade smooth; a sharper edge is split. The bake uses it for the low and for the high surface; the mesh viewer uses it (`SMOOTH_COS`); the game's placed documents use it (`scene-program/src/placed.rs`, which drew one flat normal per triangle before). Before, the bake averaged across every edge, so a map baked on a hard 90 degree corner was lit against a different normal and shaded wrong next to every corner.

The tangent frame differs in kind but agrees on a flat face: the bake builds MikkTSpace-style vertex tangents orthogonal to the corner normal; the G-buffer (`gbuffer.frag`, `material_perturb`) rebuilds the frame per pixel from the screen-space derivatives of position and UV. Both take u along the UV's +u and v along +v, so the sign agrees; on a curved low face the two frames differ by the curvature across one triangle (small at these face sizes). A cooked glTF with stored tangents is outside this note.

## Runtime tint

What the engine has: the renderer `Surface` holds one colour atlas rect, one roughness and one metallic per surface. It has no mask, no per-instance colour, and no material parameter. `genos-meshasset` slots hold maps by name and do not draw.

What this change adds (the smallest correct step):

- `genos-meshasset`: a `tint_mask` map on a slot, and `tints` on a slot (up to four colours, R G B A in order).
- `genos_meshasset::apply_tint`: `out = base × mix(1, tint[c], mask[c])` per channel `c`, in linear light. A white tint changes nothing.
- The mesh viewer snapshot applies the slot's tints to the albedo when it loads the maps.

Limits of runtime tint:

- A tint multiplies the baked colour. It darkens or shifts the hue. It cannot make a dark material light. Bake a light base for a material that must take many colours.

### Tintable polymer

`polymer_black` (base 0.03) is tintable, but a multiplied tint on it stays near black. A tint does not replace the base colour: the build-time tint and the runtime tint then stay one rule (multiply), and the tint mask keeps one meaning. The library has a polymer meant for tinting instead: `polymer_tan`, base colour 0.55 grey, tintable, default tint `[0.8, 0.64, 0.42]` (flat dark earth). Its baked colour is 0.55 × tint, so a tint sets the colour directly (olive drab is about `[0.45, 0.5, 0.3]`). Use `polymer_black` for black furniture and `polymer_tan` for any coloured furniture.
- Four tintable materials per mesh. A fifth tintable material gets no channel; the legend says so.
- The tint is per asset slot, applied when the colour image loads. A change uploads the colour image again. There is no per-instance or per-draw tint on the GPU yet; that needs a material parameter in the G-buffer shade.

## Modular clothing

The soldier's kit atlas has separate carrier and accessory passes in `tools/character/soldier_tex/config.json`. The carrier master includes the belt and inner clothing. A removable pouch or pack must be absent from that master, including the bare pass. The webbing layer uses rest-space millimetres to continue the tape across UV cuts and slot hide boundaries. Its controls are linear colour, row pitch, row width, loop pitch, strap width and relief. The relief affects the normal map. It adds no physical loops or sockets.

Run `python3 -I tools/character/soldier_tex/probe.py DOC.json assets/built/soldier/tex kit --prefix soldier_ --check-mounts` on a fresh export of the dressed document. The prefix selects installed file names. The check requires a nonempty set of optional mounting regions and mean AO over 0.1 on every region, including its inward faces. Omit the prefix for a bake work directory. Compare loaded and empty panels visually to catch partial shadows.

## Resident finishes

The [renderer](renderer.md#runtime-surface-finish) accepts finish layers for any opaque material. The GPU viewer loads the clean maps, index mask and legend once for each lit map set. Its document revision excludes live finish changes. The CPU preview uses the reference composition below. Missing siblings fall back to the ordinary baked draw. Diagnostic channels display source maps.

## Finish layers (a weapon's wear and dirt at run time)

A weapon has one `wear` and one `dirt` value (0 to 1) that change every part material at once, without a new bake (`docs/systems/weapons.md`).

- `genos-mesh-build --finish-layers` also writes `<name>_albedo_clean.png` and `<name>_orm_clean.png` (the same texels shaded with no wear and no dirt) and `<name>_finish.png`: R is the wear at which the texel turns bare (byte `k` is wear `k / 254`; 255 is never), G is the dirt cavity (the value the bake multiplies by `dirt`), B is the material index, A is 255 where a texel is covered. The legend row of each material gets `finish`: `wears` and `dirties` (its recipe default is over 0), `wear_color`, `wear_roughness`, `wear_metallic` and `dirt_color`.
- The threshold reads the edge turning at wear 0.1, 0.4 and 1.0 (the wear ball grows with wear) and interpolates between them, then finds the first of 254 steps where the wear field is over 0. This adds four edge-field reads a texel: the M4's 2048 attachments took 90 s for the material pass (it was about 1 s).
- `genos_meshkernel::finish::compose(clean colour, clean ORM, finish, materials, wear, dirt)` gives the colour and ORM images: a texel whose threshold is at or under `wear` takes the bare values; dirt `dirt × cavity` mixes in as the bake does, and over it a light dust film (`0.4 × dirt²`, more in the recesses) that the bake does not have, so dirt 1 reads dusty at a distance. Every material that wears takes `wear`, and every one that gets dirty takes `dirt` (markings, lenses and bare machined steel stay clean). The edge wear is not antialiased.
- Probe: `cargo run --release -p genos-meshkernel --example finish_compose -- STEM WEAR DIRT [--out OUT] [--compare]` composes one map set; `--compare` gives the share of texels that differ from the baked maps (run it at the finish the bake used, with dirt 0: the dust film is the runtime's only). The AK body at wear 0.35, dirt 0.4 before the film: 1.2 % of the texels differ in roughness or metallic, 2.4 % in colour (edge antialiasing and the interpolated turning). `crates/meshkernel/tests/material_wear.rs` checks that a compose matches a bake at wear 0.25, 0.6 and 1 within 2 % of the texels, that more wear bares more texels, and that a compose at the wrong wear fails the check.

## Wood

`wood_grain` (growth rings round an axis along +z, fibres along it; the period is the ring spacing) and `wood_laminate` (plies stacked along +x, as veneers glued parallel to a stock's sides, each ply a little lighter or darker; a curved face cuts them into contour stripes; the period is the ply thickness) are solid patterns. They read the part's position, so a part must lie along +z (a weapon's length). The recipes are `wood_laminate` and `wood_plain`.

## Code

- `crates/assets/src/recipe.rs`: `Recipe`, `ParamDef`, `Pattern`, `Recipe::parse`, `Recipe::values`. `Kind::MaterialRecipe` in `lib.rs`; a recipe has no references.
- `crates/assets/src/extract.rs`: a mesh document's `mesh.parts[*].material` references are edges `parts[<name>].material`.
- `crates/meshkernel/src/parts.rs`: `Part::material`, `MaterialRef`, `Mesh::set_part_material`, `Mesh::face_materials`.
- `crates/meshkernel/src/save.rs` and `binary.rs`: the JSON part field `material`; the `.gmesh` auxiliary JSON field `part_materials`.
- `crates/meshkernel/src/material_bake.rs`: the material pass, the patterns and the outputs.
- `crates/meshkernel/src/bake_maps.rs`: the ray hit carries the face material.
- `crates/meshasset/src/tint.rs`: `apply_tint`.
- `crates/meshkernel/src/finish_bake.rs` (the finish map), `crates/meshkernel/src/finish.rs` (`compose`, `legend_materials`), `crates/meshkernel/examples/finish_compose.rs`.
- `assets/materials/*.recipe`: the library (30 recipes: weapon finishes and the soldier set named in `assets/source/soldier/SPEC.md`). `genos-debug` review renders: `material_swatches --shape all` and `genos-editor --headless --viewer-gpu`.
- `assets/test/materials/*.recipe`: the test fixtures (`test_metal`, `test_dielectric`, `test_coated`, `test_tintable`) that `crates/assets/tests/recipes.rs` and `crates/meshkernel/tests/material_wear.rs` read. Not game art.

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
| Wear on a flat face | The face has an edge it should not have (a fold or a non-planar quad): the edge field counts every edge over 1 degree. `EdgeField::turning` at the point gives the turning. |
| Half-metal texels | ORM blue: only the texel at a wear line is between 0 and 255. `crates/meshkernel/tests/material_wear.rs` checks it. |
| A dotted line of another material inside an island | `<name>_material_id.png`; the bake takes the nearest high surface, so this means two parts overlap within a texel. |
| A pattern aliases | The pattern fades below two texels a period; the legend lists `pattern_scale`. |
| A runtime tint shows on worn edges | `<name>_tint_mask.png` is 0 under wear. |

Tunables: the material parameters, `--materials`, `--param`, `--size`.

To look at recipes, `cargo run --release -p genos-meshkernel --example material_swatches -- [--size N] [--shape box|sphere|object|all] [--param m.p=v] [<material>...]` bakes one swatch per recipe into `./genos-debug/material-bake/built/`: a rounded box, a sphere, a turned knob (chamfers, a groove, a dome: edge wear and cavity dirt) or a sphere over a knob. Render it lit with `genos-editor --headless --viewer-gpu` and `viewer_view` `target` on one swatch (see the `pbr-materials` skill).

## Cost

Measured 8 Dec 2026 on the development box (release, 8 bake threads), ten swatch boxes (`material_swatches`):

| Size | Ray bake | Material pass | Total | Peak memory |
|---|---|---|---|---|
| 1024 | — | 57 ms | 0.7 s | — |
| 4096 | 9.0 s | 1.9 s | 12.5 s | 2.6 GB |

The edge field (8 Dec 2026, the M4 with its five default attachments, 4529 faces, 2048, release, 8 threads): material pass 0.9 s at the default wear (559 ms before the edge field), 3.2 s at wear 0.8 (the wide ball reads more edges). The per-texel hit points add 24 bytes a texel.

Relief, a detail layer and a layered camo (8 Dec 2026, `material_swatches --size 4096 --shape all`, seven recipes, 18 368 faces, 9.3 M covered texels): ray bake 8.7 s, material pass 6.9 s, total 17.8 s. Each relief layer evaluates its pattern four more times a texel; a flat pattern evaluates three planes where the normal is oblique; a camo layer costs four noise lookups a texel. The OCP recipes (seven layers, a weave and a ripstop with relief) are the most expensive in the library.

The texel samples (about 110 bytes a texel) are most of the memory; a 4096 bake holds 16.8 M of them. The PNGs are written uncompressed (a 4096 RGB map is 50 MB).

## Networking

- Replicated state: none. Recipes and baked maps are content. A runtime tint is game state that the game replicates as its own value.
- Authority: the build machine for the maps; the game server for a tint that changes in play.
- Prediction / rollback: none.
- Determinism: the bake is deterministic for the same inputs. Pattern noise hashes the texel's position bits, not a random source.
- Headless server: the server does not bake or load the maps. It can hold tint values as data.

## Limits

- Wear and dirt use the high mesh's edges and the baked AO only. No stroke painting, no hand masks. A smooth sculpt with no edges over 1 degree has no edge wear; a rounded edge of radius over about `2 × reach / 1.3` (3 mm at the default wear) does not wear at the default wear.
- Edges with one face (open borders) do not wear.
- The wear lengths are in metres: a mesh in other units wears at the wrong size.
- A `.gmesh` document's part materials are not read by `genos-assets refs` (binary references are not read yet; see asset references). A `.json` document's are.
- Per-part parameter overrides in the document are not stored. Make a second recipe file for a variant, or pass `--param`.
- The soldier assets are not rebuilt with materials in this change.

## Decisions

- [ADR 0014](../adr/0014-pbr-materials.md): ORM-style maps and a base colour factor.
- [ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md): a part material is an asset reference.
