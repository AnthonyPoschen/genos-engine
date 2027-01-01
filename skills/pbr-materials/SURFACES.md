# Choose what belongs in a surface

Record the material, finish, meters per tile, feature sizes and nearest camera distance.
Keep a reference with a known dimension. The external links point to CraftPBR guides.

For a prop, start with a [material recipe](SKILL.md). Use its `detail` pattern for a second scale.
For a unique surface, keep the source masks and bake their effects into the mesh maps.
Use the masks below for offline authoring. Genos recipes and terrain have no general splat map input.

For a [Genos heightfield](TERRAIN.md), put landforms in height and broad regions in grid color.
Genos samples one shared `terrain-detail` image at several scales. It subtracts a rotated sample to vary color.
Separate noise affects the normal. Use subtle, directionless grain.
Use a mapped mesh where individual stones, directional ripples or changes in roughness must hold their position.

## Choose detail for a path

1. **Set the scale.** On a 1 m mesh tile at 1024 pixels, a 12 mm stone spans about 12 texels.
   A 0.5 mm grain spans half a texel. Represent that grain through roughness.
   Check the size again at the mip the player sees.
2. **Shape the [dirt](https://craftpbr.com/guides/seamless-dirt-texture).** Cut deep ruts into geometry where the ground samples resolve them.
   Use normals for clods and splits. Keep dust matte. Smooth the packed centers of the tracks.
   The recipe parameter `dirt` deposits grime in recesses. It cannot form soil.
3. **Place [gravel](https://craftpbr.com/guides/gravel-seamless-texture).** Choose angular chips or rounded pebbles.
   Measure the smallest, typical and largest visible pieces. Vary burial depth.
   Pack fine particles into wheel tracks. Scatter a few larger stones beyond the shoulder.
   Inspect the contact points from the side. Crushed stone needs distinct faces under low light.
4. **Shape [sand](https://craftpbr.com/guides/seamless-sand-texture) where wind deposits it.** Model dune profiles.
   Align shallow ripple crests with the reference. Keep grain finer than the ripples.
   Check that the crests continue through joins and that the grains fade without sparkle.
5. **Follow drainage for [wet patches](https://craftpbr.com/guides/wet-surface-materials).** Darken porous soil first.
   For a continuous film, reduce roughness and soften fine normals. Preserve deeper channels.
   Keep metallic at zero. Check that water collects below the road crown and stops at the bank.
   For standing [water](https://craftpbr.com/guides/seamless-water-texture), use a scene water region such as `water lake`.
   Check the shoreline and the reflection as the camera moves.

## Bake the shoulder transition

1. Start with the path footprint in world units. Keep one source mask per [layer](https://craftpbr.com/guides/pbr-material-layering).
   For a gravel track over soil, use the track mask for placement and a separate mask for dampness.
   If you use [vertex paint](https://craftpbr.com/guides/vertex-painting), compare the triangle spacing with the edge width.
   Use a texture mask for narrow tread marks.
2. Treat [splat weights](https://craftpbr.com/guides/texture-splatting) as linear data. Clamp negative weights to zero.
   If the sum is zero, use soil alone. Otherwise divide each weight by the sum.
   Inside the overlap, let stone tops emerge before buried edges. Use a common baseline for both heights.
3. Apply the same final coverage to linear base color, roughness and the other affected channels.
   For [triplanar projection](https://craftpbr.com/guides/triplanar-mapping), use XZ on level ground in Genos.
   Transform decoded normals into one coordinate frame before the blend. Normalize the result.
   For extra [detail](https://craftpbr.com/guides/detail-maps), reorient fine normals onto the base.
   For a mesh bake, encode the final normal in the mesh tangent frame.
   Disable detail once to check that the larger slopes survive.
4. For [random stamps](https://craftpbr.com/guides/texture-bombing), seed placements in fixed coordinates.
   Include stamps from adjacent cells that cross the edge. Transform every map together, including the normal direction.
   Keep tracks and [local marks](https://craftpbr.com/guides/decal-textures) separate from the repeat.
   Use one outline for a mark and its finish. Check for a glossy halo at lower mips.

### Example with two materials

For the 12 mm stones, try a 6 mm height difference for full influence.
Let `g` be the normalized gravel weight. Use this example in the offline bake.

```text
h = clamp((gravel_mm - soil_mm) / 6, -1, 1)
gravel = g + 0.8 * g * (1 - g) * h
soil = 1 - gravel
```

At `g = 0.5`, a stone 6 mm above the soil gets 70% coverage.
A piece 6 mm below gets 30%. The two ends stay pure at any height.

### Check the result in motion

Offset all [tileable maps](https://craftpbr.com/guides/seamless-tileable-textures) together to expose both joins.
Preserve whole courses on regular patterns. Inspect an 8 × 8 repeat from above.
A straight line at the join points to a border error. A row of identical pale stones points to a landmark inside the tile.

Compare soil alone, gravel alone, an equal mix and the finished shoulder under the same low light.
Check that stone faces remain distinct across the transition.
Walk across a cell border and up the bank. Save matched overhead, eye-level and low views.
If the edge moves as the camera recedes, repeat the bake with the height coefficient at zero.
If only the highlight jumps, inspect the normal and roughness at that edge.

## Match other surfaces to the reference

| Surface | Authoring choice | What to check |
|---|---|---|
| [Grass](https://craftpbr.com/guides/seamless-grass-texture) | Vary dry and green patches. Match nearby blades to distant cover. | Walk back until blades disappear. Check for a color ring. |
| [Snow](https://craftpbr.com/guides/seamless-snow-texture) | Model drifts. Give packed tracks a tighter highlight than powder. | Check that the track crosses tiles only once. |
| [Stone](https://craftpbr.com/guides/seamless-stone-texture) and [cobbles](https://craftpbr.com/guides/seamless-cobblestone-texture) | Carry bedding across rock faces. Model exposed ledges and raised paving edges. | Lower the camera until the stones overlap. Look for flat outlines or black rims. |
| [Asphalt](https://craftpbr.com/guides/seamless-asphalt-texture) | Repeat the aggregate. Locate polished tire lanes and road paint along the route. | Follow the lanes around a bend. Check line spacing and drainage. |
| [Concrete](https://craftpbr.com/guides/seamless-concrete-texture) and [brick](https://craftpbr.com/guides/seamless-brick-texture) | Vary curing across the pour. Recess mortar and preserve the bond. | Check long walls for repeated stains or a skipped course. |
| [Stucco](https://craftpbr.com/guides/stucco-texture-seamless) and [tadelakt](https://craftpbr.com/guides/tadelakt-texture-seamless) | Measure stucco grit. Use shallow pores and broad polished strokes for tadelakt. | Sweep a highlight around a corner. Look for a change of scale or excessive ridges. |
| [Terrazzo](https://craftpbr.com/guides/terrazzo-texture-seamless) and [marble](https://craftpbr.com/guides/seamless-marble-texture) | Keep ground chips flush with the binder. Follow vein direction across each slab. | Check a long reflection for raised chips or a roughness seam. |
| [Wood](https://craftpbr.com/guides/seamless-wood-texture), [floors](https://craftpbr.com/guides/seamless-floor-texture) and [courts](https://craftpbr.com/guides/basketball-court-texture) | Stagger plank ends. Place lane markings and pivot scuffs once. | Check grain along boards and a continuous finish over sealed paint. |
| [Bark](https://craftpbr.com/guides/bark-texture-seamless) | Carry growth direction through forks. Adjust plate size on younger branches. | Orbit the trunk. Look for sideways ridges or repeated scars. |
| [Metal](https://craftpbr.com/guides/seamless-metal-texture), [black steel](https://craftpbr.com/guides/black-steel-texture-seamless) and [rust](https://craftpbr.com/guides/seamless-rust-texture) | Match the finish. Genos `blued_steel` stays metallic. Intact `painted_steel` paint and rust are dielectric. | Check ORM blue at chips. Inspect brush direction in a moving reflection. |
| [Fabric](https://craftpbr.com/guides/seamless-fabric-texture) and [leather](https://craftpbr.com/guides/seamless-leather-texture) | Give weave and hide grain a measured pitch. Vary polish where hands rub the raised grain. | Check for sparkle at arm’s length and folds that survive the fine detail. |
| [Fur](https://craftpbr.com/guides/fur-texture-seamless) | Follow growth from root to tip. Use geometry for tufts at the outline. | Check the profile and undercoat coverage at distance. |
| [Paper](https://craftpbr.com/guides/seamless-paper-texture) | Tile subtle fibers. Model curled edges and place each fold once. | Rotate the sheet for a second scan. Scanner streaks stay fixed. |
| [Glass](https://craftpbr.com/guides/glass-seamless-texture) | Put smudges in roughness. Genos lens recipes render opaque. | Move the light to check the smudge. Test any required transmission against a visible background. |

## Eyes and wet lid margins

Attach the iris and pupil UVs to each rotating globe. Keep the highlight
in the lighting response. Inspect the dark iris border and sclera at
side gaze. Blend the warm tint across the lid rings with a continuous
weight. Assigning a contrasting material to a rectangular inner corner
patch left a visible tab on Dunlin B7. The gradient removed it. Check
the closed seam too. Capture the native material beside the authoring
preview and state which channels survive. The B7 viewer used an albedo
atlas while Blender also varied coat and roughness.
