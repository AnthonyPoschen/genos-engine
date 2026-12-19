# Make ground hold up at walking distance

Start with a named player view, the nearest inspection distance and a reference with a known dimension.
Keep one view along the ground and one from above.
If the complaint is about a screenshot, match the buildings and horizon first.

## Find the surface under the camera

1. Read the scene's `name`, `kind`, `terrain`, `terrain-level`, `terrain-spacing`, `terrain-inset`, `terrain-detail` and `terrain-model` lines.
   Resolve paths relative to the scene file. Check that the editor opened that scene.
2. Identify the visible material. A courtyard, runway or shoulder can cover the heightfield.
   In a scratch copy, omit just that model and capture the same view.
   Check that the ground itself disappears. Missing buildings alone tell you little about the yard.
   Restore the model. In a scratch copy, apply a checker to just the suspect primitive.
   Duplicate any shared material first. Confirm where the checker appears and inspect the UVs.
   A collision surface name alone cannot identify the top visible layer.
3. Record the grid spacing, material dimensions and [displayed mip for each atlas](MAPS.md#find-where-detail-disappears).
   Check `refined` in the terrain log for an inset. A fine grid and a sharp texture solve different problems.

| What the player needs | Where to put it |
|---|---|
| A bank that hides a vehicle, a road crown or a ditch | Shape height samples or geometry. Check collision and driving separately. |
| Broad alluvial fans, washes and field boundaries | Use the heightfield's RGB samples. Keep shared edges identical. |
| Shared, directionless grit across the landscape | Use one [heightfield tile](#make-a-heightfield-tile). |
| Stones with aligned color, relief and finish, or directional road texture | Use a [mapped ground mesh](#make-a-mapped-ground-mesh) with a repeating PBR set. |
| A local turn, damp verge or wear at a doorway | Use vertex tint for broad color changes. For local changes of finish, bake the affected area into a distinct material. |
| A stone that interrupts the skyline or casts its own shadow | Place geometry. Check contact at a low angle. A normal map leaves the profile flat. |

## Budget detail in meters

Measure the smallest feature that needs a recognizable shape. Count texels across that feature in **both** directions.

```text
texels per meter = texture width × UV repeats / distance in meters
texels across a feature = width in meters × texels per meter / 2^shown_mip
```

For a rotated edge, divide the length of `(Δu × width, Δv × height)` by its world length.
Use unwrapped UVs and the final vertex positions. Check all triangle edges.
Inspect a checker for skew and folds too. An edge count alone can miss a flattened triangle.

| Layout (mip 0 unless specified) | Texels per meter | Texels across 20 mm |
|---|---:|---:|
| One 2080 px image across 208 m | 10 | 0.20 |
| One 4096 px image across the same yard | 19.7 | 0.39 |
| A 2048 px tile every 4.5 m | 455.1 | 9.10 |
| The same repeat at mip 1 | 227.6 | 4.55 |

The first row came from a yard that looked blurred even with `shown=0`.
A useful starting goal for its 20 mm chips was four texels across.
The last two rows allow a small shape and an edge. Finer powder can affect roughness.
A grazing pixel can still cover several stones. Check the filtered result in motion.

## Author detail height

Include height with new ground textures. Keep a linear master, preferably 16-bit, and use the same periodic relief for normals and cavities.
Measure relief in millimeters relative to the ground plane. Choose a [span](../../docs/systems/renderer.md#height-on-nearby-surfaces) in millimeters and encode `round(85 + mm × 255 / span)` in the 8-bit alpha channel, clamped to 0–255.
Byte 85 means level ground. At the default 16 mm span, white sits about 10.7 mm above it. Black lies about 5.3 mm below.
Keep RGB unpremultiplied. Check for clipped plateaus at both endpoints.
For a grayscale AI depth estimate, locate the compacted soil first. Scale its difference from the soil value before encoding.
A PNG stored beside the material is useful for editing. It takes an explicit packing step for the shader to read it.

- For a heightfield, use RGB grain plus height in the `terrain-detail` PNG. Varying alpha carries relief across the [grain bands](MAPS.md#separate-terrain-color-from-terrain-grain). Constant alpha keeps it flat.
- For a mapped ground mesh, use the RGBA base texture with the material declaration below. Keep the normal and ORM maps aligned. Leave the extra field out for cutouts, metal and flat materials. This path requires direct glTF loading.
- Check a close oblique view with height on and off. Move sideways a few centimeters. Stone crowns should shift against the soil while the large track stays in place. Inspect the join between tiles. At floor level, verify that raised stones hide the soil behind them. Check that the highest terrain sample stays below the deepest dip in any overlaid mesh. Collision and shadow casters use the original mesh.
- Walk across an open patch and watch for a ring that follows the camera. Check the same ground from above. The [distance fade](../../docs/systems/terrain.md#game-use) starts at 64 m and ends at 192 m. If relief vanishes earlier, check the texture scale and displayed mip. Use a longer lens to distinguish a small projected stone from a missing height signal.
- On AI images, compare several stone contours across the color and height outputs. Do this again after tiling. Choose one overlap cut using both images and carry the cut through every channel. Recompute gradients after rotation. A sharp seam in height can survive seamless color.

## Make a heightfield tile

1. Keep height, large color regions and the shared detail image separate.
   Use `genos-terrain-view metrics PATH.terrain` to confirm the packed source.
   Read `terrain-spacing` in the scene for the actual distance between samples.
2. Start with a seamless neutral tile. Try a 1024 px image for the first 4 m band.
   Remove broad light gradients and conspicuous rocks. For a procedural source, wrap the stamp coordinates and filters on both axes.
   For example, subtract a wrapped local average from the grain. Add the residual to an even gray and leave headroom before clipping.
3. Add the image once to the scene. Use the paths for your project.

```text
terrain ../world/valley.terrain
terrain-detail ../world/gravel.png
```

The [terrain shader](MAPS.md#separate-terrain-color-from-terrain-grain) subtracts a second rotated sample.
It also warps the coordinates and changes scale with the pixel footprint.
A single dark stone can therefore produce a light mark elsewhere.
Separate noise affects the normals. Adjacent normal and ORM files have no effect here.

4. Compare a constant tile and the candidate at equal dimensions in a scratch scene.
   Inspect a bank, bare ground and a grassy area. Check the slope and the transition to the distance.
   Reduce the residual if the hillside looks speckled. Avoid solving a local problem by increasing contrast everywhere.

## Make a mapped ground mesh

1. Build a [tile from a prompt or capture](WORKFLOW.md#make-a-2-m-soil-tile-with-ai) or use [procedural layers](SURFACES.md#choose-detail-for-a-path).
   Choose a physical period before drawing. Reserve tire loops and distinctive stains for the site.
2. For gravel, scatter several sizes of angular chips. Vary the burial depth with the local dust cover.
   Keep one outline per chip. Use that outline for the pigment, height and roughness masks.
   Use the maximum exposed height where chips overlap. Keep the pigment of the highest chip.
   Derive slopes with wrapped neighbors. Keep metallic zero and inspect hollows separately from mineral color.
3. Use local meters for UVs. A flat 9 m strip with a 4.5 m tile runs from U 0 to 2.
   For a road, use distance along the route and offset across it. Preserve the same phase through bends.
   For a yard, use continuous XZ coordinates. A small smooth offset in meters can break up a repeat.
   Apply it to all maps together. Check density again after the offset.
4. Export an opaque glTF or GLB in world meters. Reference it with `terrain-model ../world/yard.glb`.
   Put the following properties on the material. Replace the example indices with the actual texture indices.

```json
{
  "extras": {"genosHeightInBaseAlpha": true},
  "pbrMetallicRoughness": {
    "baseColorFactor": [1, 1, 1, 1],
    "baseColorTexture": {"index": 0},
    "roughnessFactor": 1,
    "metallicFactor": 0,
    "metallicRoughnessTexture": {"index": 2}
  },
  "normalTexture": {"index": 1},
  "occlusionTexture": {"index": 2}
}
```

Use sRGB base color with [linear height in alpha](#author-detail-height), linear tangent normals and linear ORM. Keep all three on `TEXCOORD_0`.
Static glTF models use [occlusion red for indirect light](../../docs/systems/lighting/README.md#terrain-model-shadows).
When the site has a unique contact bake, bind that image as `occlusionTexture` with its own UV set instead of repeating the contact marks.
The normal and roughness follow the shifted base color. The site bake stays fixed.
The source atlas scales images larger than 4096 on either axis to fit.

5. For broad wear, write linear RGB multipliers to `COLOR_0`. White preserves the material.
   Refine the mesh where a track turns or a mask changes rapidly. Keep flat open areas sparse.
   Keep lighting out of the repeat. Only use fixed site shade when the game fixes the sun and buildings.
   The [source importer](../../docs/systems/loading.md#limits) ignores vertex alpha. Editable source and cooked mesh files omit the tint.
   In an engine checkout, run `cargo run -p genos-load --example gltf_info -- yard.glb`.
   A zero colored vertex count means the imported scene has no tint. A positive count still needs a visual check on the right primitive.
6. Check the gap to the ground at triangle centers and edge midpoints with each inset level.
   Match the terrain triangle diagonal. Fix buried or competing faces before tuning the maps.
7. Check [terrain bounce](../../docs/systems/lighting/README.md#terrain-bounce) on a neutral wall.
   Compare a sunlit patch and a patch under a roof with the same material.
   Change only the floor color. In the bounce view the wall should pick up that color
   wherever light reaches the floor. Check which surface is on top first.
   The floor panels inside the Long Rise hangars cover the yard gravel, so changing
   the gravel alone tests the apron.
8. To check solid props, put a stack of cases near a neutral wall. Keep the
   camera, exposure, sun and lids fixed. In a test copy change only the
   hidden side facing the wall from dark to light. Compare the same wall
   pixels in the bounce view. They should brighten while distant canvas
   stays steady. If each lid leaves a dark stripe and changing the sides
   has no effect, check winding and the [side samples](../../docs/systems/lighting/debug-standard.md#terrain-bounce).
   A single-sided lid cannot represent a closed case. Model the sides and
   bottom, and reserve double-sided materials for sheets.
9. If a shaded room looks too orange, run the [doorway test](../../docs/systems/lighting/debug-standard.md#terrain-bounce)
   before changing the material. Save the open and blocked exposures for
   sun alone and sky alone. Check the wall behind the cases and the narrow
   strip where the floor passes under it. Keep AO and the texture fixed.

## Prove the change in the game

This example uses Assault Element’s `ae-marah` scene. Run from the game root. Substitute the scene, camera and an unused port.
Use the same driver, resolution and lighting for each comparison.

```sh
GENOS_SCENES="$PWD/assets/scenes" genos-editor --scene ae-marah --headless \
  --mcp-port 18938 --size 1440x900 --frames 50 --out genos-debug/ground/near \
  --drive '{"do":"camera","target":[-4,7.6,12],"yaw":0.15,"pitch":-0.61,"distance":2.9}'
```

Open `editor.png` after exit. Confirm the scene and check the final `texture_stream` lines.
If any needed `shown` level is coarser than `wanted`, repeat with more frames and check the budget.
A frame count alone cannot prove readiness.

- At 30 cm, look for smeared stones, fixed highlights, seams and mismatched normal edges.
- At player height, compare the nearest ground at native resolution. Move sideways and watch for sparkle.
- From above, check repeated clusters, isolated dark marks, route width and transitions.
- For each map, compare the average absolute step across its wrapped edge with typical adjacent steps inside it.
  Check both axes. A similar average can hide one bad stretch. Inspect several repeats under low light.
- Save labeled pairs with the same crops. Record the measured density, mip levels, file size and remaining faults.
  Rebuild from the source and check the exported files again. Run `genos-assets sync`, `genos-assets check` and the [stage gates](../mesh-critique/GATES.md).
