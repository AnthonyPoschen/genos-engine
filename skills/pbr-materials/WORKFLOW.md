# Make a material from a prompt, a capture or a master mesh

Use the [soil example](#make-a-2-m-soil-tile-with-ai) for a repeating surface.
Use a [unique bake](#bake-a-unique-mesh-instead) when the material follows the shape of a prop.
The external links describe CraftPBR authoring methods. Generation, photo correction and node graphs run outside Genos.

## Choose the source and the destination

1. Search the [project catalogue](../genos-engine/LAYOUT.md) first.
   Run `genos-assets catalogue`, then `genos-assets search soil`. Check `genos-assets related NAME` before changing a shared asset.
2. Define the [material](https://craftpbr.com/guides/what-is-a-3d-texture) in physical terms.
   Record the substrate, layers, condition, direction, meters per tile, nearest camera distance and target device.
   Pick a reference with a known dimension. Use [surface examples](SURFACES.md) to decide what needs geometry.
3. Choose [how the game will reuse it](https://craftpbr.com/guides/ai-game-textures).
   Use a repeating map set on a mesh for broad coverage. Use a unique bake for wear tied to a part.
   For a heightfield, follow [terrain](TERRAIN.md). Its shared detail image supplies color variation and near-field height.
   A normal or ORM file beside that image has no effect.

| Available evidence | Use it this way |
|---|---|
| The project already has that finish | Try a [recipe](SKILL.md) with a bounded parameter override. For [variants](https://craftpbr.com/guides/material-instances), save the override with the build. A recipe override takes effect at bake time. |
| A common real surface | Check [available sets](https://craftpbr.com/guides/free-pbr-textures) such as [ambientCG](https://craftpbr.com/guides/ambientcg-alternative) or [Poly Haven](https://craftpbr.com/guides/poly-haven-alternative). Reject the wrong aggregate size or finish even if the hue matches. |
| A specific site | Take a [photo](https://craftpbr.com/guides/photo-to-pbr-texture) perpendicular to the surface in diffuse light. Include a ruler and a gray card in a calibration shot. For measurable relief, use [overlapping views or a scan](https://craftpbr.com/guides/scanned-textures). |
| A picture or old diffuse map | [Rectify a representative patch](https://craftpbr.com/guides/image-to-pbr-material). Correct lens distortion, white balance and broad exposure gradients. Remove glare and shadows that cross unrelated grains. Preserve mineral color and permanent stains. Treat depth and finish from one picture as estimates. |
| A new combination | Use [text to describe the surface](https://craftpbr.com/guides/text-to-texture-ai). If no generator is available, build the same shapes and masks in an available [procedural tool](https://craftpbr.com/guides/substance-painter-alternative). |

Check the exact [asset listing](https://craftpbr.com/guides/quixel-alternative-free) or [generator terms](https://craftpbr.com/guides/ai-3d-art-tools).
Confirm that the project can use the inputs and distribute the result as intended.
Use external uploads and paid generations only with authorization.
Keep the original files and `CREDITS.md` in `assets/source/<name>/`.
Record the source, creator, date, license, tool version, prompt, seed if available and edits.
Save the accepted files even when the tool supplies a seed.

## Make a 2 m soil tile with AI

This example adapts [CraftPBR’s AI material workflow](https://craftpbr.com/guides/create-pbr-materials-with-ai) to Genos.
Aim for a path seen from standing height and from a low camera.
Use a 2048 × 2048 master for this example. A 12 mm pebble spans about 12 texels.
A 0.5 mm grain spans half a texel. Let roughness represent grains that small.

### Select one base and height pair

Use this prompt with an available [material generator](https://craftpbr.com/guides/ai-pbr-material-generator).

> Top view of a 2 m square patch of compact brown loam after light rain.
> Irregular 30–70 mm clods. Sparse half-buried 8–20 mm gray pebbles.
> Dry crumbly crowns above shallow damp hollows. Fine dusty grit between clods.
> Even distribution. Seamless on both axes. No tracks, leaves, borders, perspective, glare or cast shadows.
> Return unlit base color and matching height. White means high.

1. Compare small [drafts](https://craftpbr.com/guides/generative-ai-textures) at the same scale. Change only the pebble density between drafts.
   Reject a tile with a diagonal light gradient, a central landmark or a border.
2. Inspect the full-size output. Keep separate files for the chosen base and height.
   If the tool returns only a color image, use it as a reference.
   Trace clods, pebbles and hollows into separate masks on that image.
   Build height from those masks. A dark pebble can stand above pale dust.
3. Offset the source and every mask by half the width and height with wrap enabled.
   Repair both center joins and their intersection. Apply the same repair to every affected mask.
   Repeat over 4 × 4 tiles for seams and 8 × 8 for recurring clusters.
   Keep the wheel track or a single puddle outside the repeat.

### Derive the other maps from the same features

Share the masks in an [editable graph](https://craftpbr.com/guides/node-based-material-editor-online) or layered source.
For a generated full set, use these steps to audit its channels.
The numbers below are trial settings for this example.

| Output | Procedure | Check |
|---|---|---|
| [Albedo](https://craftpbr.com/guides/ai-albedo-map-generator) | Save the unlit pigment in sRGB. Darken damp soil modestly in linear light. Exclude the pebbles from that soil mask. | Under a moving light, no painted glint or cast shadow stays beside a pebble. |
| Height | Work in a linear 16-bit master. Try an 8 mm vertical span. Round the clod crowns. Sink the pebbles partway into the soil. | A raised stone has a peak inside its outline. Keep deep ruts and silhouettes in geometry. |
| [Normal](https://craftpbr.com/guides/how-to-make-a-normal-map) | Derive tangent normals from the height slopes. Use a Sobel or Scharr filter with wrapped neighbors on both axes. Scale slopes to the tile’s 0.98 mm texel spacing. Normalize before encoding. | A flat area reads near RGB (128, 128, 255). A raised pebble catches the light on the same side as a real bump. |
| [Roughness](https://craftpbr.com/guides/ai-roughness-map-generator) | Start at 0.82 on dry soil, 0.52 in damp hollows and 0.65 on stones. Blend by finish. | With neutral gray albedo, the highlight narrows on damp soil. A pigment stripe alone leaves its width unchanged. |
| Ambient occlusion (AO) | Estimate cavity cover from the same relief with wrapped sampling. Start with white on exposed soil. If no estimate is reliable, use white throughout. | Occlusion stays near sheltered edges. A whole dark side of every stone suggests captured light. |
| Metallic | Use zero throughout. | Wet soil and pale stones both stay dielectric. |

Inspect one pebble, one hollow and one join at the same coordinates in every map.
If a pebble moves between maps, correct the shared mask and derive the affected maps again.
Preview the set on a sphere for reflection width and a flat patch for scale.
Move a small light at a low angle. If the clods look sharp enough to cut, halve the trial height span.
Regenerate the normal and AO from that height. Compare against the original under the same light.
If the tile sparkles in motion, reduce the finest normal or roughness variation separately.
Keep the results of the same camera move for comparison.

### Export and apply the soil

Use the [metallic and roughness workflow](https://craftpbr.com/guides/pbr-workflow).
Keep lossless [source files](https://craftpbr.com/guides/texture-file-formats-for-games) separate from the exported PNGs.
For a mesh, export `soil_albedo.png`, `soil_normal.png` and `soil_orm.png` in one folder.
Keep the normal and [packed channels](https://craftpbr.com/guides/texture-channel-packing) linear.
Match crop, orientation, UVs, dimensions and repeat before packing.

Pack AO into red, roughness into green and metallic into blue.
For 8-bit output, multiply each value by 255 and round once.
An exposed dry patch at the trial values reads **(255, 209, 0)**.
A damp patch with AO 0.8 reads **(204, 133, 0)**.
Reopen the PNG and check each channel against its source.
In the native mesh preview, separate `_ao.png`, `_roughness.png` or `_metallic.png` siblings can override the corresponding ORM channel.
Use a clean export folder to test the packed set.

For terrain, save the matching height master. Export a second base color PNG with [Genos height in alpha](TERRAIN.md#author-detail-height) for the ground material.
The native grid below checks the RGB, UV layout and lighting. Check parallax on the actual terrain model in a game scene.

For a trial, put the three PNGs under `genos-debug/soil/` in the editor’s working directory.
Load [mesh-editing](../mesh-editing/SKILL.md) before editing.
Open a new empty native document with `mesh.doc_open` and `{"name":"soil_trial","native":{}}`.
Pass this list as `command` to `mesh.doc_command` on that document.
The first two commands create an 8 m square and replace all face UVs.
On a mesh with approved UVs, run only `set_texture`.

```json
[
  {"command":"add_primitive","primitive":{"kind":"grid","width":8,"depth":8,"cells_x":32,"cells_z":32}},
  {"command":"project_uvs","projection":"planar","axis":"y","size":2},
  {"command":"set_texture","path":"genos-debug/soil/soil_albedo.png"}
]
```

Read the last reply. Check `width`, `height` and `unmapped_faces`.
On this grid, omitting `project_uvs` still loads the image but reports `unmapped_faces: 1024`.
Require zero before judging the placed mesh. Expect four repeats along X and four along Z.
Keep the subdivisions for a [close preview](MAPS.md#find-where-detail-disappears).
On a single 9 m quad, the viewer showed a flat patch at 30 cm with zero unmapped faces.
The visible draw reported `wanted=-` and the atlas showed mip 12.
With 32 × 32 cells the same maps and camera showed individual stones at mip 0.
If reopening a scratch copy, keep the document beside matching files such as
`soil.json`, `soil_albedo.png`, `soil_normal.png` and `soil_orm.png`. Check that both atlases appear.
Check the normal and roughness views for the same pebbles.
If the pixels stay stale after a same-path export, clear `set_texture` with `"path":null` in a separate call.
Then bind the image again. Leave the trial document unsaved.

Before saving a project mesh, put its exported set in the [family folder](../genos-engine/LAYOUT.md).
Bind the final albedo path, for example `assets/props/trail_patch/trail_patch_albedo.png`.
Keep the external set separate from recipe bake outputs. A new recipe bake generates its own maps.
A saved reference to `genos-debug/soil/soil_albedo.png` can pass the preview but fail `genos-assets check` with `ref_wrong_kind`.

For a [heightfield](TERRAIN.md), keep the broad damp regions in ground color.
Prepare a quieter grain image for `terrain-detail`. Its nearest band spans 4 m and uses rotated samples.
Do not rely on the 2 m mesh tile’s pebble positions there.
Use a mapped mesh for a close patch that must retain those highlights.

## Bake a unique mesh instead

1. Inspect [UVs](https://craftpbr.com/guides/what-is-uv-mapping) with a checker. Correct stretched squares and unintended changes of density.
   Check overlaps separately. Give unique marks their own space.
   Confirm the [coordinate set](https://craftpbr.com/guides/uv-channels) for every channel, including AO.
   If a layout changes, rebake the tangent normal for the new UVs.
2. For [trim sheets](https://craftpbr.com/guides/trim-sheets), align the faces with the strip at the intended density.
   Repeat along its length and pad the sides.
   For [UDIM sources](https://craftpbr.com/guides/udim-textures), check that every required channel covers every used tile.
   Bake to one atlas or [separate part sets](SKILL.md#4b-a-character-with-several-atlases) before native use.
3. Reserve a [gutter](https://craftpbr.com/guides/uv-padding) on each side at the smallest shipped resolution.
   To keep 2 texels per side at mip 2, start with 8 per side at mip 0.
   Leave 16 texels between islands. Extend valid edge values into the gap on each map.
   Check lower mips at grazing angles. Bake padding fills free space but cannot create it.
4. Assign [part materials](SKILL.md#1-assign-a-material-to-each-part) on the master.
   For a [trial bake](https://craftpbr.com/guides/texture-baking), replace `sample` with the source folder name.
   Supply `master.gmesh` or `master.json`. Put an explicit low mesh beside it as `cage.gmesh` or `cage.json` if needed.

```sh
genos-mesh-build --source assets/source/sample --out genos-debug/mesh-build/sample \
  --size 512 --padding 8 --miss-map
```

5. Read `bake.texels_baked`, `bake.ray_misses` and `materials[].texels` in `build_report.json`.
   Check that each intended material covers texels. An unused `default` entry can have zero.
   Locate misses in `sample_miss.png`. Compare the low silhouette, smoothing and ray reach before changing `--cage-offset` or `--max-distance`.
6. Compare `sample_material_id.png` with `sample_materials.json` even when misses are zero.
   A ray can hit a neighbor. Check narrow strips and separate interfering geometry.
   Use [IDs](https://craftpbr.com/guides/material-id-map) for selection and the tint mask for runtime tint.
   For [unique external paint](https://craftpbr.com/guides/3d-texture-painting), inspect the back faces for stray projection.
   Repeat the bake and checks at delivery resolution.

## Convert a set from another tool

Read the source graph before converting. These are examples of inputs to check.

| Source | Check before export |
|---|---|
| [Blender](https://craftpbr.com/guides/blender-pbr-materials) or [3ds Max](https://craftpbr.com/guides/3ds-max-textures) | Trace the shared UV transform, non-color inputs, normal node, bump scale and any gloss inversion. Bake procedural effects to the target layout. Keep AO separate from albedo. |
| [Unity](https://craftpbr.com/guides/unity-pbr-textures) | Identify the shader and smoothness source. For an HDRP mask with metallic R, AO G and smoothness A, Genos ORM is `(G, 1 − A, R)`. Ignore the detail mask in B. |
| [Unreal](https://craftpbr.com/guides/unreal-engine-texture-generator) or [Godot](https://craftpbr.com/guides/godot-textures-ai) | Compare each packed channel with the separate source. Verify any normal inversion in the original importer. Test a known bump before flipping green once. |
| [Three.js](https://craftpbr.com/guides/three-js-materials) | Check scalar multipliers and the UVs that AO actually uses. Resolve different layouts before packing. |
| [Roblox](https://craftpbr.com/guides/roblox-texture) | Distinguish a single color image from a complete set. For color, normal, roughness and metallic alone, supply white AO. |

## Check the imported result

Follow the [Genos map checks](MAPS.md) and [material review](SKILL.md#review).
For [validation](https://craftpbr.com/guides/pbr-material-validation), keep exposure fixed and a known material in view.
Compare broad neutral light, a small light from opposing directions along both UV axes and the actual scene.
If one axis reverses relief, check the tangent convention. If both reverse, inspect height polarity first.
If the reference also changes unexpectedly, check the lighting and exposure before editing maps.

Inspect the shipped mesh at close range, at player height and in motion through the mip changes.
Save the source settings, conversion steps, camera, light, channel views and lit comparisons.
Run `genos-assets sync` after asset changes, then `genos-assets check`.
Finish with the [art stage gates](../mesh-critique/GATES.md).
