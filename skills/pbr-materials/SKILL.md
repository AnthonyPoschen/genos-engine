---
name: pbr-materials
description: Use for game PBR textures, AI material generation, high-detail ground, terrain textures, gravel, stretched UVs, visible tiling, blurry surfaces, mesh recipes, wear, baking, map validation and runtime tints.
---

# PBR materials

## Choose the workflow

| Request | Start here |
|---|---|
| Ground looks stretched, noisy or flat. A road or yard needs detail. | [Find the surface and budget texels per meter](TERRAIN.md). Check whether a model covers the heightfield. Include [detail height](TERRAIN.md#author-detail-height). |
| Make a PBR set with AI, a scan, a photo or a master mesh. | [Choose a source and build aligned maps](WORKFLOW.md). The worked example uses a 2 m soil tile. |
| Choose convincing features for a material or blend two surfaces. | [Surface recipes and transitions](SURFACES.md). |
| Diagnose seams, lost detail, shimmer, wrong highlights or map packing. | [Trace the signal from the map to the renderer](MAPS.md). |
| Change one color on a bundled mesh asset. | [Check its runtime tint and preserve the rest of the slot](#5-runtime-tint). |
| Apply a project finish to a mesh part. | Continue below with the recipe library. |

The three authoring references link all 120 articles in the [CraftPBR guide index](https://craftpbr.com/guides) reviewed on 18 December 2026.
Use the Genos steps to check which channels and effects reach the game.

Use **material recipes** for repeatable finishes. Each part names a material. The mesh build bakes the recipes into maps. For a unique face, a portrait projection can add colour detail to the skin recipe. Keep the source and the steps to reproduce the bake. The record is `docs/systems/material-recipes.md`.

## 1. Assign a material to each part

Run one `set_part_material` command per part. Each line below is a separate example.

```jsonl
{"command": "set_part_material", "name": "stock", "material": "test_dielectric"}
{"command": "set_part_material", "name": "receiver", "material": {"path": "assets/test/materials/test_metal.recipe"}}
{"command": "set_part_material", "name": "lid", "material": null}
```

- A **name** (letters, digits, `_`, `-`) is found by the build as `<materials dir>/<name>.recipe`. The default folder is `assets/materials`.
- A **reference** `{path, key}` points at one `.recipe` file. `genos-assets refs` then shows it in uses and used-by.
- A child part with no material takes its parent's. Set the material on the parent part (`body`, `rifle`) and override only the children that differ (`sling`, `scope_lens`).
- The reply gives `faces`: how many faces take that material now. Zero means the part has no whole faces; check the part first.
- Put the materials on the **master** (high) mesh. In `--mode virtual` (the default), `genos-mesh-build` bakes surface material maps directly on that source mesh without requiring a high-to-low normal-map cage. In `--mode cage`, the bake ray carries the high face's material to the low texel, and a high face with no material takes its low face's.
- `part` and `parts` list each part's `material`.

## 2. Pick or make a recipe

The library is in `assets/materials/`. "Light base" means a 0.45 to 0.8 grey meant for tinting: the default `tint` gives the usual colour, and another tint gives another colour (a tint on a dark base stays dark).

| Recipe | Use |
|---|---|
| `anodized_aluminium` | Receivers, rails, optic and light bodies. Black satin metal with machining lines; wear (default 0.1, high edges only) shows grey-silver aluminium. Tintable. |
| `parkerized_steel` | Barrels, bolts, pins, sights, screws. Matte phosphate (not metal); wear (default 0.15) shows grey steel (metal). |
| `painted_steel` | Suppressors, light and laser housings. Orange-peel paint, light base, default tint flat black; chips show steel. |
| `polymer_black` | Grips, stocks, handguards, magazines. Tintable, but stays near black. |
| `polymer_tan` | Coloured furniture. Light base, default tint flat dark earth (tan, olive drab: see the recipe). |
| `polymer_grip` | Stippled grip surfaces, pistol frames. Raised dots. |
| `rubber` | Butt pads, eyecups, caps, nose pads. Black-brown, rough. |
| `boot_sole` | Boot soles: `rubber` with lugs on the faces that look down and ribs on the sides (`features: lug_tread`). |
| `glass_lens` | Optic and light lenses. Opaque in the renderer. |
| `brass` | Cases and fittings. Metal. |
| `ocp_fabric` | Uniform (jacket, trousers, cap). OCP (Scorpion W2) print generated from measured reference statistics, on ripstop. Tintable. |
| `cotton_jersey` | T-shirts and the torso of a combat shirt. Matte fine knit. Light base, default tan 499. |
| `ocp_cordura` | Plate carrier, pouches, packs. The same camo on 500D basket weave, with MOLLE rows on the upright faces (`features`). Tintable. |
| `helmet_cover` | The camo cover on a helmet shell. Tintable. |
| `coyote_cordura` | Plain pouches, holsters, belt panels. Light base, default coyote 498. MOLLE rows on the upright faces. |
| `nylon_webbing` | Straps, MOLLE rows, slings, chin straps. Light base, default tan 499. |
| `mesh_fabric` | Spacer mesh, liners, drag handles. Holes in rows. Light base. |
| `elastic_cord` | Laces, cuffs, retention bands, shock cord. Ribbed knit. Light base, default black. |
| `hook_loop` | Hook-and-loop panels, patches. Fuzzy pile. Light base, default coyote. |
| `suede_coyote` | Rough-out coyote boot uppers. Nap over a coarse pebble. |
| `boot_nylon` | Boot side panels. Tight weave, light base, default coyote. |
| `glove_leather` | Goatskin glove palms. Fine pebble, light base. |
| `glove_fabric` | Stretch-knit glove backs. Light base. |
| `leather` | Smooth dark leather: holsters, belts, straps. Pebble grain. |
| `skin` | Hands, faces. Light base; set the tone with `tint` (examples in the recipe). |
| `hair_short` | Hair cards and short hair caps. Strands along +y. Light base, default dark brown. |
| `eye_sclera`, `eye_iris`, `eye_cornea`, `teeth` | Eyes and mouth. The iris takes its colour from `tint`. The renderer draws the cornea opaque: keep it out of the game mesh, or it hides the iris. |
| `blued_steel` | AK-pattern barrels, sights, muzzle devices, steel magazines. Dark blue-black oxide on steel (metal); wear shows bright steel. |
| `wood_laminate`, `wood_plain` | AK-pattern furniture: laminated birch (plies along x: contour stripes on curved faces) or solid wood (rings round +z). Wear rubs the finish off to light raw wood. |
| `bakelite` | Red-brown phenolic grips and magazines. |
| `lens_clear`, `lens_smoke` | Eyewear lenses. Opaque in the renderer. |

The camo is generated (`camo.layers`), not a copy of the OCP artwork. Do not import a camouflage texture; tune the layers.

The engine's test fixtures are in `assets/test/materials/` (`test_metal`, `test_dielectric`, `test_coated`, `test_tintable`). Tests bake them. Do not use them as game art.

To make a recipe, copy one to a new file and change it. Then run `genos-assets sync` and `genos-assets check` (0 findings). The file is JSON with `format: "genos-material-recipe"`. A parse error names the field (`params[1].default: 1.4 is outside 0 to 1`).

## 3. Tune parameters

Every recipe has these material parameters. A recipe can change a default or narrow a range in `params`.

| Parameter | Range | Does |
|---|---|---|
| `tint` | `[r, g, b]`, each 0 to 1 | Multiplies the base colour at build time. |
| `wear` | 0 to 1 | Edge wear on convex edges of the high mesh, broken up by chip noise. Flat faces stay clean. Over 0.5 it adds some patches on open faces. 0 is none. |
| `dirt` | 0 to 1 | Dirt in cavities and low AO. 0 is none. |
| `roughness_variation` | 0 to 1 | How much the pattern moves the roughness. |
| `pattern_scale` | metres | The period of the detail pattern. |
| `pattern_strength` | 0 to 1 | How much the pattern moves the colour. A recipe can widen the range (mesh holes use 2). |
| `relief` | 0 to 1 | How far the pattern tilts the baked normal (threads, pebbles, stipple). 0 leaves the normal map as the high bake. |

Two recipe fields add detail without a parameter:

- `detail: {pattern, scale, strength, relief}` is a second pattern at its own scale: a ripstop grid (5 mm) over a 1 mm weave, a pebble under a nap.
- `features: [{pattern, scale, strength, relief}, ...]` adds up to four more layers the same way. `molle` (rows 38 mm apart, level along +Y, on upright faces only) and `lug_tread` (on faces that look down) are laid out by the world's up axis, so they need the mesh in its rest pose with +Y up.
- `camo: {layers: [{color, scale, coverage, warp, stretch, edge, shape}, ...]}` paints up to eight layers of organic shapes over `base_color`, first layer first. `coverage` is the share each layer covers before later layers paint over it, so the final share of an early layer is less. `edge` (default 0.04) softens the outline; 0.15 gives a gradient between two fields. `shape: "band"` paints hooked strokes instead of blobs (OCP's dark brown). `stretch` above 1 on x and z makes shapes wider than tall.
- To match a real print, measure it: `camo_swatch <recipe>` draws the print flat, and `soldier-tex-camo-check check` compares it with the reference numbers (shares within 5 points, shape widths within 40 %, orientation within 0.08). See `cargo run -q -p genos-character-outfit --bin soldier-tex-camo-check -- --help`. The OCP reference (blouse and trousers, 7.8 px/cm): shapes 1.3 to 2.1 cm wide, a little wider than tall (orientation -0.12), not vertical twigs.

For one build, override without editing the file:

```sh
genos-mesh-build m4 --param polymer_black.wear=0.5 --param ocp_fabric.tint=0.9,0.85,0.8
```

The material name in `--param` is its legend name: the recipe file stem. MCP `build_game_mesh` takes `params: {"test_dielectric.wear": 0.5}` and `materials: "<folder>"`.

To look at one recipe fast, bake swatches:

```sh
cargo run --release -p genos-meshkernel --example material_swatches -- --size 1024 ocp_fabric polymer_black
```

It writes `./genos-debug/material-bake/built/swatches_*.png`. Add `--shape all` for a sphere (0.1 m) over a turned knob in each column, 0.2 m apart along +x: the knob's chamfers and groove show edge wear and cavity dirt.

Do not judge a recipe from the maps alone. Render it lit and read the picture:

```sh
genos-editor --headless --viewer-gpu --size 560x640 --frames 40 --mcp-port 0 --out DIR \
  --drive '{"do":"open_file","path":"genos-debug/material-bake/built/swatches.json"}' \
  --drive '{"do":"viewer_view","fit":true,"bones":false,"target":[0.2,-0.07,0],"yaw":0.35,"pitch":0.3,"distance":0.36}'
```

- Run it on a private headless Weston with lavapipe (`VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json`), never on the desktop. `--viewer-gpu` is needed there: without it a software device draws the viewer without the maps' lighting.
- `target` is the orbit centre (column `i` is at x = 0.2 × i); `distance` down to 0.03 gives a macro of the sphere, where the weave and the relief show.
- Look at each material at two distances. At game distance a camo must read as the pattern; at macro distance the threads and pebbles must read as the material, not as lines or noise.

### Check wood grain on two cuts

Bake each recipe separately so both boxes occupy the same position and material slot.

```sh
for recipe in wood_plain wood_laminate; do
  cargo run --release -p genos-meshkernel --example material_swatches -- \
    --out "genos-debug/material-bake/$recipe" --size 1024 --box 0.08 "$recipe"
done
```

1. Open each `built/swatches.json` in the viewer. Centre the box at `[0,0,0]` with distance `0.16` and pitch `0`.
2. Compare `albedo` at yaw `0` (end grain) and `1.5708` (side grain). Check whether fibres remain visible between the rings or within each veneer. Even stripes on the end and a blank side can both come from the pattern.
3. If the rings look straight, read the material index in `swatches_materials.json`. Check where `material_bake.rs` applies `seeded`. A 17.31 m offset per slot moved the first recipe's ring centre about 19.5 m from the sample. A local centre restored the arcs in an isolated calculation, but the side still showed regular bands.
4. Compare `roughness`, `normal` and `lit` at the same angles and at a grazing angle. If stripes appear in albedo, changing gloss alone leaves them in place. Verify the final result on the asset at its actual texel density.

### Compare a high-to-low transfer

For an explicit normal bake study, pair source and target by part name so nearby surfaces cannot contaminate the projection. Freeze the target triangles, shading splits and UVs first. Keep the tangent map as non-colour data. Recheck the splits after packing and inspect the same glancing highlights with the map off and on. Compare against the high source. If the silhouette needs work, edit the cage and bake again.

For native verification in an engine checkout, run `python tools/mesh/bake_native_pairs.py --help`. Use a current build. Confirm the miss map and report agree. Separate pairs prevent transfer between touching parts and omit inter-part AO. Apply location-dependent wear after restoring the part positions. Use the native UV layout for native maps. If you also deliver a GLB, cook and render that file separately.

Keep a fixed side render of the old geometry. Apply the new finish to it before changing the geometry. Measure the same small interior regions on the photo and both renders. Report per-region colour error alongside the pictures. Highlights depend on lighting. A lower colour error alone cannot prove that roughness or metallic values are correct.

In an engine checkout with Blender 5, run `blender -b --python-exit-code 1 -P tools/mesh/bake_pairs.py -- --help` for the named-part studio test. Use the packed low mesh for this comparison. Confirm tangent conventions and lighting separately in the destination renderer. See [weapon and material checks](../mesh-critique/GATES.md#weapons-and-materials).

## 4. Read the maps

When a smooth surface shows triangle edges, hold the pose and camera
fixed. Compare clay, albedo, occlusion and the lit result. Try a flat
normal map on a scratch copy. If the facets remain, check each packed
channel at its effective resolution before changing the mesh. The
streamer can report a sharp colour atlas even when it contains shadows
from a reduced preview. On [Dunlin's fingers](../../docs/plans/dunlin-review.md#finger-shading)
the occlusion view exposed the loss. Supplying the same red channel
as a full-size standalone occlusion map confirmed it.

For a projected portrait, inspect the scalp, ears and neck through a
full turn with headgear off. Sample small patches in the unlit colour
before adding film grain. Dunlin's projection faded to two solid colours
behind the ears. A first correction stretched pores into bands. Wrap the
detail separately from the colour gradient and inspect it at the same
texture resolution with the light grazing the nape.

For an ear with its own projection, compare the lobe with the bare skin below it
in `albedo` at ear height. Avoid hair and the shadow inside the bowl.
A direct profile projection can carry bright patches from the original
lighting into the new scene. Start with the temple's skin colour, pore
scale and coordinates. Subtract the local skin tone from the projected
ear, then add back a little of the colour variation. Attenuate bright
highlights more than the dark folds. Fade the projection into the shared
skin at the attachment and lobe. Compare both sides in `lit` and check
the ear opening from an angle. [Dunlin's close-ups](../../assets/source/dunlin/review/ears.jpg)
show the difference. If the edge appears only in the lit view, inspect
occlusion, normals and the junction in clay before editing colour.

After moving the tragus, locate the dark opening again in profile.
On Dunlin the projection put the shadow on the flap, hiding its curved
edge even with a clean join. Shift the sample locally into the hollow.
Check both profiles under the same light and look up from below.

For an atlas that needs unique paint per face, test the saved UVs at
the bake resolution. Count texel centres strictly inside more than one
triangle. Ignore exact shared edges and separate intentional stacks.
Inspect projected islands for subpixel crossings and check their padding
at the target mip. Full coverage and low stretch both passed when the
two legs of a character shared a side projection.

`genos-mesh-build` writes these beside the mesh (in default `--mode virtual`, it bakes surface material maps — `albedo`, `orm`, `material_id`, `tint_mask` — without requiring a high-to-low normal-map cage; `--mode cage` also bakes tangent-space `<name>_normal.png` from the master):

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

## 4b. A character with several atlases

For a shared wardrobe atlas, check all options together for accidental
UV overlap before exporting the default outfit. An export can omit the
cap and undershirt entirely. Repeat the check on the exported UVs after
conversion and compare its visible triangle count with the native viewer.

A slotted character can have one map set per part: `set_texture` with `part` gives that part's faces, and its child parts' faces, the image at `path`, and the viewer reads `<stem>_normal.png` and `<stem>_orm.png` beside it. A child part's own texture wins over its parent's. Every face of a textured part needs UVs, or that part's set is left out. The soldier uses five 2048 atlases this way (`tools/character/soldier_tex/run.sh`): skin, uniform, tops, kit and gear.

For removable gear, bake the mount and the accessory in separate passes even when they share an atlas. Leave removable items out of the mount's high master. See the `carrier` and `kit` passes in `tools/character/soldier_tex/config.json`. Hide each accessory at a fixed view and mip level. A dark footprint on the empty mount can indicate baked ambient occlusion.

## 5. Runtime tint

Check `mesh.docs` for `kind: "asset"` before using the material slot below. Open a bundled mesh asset with `mesh.doc_open` and `asset: {}` for a new asset. On a native document, `set_slot` controls worn options and rejects `maps` and `tints`.

For an existing asset, run `{"command":"read"}` and match `parts[].slot` to `slots[].name`.
Check every part using that slot. The tint mask must match the base image dimensions, and the chosen channel must isolate the intended area.
If it also covers other parts, fix the mask before tinting.
**`set_slot` replaces the whole slot.** Copy its name, material, all maps (including normal) and all tints.
Change just the selected tint and read back the slot. Compare the part and a neighbor in the same view.

This example creates a new slot.

```json
{"command": "set_slot", "name": "gear", "maps": {"albedo": "assets/built/<asset>/<asset>_albedo.png", "orm": "assets/built/<asset>/<asset>_orm.png", "tint_mask": "assets/built/<asset>/<asset>_tint_mask.png"}, "tints": [[0.6, 0.65, 0.5], [1, 1, 1]]}
```

- `tints[c]` goes with mask channel `c` (R, G, B, A). The legend's `mask_channel` says which material has which channel.
- A tint multiplies the baked colour. White changes nothing. A tint cannot make a dark material light. For a coloured part use a tintable recipe with a light base (as `test_tintable`), not a black one.
- Only the first four recipes with `tintable: true` get a channel. Worn edges are out of the mask, so the tint does not cover bare metal.
- The tint applies when the colour image loads. There is no per-instance GPU tint yet.

## 6. A weapon's finish at run time

A weapon's `wear` and `dirt` (0 to 1) change all its materials at once with no new bake. Bake with `genos-mesh-build --finish-layers`: it also writes `<name>_albedo_clean.png`, `<name>_orm_clean.png` and `<name>_finish.png`. The viewer composes the maps from them (`viewer_view {weapon: {wear, dirt}}`). Check a bake with `finish_compose STEM WEAR DIRT --compare` at the values it was baked at. The material pass is about four times slower with the layers. See `docs/systems/material-recipes.md`.

## Review

For a unique face, use matched front and profile portraits under diffuse light. Use licensed images or original portraits, including generated originals. Record their source and licence in `CREDITS.md` (see [mesh-references](../mesh-references/SKILL.md)). Align the pupils, nose and lip corners with the sculpt. Blend the colour at the temples and jaw. Keep skin variation and stubble. Remove fixed shadows and highlights. Put the iris on the eyeball.

Compare clay, albedo, normals and lit views at the same framing and pose. Turn the head under the light. If a ridge persists in clay, inspect the shape and normals. If a seam appears only in albedo, inspect the projection. A painted iris can hide a flat eye in the lit view. Check the globe and lid edge in clay.

Before judging a lit screenshot, read MCP `render.get_material_stats`. In each `texture_stream` line wait for `shown` to reach `wanted` or a finer level (smaller number). Check colour and normal separately after a slot or view change. A dressed character showed a black, shiny surface while the normal atlas was still at mip 13. A fixed frame count or the first atlas alone can miss this.

Judge materials only in lit renders through the real renderer with the environment light on, then run the stage gates in [mesh-critique/GATES.md](../mesh-critique/GATES.md) (wear, markings, texture sampling, metallic).

When a finish slider seems stuck, test three distinct values in sequence at one fixed view. Save the reported values and the same crop of the surface each time. Exclude the slider itself from the crop. A moving thumb can hide stale texture pixels in a whole-frame comparison. If the second change fails, check how the viewer identifies generated maps of the same size. To check pointer input separately, run `cargo test -p genos-editor-dock --test viewer a_finish_drag`.

## Do not

- Do not paint colours into a texture by hand for a material that a recipe can make.
- Do not put two materials on one part. Split the part (`select_separate`) and give each part its own material.
- Do not raise a recipe default outside its range. Change the range in `params` first, on purpose.
- Do not use alpha-masked foliage cards or heavy World Position Offset (WPO) shaders on virtualized (Nanite) foliage. Author opaque leaf/needle assemblies and drive wind through skeletal skinning instead.

### Bright lines on curved skin

Check the base colour alone and repeat with a flat colour on the same
mesh. A streak that survives flat colour and changes with roughness
suggests a specular highlight. Compare identical lit captures with and
without the roughness sibling. Verify the loaded material in the viewer.
For Pinkett, Genos found `colour_roughness.png` beside `colour.png`.
Blender's standalone `roughness.png` left bright lid and lip edges in
Genos. Inspect nearby skin and eye reflections as well as the line.

## Upright graphics on a panel

Keep gauge markings on a separate front face inside a modeled rim. Put different readings in distinct regions of one licensed or original sheet. Pack generic surfaces first. Then project the graphic faces into their intended regions. A later pack can move them off the artwork.

Use `project_uvs` with the front `faces`, `projection: planar`, the face-normal `axis` and a common `size`. Check the resulting UV bounds against the sheet. If the sampled image is upside down, set `flip_v: true` on that projection. It changes V to 1 − V around the sheet midpoint. Recheck the region on a sheet with multiple rows. Leave unrelated faces alone.

Use a different asymmetric mark on each dial. Verify top, left and right in the textured view. Test the check with one inverted dial. Native clay, mapped face counts and zero out-of-range UVs can all pass with upside-down text. Check mirrored faces individually. Inspect wear separately from markings. Compare a clean finish and a worn finish under the same light. Protect the quiet areas between seams.

## Check where edge wear lands

Bake the same single object in the same atlas position at a fixed size. Change only wear. Compare the clean, candidate and excessive settings. For example, run the following in an engine checkout.

```sh
for wear in 0 0.5 1
do
  cargo run -q -p genos-meshkernel --example material_swatches -- \
    --shape object --size 1024 --out "./genos-debug/material-bake/wear-$wear" \
    --param anodized_aluminium.dirt=0 --param "anodized_aluminium.wear=$wear" anodized_aluminium
done
```

Check corresponding texels on the lip, bevel, wall, cap and underside. Inspect color and roughness together. In the turned knob test, 0.5 brightened three bevels and left the middle of both sidewalls unchanged. At 1, even the underside brightened. Metallic stayed constant throughout. Treat those values as controls for this swatch. Retest on the real part at its own scale and in the lit viewer.
