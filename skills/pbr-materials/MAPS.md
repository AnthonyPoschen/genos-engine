# Choose a map and trace lost detail

Use this reference when a material looks soft, shiny, flat or unstable in motion.
The CraftPBR links explain the techniques. The Genos limits below apply to
[mesh recipes](SKILL.md) and the [terrain renderer](../../docs/systems/renderer.md#terrain-transitions).

## Find where detail disappears

1. Pick a feature of known size, such as grooves 10 mm apart on a ramp.
   Record the camera, output size, light and exposure.
2. Compare the source crop, `albedo`, `normal` and `lit` at the same point.
   Repeat at player height and at a grazing angle. Move sideways, turn away and return.
3. Read `render.get_material_settings` and `render.get_material_stats` with `{}`.
   In `stream`, match each visible `texture_stream_part` to its `texture_stream` by `texture`.
   Check `kind=color` and `kind=normal` separately where present.
   Save the probe lines with the cropped views before and after each change.
4. When Play adds a character, capture the same view on entry and after
   streaming settles. Repeat after Stop. If a detailed yard and a new
   character both turn blurry, check the shared atlas. A slow preceding
   view once left the next upload limited to one byte per frame. Check
   the [atlas replacement test](../../docs/systems/asset-loading.md#4-async-streaming)
   before changing UVs or rebaking either asset.

Each mip halves the previous level's dimensions. Level 0 has the most detail.
The draw's `wanted` estimates its own need. Another draw can request finer detail for the shared atlas.
`resident` gives the finest loaded level. `shown` gives the level available in the sampled image.
A dash supplies no numeric result.

| Observation | Next check |
|---|---|
| Close-up is blank with `visible=true wanted=-` on a large plane. | Compare a [subdivided trial grid](WORKFLOW.md#export-and-apply-the-soil) at the same scale. Check both atlas levels again before editing the maps. |
| The surface sharpens after a pause. | Check [streaming](https://craftpbr.com/guides/texture-streaming). For each needed atlas, wait for numeric `shown <= wanted`. If `resident` stays coarser too, compare `committed` with `budget`. Check `refused` and `evictions`. |
| The atlas settles at a coarse mip. | Read `texture_quality`. The finest levels for Ultra, High, Medium and Low are 0, 1, 2 and 3. A positive [mip bias](https://craftpbr.com/guides/texture-lod-bias) requests coarser detail. A negative bias can increase shimmer. |
| The atlas shows 0 but the surface stays soft. | Check the source crop and its [resolution](https://craftpbr.com/guides/texture-resolution) on the actual surface. A 1024-texel span over 4 m gives 256 texels/m. A 10 mm repeat gets 2.56 texels at mip 0 and only 1.28 at mip 1. |
| The surface looks sharp from above but smears down the road. | Compare [filtering](https://craftpbr.com/guides/texture-filtering) during the same slow pan. Genos filters opaque RGBA color along the long axis of the pixel footprint. Terrain grain, normal maps and alpha masks use separate paths. |
| Blocks appear only in the packaged build. | Compare the same crop and mip before and after [compression](https://craftpbr.com/guides/texture-compression). Inspect normal and mask channels separately. PNG size says little about GPU memory. |
| A line appears every tile or beside a UV island. | Check both edges of a 2 × 2 repeat for [wrap errors](https://craftpbr.com/guides/texture-address-modes). For an [atlas](https://craftpbr.com/guides/texture-atlas), match island placement across maps. Check edge padding at the coarsest visible mip. |
| Detail drifts far from the world origin. | Repeat a matched view near the origin. Check whether an asymmetric mark shifts with distance from the origin. Suspect [coordinate precision](https://craftpbr.com/guides/texture-coordinate-precision) if it does. |

### Separate terrain color from terrain grain

Check the editor's `terrain:` log for installed cells and `refined` insets after a move.
If the road outline changes with the grid, inspect the [terrain samples](TERRAIN.md).
The texture probe alone cannot establish which geometry arrived.

Genos uses one shared `terrain-detail` tile with [linear height in alpha](TERRAIN.md#author-detail-height). The shader subtracts two samples
of that tile and adds procedural variation. A constant tile cancels the image grain
while the procedural relief remains. Use a constant tile of the same size in a
scratch scene to isolate the image. Keep broad soil colors in the heightfield albedo.

The [grain shader](../../crates/render/shaders/gbuffer.frag) fades between 4 bands.
The first repeats every 4 m. Each next period is 5.3 times longer.
The [streamer](../../crates/render/src/material_stream.rs) estimates demand from the widest band.
Even at `shown=0`, a pixel can span too much ground for the finest grain.
Inspect the transition in motion. For layered materials in other renderers,
[texture arrays](https://craftpbr.com/guides/texture-arrays) need matching slice indices across maps.
Genos has no such layer selector on `terrain-detail`.

## Choose the mesh channel

Check the [PBR response](https://craftpbr.com/guides/what-is-pbr) under a second light direction.
Follow one scratch across all maps. Preserve its position and physical width.
For a wear boundary, [blend the two surface states](https://craftpbr.com/guides/pbr-energy-conservation)
with one mask. A chip through paint can expose metal and change the highlight width at the same edge.

| What changes | What to inspect |
|---|---|
| Body color | Keep fixed shadows, shine and AO out of [albedo](https://craftpbr.com/guides/what-is-an-albedo-map). Check that the renderer performs [sRGB decoding](https://craftpbr.com/guides/srgb-vs-linear-textures) exactly once for encoded base color. A stored 0.5 becomes about 0.214 in linear light. Normal and ORM data at 0.5 must stay 0.5 before vector decoding. |
| Recesses | ORM red stores [ambient occlusion](https://craftpbr.com/guides/what-is-an-ambient-occlusion-map). White means open. Use [cavities](https://craftpbr.com/guides/cavity-map) to locate trapped dirt and convex [curvature](https://craftpbr.com/guides/curvature-map) to locate plausible wear. A [bent normal](https://craftpbr.com/guides/bent-normal-map) describes open directions. Keep it out of the surface normal slot. |
| Highlight width | Lower ORM green for polished patches. Higher [roughness](https://craftpbr.com/guides/what-is-a-roughness-map) spreads the [microfacet reflection](https://craftpbr.com/guides/microfacet-brdf). If highlights sparkle, test reduced `relief` and reduced `roughness_variation` separately. |
| Exposed metal | Use [metalness](https://craftpbr.com/guides/what-is-a-metalness-map) in ORM blue. Paint, rust and soil take 0. Bare metal takes 1 and its base color tints the reflection. A legacy [specular map](https://craftpbr.com/guides/specular-map) describes reflectance and needs conversion. |

For a [trial bake](WORKFLOW.md) with `--miss-map`, compare ORM red with `<name>_ao.png`
only at green hits in `<name>_miss.png`. Inspect red misses separately.
Exclude the dark background when you count covered texels by material ID.
Check padding separately for bleed at distance.

The material ID map extends into padding. On a 512 × 512 test bake,
counting every metal ID gave 4,762 texels. The green hits gave 2,204,
which matched the legend. All 3,649 AO differences across materials fell in padding.

### Separate the mesh from the normal map

1. Inspect the silhouette and clay view. If a ridge must break the outline, use geometry.
   [Displacement](https://craftpbr.com/guides/what-is-a-displacement-map) needs enough vertices.
   [Parallax occlusion](https://craftpbr.com/guides/parallax-occlusion-mapping) shifts samples in a compatible shader. Neither is a recipe control.
2. Try a flat [tangent normal](https://craftpbr.com/guides/what-is-a-normal-map) near RGB `128,128,255` on a scratch copy.
   If the shadow edge still follows triangles, check the [shadow terminator](https://craftpbr.com/guides/shadow-terminator-artifacts).
   Inspect bevels and [weighted corner normals](https://craftpbr.com/guides/weighted-normals) before the next bake.
3. If the seam disappears, check UV splits, triangle diagonals, mirrored islands and the green channel sign.
   The [Genos bake](../../docs/systems/material-recipes.md#bake) uses [MikkTSpace-style tangents](https://craftpbr.com/guides/mikktspace-normal-maps).
   The renderer derives tangents per pixel. Recheck curved faces under moving light.
4. Rebuild [object-space normals](https://craftpbr.com/guides/object-space-normal-map) in tangent space for this slot.
   A [bump map](https://craftpbr.com/guides/what-is-a-bump-map) supplies scalar heights.
   [Convert slopes to directions](https://craftpbr.com/guides/normal-map-vs-bump-map) before import.
   Recipe `relief` uses a whiteout [normal blend](https://craftpbr.com/guides/normal-map-blending).
   Check that flat detail preserves the baked slope.

## Recognize effects outside the recipe

Treat these references as tests for a missing effect. Record any approximation in the handoff.

| Symptom | What to compare |
|---|---|
| Metal reads black or reflects the wrong room. | Compare smooth metal and rough paint under the same [environment lighting](https://craftpbr.com/guides/image-based-lighting-pbr). Check the active specular path. Where [reflection probes](https://craftpbr.com/guides/reflection-probes) exist, carry a polished reference across the doorway. |
| A finish looks wrong only as the camera turns. | Look for a second [coat reflection](https://craftpbr.com/guides/clear-coat-materials), a [directional highlight](https://craftpbr.com/guides/anisotropic-materials) along a brushed finish or [iridescent color travel](https://craftpbr.com/guides/iridescent-materials). Keep these moving effects out of base color. |
| Fabric or skin looks flat. | Check [fiber sheen](https://craftpbr.com/guides/sheen-materials) at grazing angles. Compare thin and thick regions under backlight for [subsurface scattering](https://craftpbr.com/guides/subsurface-scattering-materials). |
| A leaf vanishes at distance. | Check [opacity](https://craftpbr.com/guides/what-is-an-opacity-map) against the mask cutoff. Compare the fraction of texels that survive at each mip for [alpha coverage](https://craftpbr.com/guides/alpha-coverage-mipmaps). The [Genos glTF raster path](../../crates/render/src/gltf_draw.rs) treats `BLEND` as a 0.5 cutoff. |
| A transparent edge has a halo or flickers. | On a blending path, check [premultiplied alpha](https://craftpbr.com/guides/premultiplied-alpha) over black and white. With [dithered coverage](https://craftpbr.com/guides/dithered-transparency), repeat after a camera cut. Neither creates glass [refraction](https://craftpbr.com/guides/index-of-refraction-in-3d). |
| A bright or moving surface looks painted. | Check [emission](https://craftpbr.com/guides/what-is-an-emissive-map) in darkness and nearby illumination separately. For a [flow map](https://craftpbr.com/guides/flow-map-texture) with signed offsets, verify that the neutral RG midpoint stays still through a loop. |
