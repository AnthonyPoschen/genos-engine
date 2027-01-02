# Foliage and wind

## Goal

Paint grass on the same triangles a player walks on. Let wind bend the
visible clumps. The CPU strand simulation also models pressure from
moving bodies and fallen branches. Keep clumps visible on distant slopes as
the camera climbs. A blow can shake a tree, shear one fork or fell
the whole trunk. Games can reuse the strand simulation on other surfaces.

The [geometry viewer](geometry.md#procedural-comparisons) tests procedural plants,
shared forks and idle wind at fixed density. It uses instanced meshes.
Painted grass and interactive trees keep their own simulation.
When terrain cells enter or leave, `Grass::reproject_changed` resamples
patches that overlap those cells, including the reach of tuft slope samples.
Unchanged patches retain their roots and draw slots.
Check against full reprojection with `cargo test -p genos-foliage distant_ground_changes`.

## Procedural plants

See [Flora generation](flora-generation.md) for a game integration example and the
[experiment history](geometry/flora-progress.md) for measured changes in cover and frame cost.

Use [PlantRecipe](../../crates/foliage/src/procedural.rs) to grow one mesh family
for many placements. A game supplies the kind, seed, number of primary branches
or blades, spread, lift and stem bend. The cubic stem curve starts at the root.
A fir grows boughs, sprays and needles. Broadleaf trees and shrubs grow forked
limbs, shoots, buds and folded leaves. Grass uses curved, twisted blades and
optional seed heads.

```rust
use genos_foliage::procedural::{Detail, PlantKind, PlantRecipe};

let mut recipe = PlantRecipe::new(PlantKind::Broadleaf, 73);
recipe.growth.branches = 16;
recipe.growth.spread = 1.25;
recipe.growth.bend = [0.05, -0.02];
let plant = recipe.generate();
let levels = plant.economy_levels();
let parts = plant.branch_parts(Detail::Economy);
```

Each branch has its own repeatable sequence of random numbers. Requesting a
coarser level first or skipping a shoot leaves the other branches unchanged.
Store the recipe, generator version, placement and fork choice to recreate
a plant. Repeatability is tested within a build. Floating point geometry
is local to the client and has no cross-platform bitwise guarantee.

`levels()` gives the source, near, middle and far meshes. `economy_levels()`
replaces only the finest woody mesh. It keeps the grass blades and seed heads.
`branch_parts(detail)` returns the common geometry, original forks and alternate
forks for the same attachment points. Every fourth primary limb can change.
Grass and plants with fewer than four limbs have no fork choice.

Run `cargo test -p genos-foliage procedural -- --nocapture` to check repeatability,
reconstruction from shared parts and projected cover. The cover test counts
the intersection with the original silhouette. Equal pixel totals alone can
hide new gaps in a bush.

### Importing planted meshes

For a terrain glTF, name every material in a plant mesh `Foliage RRGGBB`,
using six hexadecimal digits. Use untextured triangles with normals, a root
at the local origin and optional vertex colours. Genos multiplies the
material colour by the vertex colours and batches repeated placements of
each mesh for wind and visibility. Collision still uses the original model.

Each imported placement casts a shadow, including small shrubs and plants
outside the camera view. The [renderer](renderer.md#static-plant-batches)
shares one triangle tree per batch. Shadows follow the sun and use the
resting shape of the plant. Wind moves the visible leaves only.

Use upright placements with positive uniform scale and yaw. Skinned,
tilted and nonuniformly scaled placements keep their ordinary glTF draw.
Individually editable children also keep that draw so the editor can move
them independently. These exceptions receive no plant wind.

### Leaf surfaces and lighting

The Nanite plant path finds green triangles that share edges before it builds
clusters. Each connected blade gets coordinates along and across its surface.
Two leaves that meet at a bud keep separate coordinates. A single triangle
represents a grass blade with two root corners followed by the tip.

Genos bakes three patterns each for grass, broad leaves and folded leaves
when it allocates the [blade atlas](../../crates/render/shaders/blade_templates.comp).
The 3.375 MiB image holds colour, transmission, relief and roughness at
eight resolutions. A seven-blade grass crown shares three patterns. Each
blade still has its own shape, tint, wind weights and lighting. The pattern
follows the undeformed mesh through wind. Blades that survive a change of
detail keep their surface coordinates and sky exposure.

The shader filters between adjacent resolutions and fades the fine detail
as the pixel footprint grows. It infers leaf tissue from green pigment.
Brown stems and dried leaves keep their existing finish. This heuristic
can miss red foliage or include green stems.

Run `cargo test -p genos-render --lib grass_reuses_three_templates` to check
the seven blades and both coarse levels. Use
`cargo test -p genos-render --test gate_presented -- small_leaves_have_surface_detail leaves_transmit_backlight --test-threads=1`
to check the surface and transmission in the presented image.

Genos weights each vertex colour by triangle area when it registers a plant.
An off-screen beam hit uses the [mean colour](../../crates/render/src/foliage/plants/albedo.rs)
of the entire plant. The preview shadow tree includes both forks, so its beam
colour represents the combined mesh. Each visible fork uses its own vertex
range and colours for the [directional atlas](flora-generation.md#follow-a-plant-through-the-renderer).
The atlas stores the surface, so moving and destroyed lights use the current
frame's lighting. Run `cargo test -p genos-render --lib replanted_crowns`
to check both uploads after a placement change.

Rasterization and shading use the same instance and wind palette. The G-buffer
stores the distance and normal at the sample that won the depth test.
Green samples use the same transmission as distant leaf triangles.
Coverage selects gaps. Billboard pixels use full sky visibility for the
local leaf material. The 64 coarse sky values in the geometry pool describe
the underlying volume and do not set that material's sky visibility.

Run `cargo test -p genos-render --lib -- tiny_crowns distant_forks crown_detail`
to check sky gaps in the underlying volume, the cold start and camera turns.
Check `vox_cnt` and `vox`
in `NANITE_MS` for the crown count and raster time. Run
`cargo test -p genos-render --test nanite_presented nanite_foliage_assemblies`
to inspect the grove on the right horizon and wind in the foreground.

Run `genos-foliage-view --export-plant 56 --dump` to inspect the number of
vertices with blade coordinates and the minimum sky visibility byte on stderr.
To compare the same view, build with `--features genos-render/knockout`.
Set `GENOS_KNOCKOUT=leaf_light` for detail alone, `leaf_detail` for lighting
alone or `leaf_detail,leaf_light` for the original finish. Unset the variable
for both. Normal release builds always use both.

### Instancing and idle movement

Pass four sets of `branch_parts` and one choice per placement to
`PlantLods::add_branched`. Each level stores the original forks, common geometry
and alternate forks consecutively. Two overlapping vertex ranges share the
common geometry. Each visible choice gets one draw with its own placement
offset. A single choice costs less memory than a pair. Use pairs when the
game needs additional shapes. Every placement uses the same fork choice in
both projections.

Call `World::set_plant_wind(seconds, strength)` before LOD selection. A value of
0 freezes the plant, 0.2 gives idle movement and 1 gives full sway. Two waves
advance once for the whole world. Cached phase at the root and yaw determine
the motion of each visible instance. The vertex shader bends its height along
a cubic curve. The root stays fixed. The normal follows the curve and culling
includes the maximum excursion. Both views reuse one 32-byte placement record.

This is cosmetic movement with a fixed prevailing direction. Individual
branches follow the stem. It has no collision response or replicated pose.
A headless server can omit the meshes and wind entirely.

### Shared wind on Nanite plants

Each tuft or tree selects one of 16 wind phases from its root and yaw.
The first four transforms per phase anchor the root and bend the plant
at three heights. Triangle plants in active wind share a table of blends
for each adjacent pair of transforms and each of 256 possible weights.
The renderer prepares this table once per frame. It adds 768 KiB to
the wind upload when a moving triangle plant is present. Distant voxel
crowns still use the original 64 transforms.

Hardware and software rasterization and surface shading read the same
blend. Rotation and height put each vertex in world axes before the wind
moves it. Roots, calm plants and settled grass skip the bend. If the two
stored weights round to a sum other than 255, the shader evaluates the
original blend. Each stage still transforms positions. The table only
shares the calculation of the bend, so the engine can light the moving
surface from the current frame.

Run `cargo test -p genos-render --lib shared_wind` for the position and
normal comparison. Run `cargo test -p genos-render --test nanite_presented -- nanite_mown_grass nanite_foliage_assemblies --test-threads=1`
for the presented wind, tuft and crown checks.

### Plant visibility

Each plant family shares one binary tree across its four mesh levels.
The builder splits the longer horizontal axis at the median until a leaf
has at most 16 placements. Node bounds include all mesh levels and maximum
sway. The tree stores placement indices. The renderer retains the original
plant order for each level and branch choice before it partitions the lens records.

For perspective views, the nearest depth and tallest member can prove that a
whole group uses the last level. A group that intersects the lens uses the
maximum possible magnification for this test. The test respects LOD hysteresis.
Other groups descend to the original selector. Parallel views use individual LOD tests.

`World::plant_culling` defaults to `PlantCulling::Hierarchy`. To enable
terrain occlusion, assign `TerrainOccluder::new(&world, index)` to
`world.plant_occluder` after the opaque terrain and before the plant draws.
The geometry viewer uses this path for its static ridge. The terrain must
be a continuous rectangular grid. A changed patch, moving ground, failed
shape admission, reflection, wireframe or unsupported camera disables this test.

The eye must be inside the grid. The renderer builds a skyline from grid
rows and columns in both directions along X and Z. Overlapping sectors
cover diagonal views. To reject a plant, closer terrain must hide its full
width and height across every angular bin it touches, with a depth margin.
Bounds include the crown, larger coarse meshes and maximum wind sway.
A visible tip or gap through a saddle keeps the plant even if the root is
hidden. Uncertain coverage leaves the draw to the depth test.

`PlantCulling::Hierarchy` tests groups on the CPU. `PlantCulling::Gpu`
tests individual plants in [compute](renderer.md#static-plant-batches).
The geometry viewer requests GPU culling by default.
`PlantCulling::HiZ` adds [current-frame depth tests](renderer.md#plant-depth-pyramid)
against solid geometry and detailed plants. It reuses the same full bounds.
An uncovered pixel in a tested tile can keep the whole plant.
See the [viewer probes](geometry.md#plant-visibility).

## Try it

```sh
cargo run -p genos-foliage-view -- --play
cargo run -p genos-foliage-view -- --wind 0 --sweep --replay --steps 90
cargo run -p genos-foliage-view -- --wind 0 --hit 0 160 --steps 162 --screenshot
```

In the viewer, choose **Bare**, switch to **Paint** with V and drag over
the ground. Change Length and Radius, then erase a strip. Undo restores the
last drag or hit. Set Wind X to zero and use Tap to watch the trunk settle.
Fork severs a branch, Fell drops the trunk. Guides shows the bones and the
four corners of each patch. Damage and large bends turn red.

For a game scene use the [terrain editor brush](terrain.md#paint-grass-and-place-trees).
It uses the same stroke format as the viewer's Save button. The example
[meadow](../../debug/scenes/foliage-grass.json) has 18,233 roots across
88 square-metre patches. It has 352 simulation guides.

With a [project audio bank](audio.md#project-audio-banks), the interactive terrain
editor samples the nearest standing crown within 30 m.
A gust raises the rustle and a large bend can trigger a creak. The editor
uses the resident tree list and samples wind on the foliage clock. Evicting
the tile or detaching the tip removes the source. The stand-alone foliage
viewer remains silent. To check the mix, use the [grove replay](audio.md#compare-the-recordings).

## Intent and code

- [Wind](../../crates/foliage/src/lib.rs) samples an advected pair of waves
  in world metres. The base velocity, gust fraction and seed are public
  `EngineSettings` values. The same place and time give the same wind for
  trees and strands. `Contact::from_body` approximates a moving body by
  a sphere. Supply smaller spheres for wheels or limbs.
- [Tree](../../crates/foliage/src/tree.rs) grows four trunk segments and
  nine forked branches from a seed. Damped angular springs update the
  31 segments from parent to child at 120 Hz. A call accepts up to one
  second of elapsed time. A point hit targets the nearest attached capsule
  containing that point. Impulses accumulate at that link. The break
  threshold in N·s is 4,000 times the squared radius in metres.
- [Vehicle contacts](../../crates/foliage/src/tree/collision.rs) sweep an
  oriented chassis box against attached wood. Compare the first contact
  time with other obstacles, then call `Tree::resolve` with the contact
  velocity and effective mass. Apply the returned impulse at the hit point.
  Normal kinetic energy below `3,000,000 × radius² × (1 − damage)` joules
  bends the trunk and stops inward travel. Repeated pressure adds no
  damage. A stronger hit spends that energy shearing the wood and the car
  continues with the remaining speed. Tangential velocity is preserved
  at a sliding contact. This threshold is a gameplay estimate.
- Project the hit onto the segment axis to find the cut. On a broad, flat
  contact use the middle of the bumper where possible. The crown keeps
  its segment ID. The lower piece stays on the parent and gets a new ID
  with `cut_from` pointing to the original. A hit at the base can leave no
  stump. A tip hit reserves a millimetre for the falling piece.
- A [severed assembly](../../crates/foliage/src/tree/fallen.rs) keeps
  its connected descendants on one rigid body. The impact applies a
  torque, gravity pulls the wood down and the lowest endpoint supplies
  a ground contact. The same point presses on the grass even after sleep.
  A previously broken fork stays separate.
- [Grass](../../crates/foliage/src/grass.rs) records ordered discs.
  A stroke replaces the grass in its footprint. A seed and integer XZ
  patch coordinates determine root position, lean and length. Save with
  `Grass::to_json`. Load a local field with `Grass::from_json` or a moving
  field with `Grass::landscape_from_json`. The latter regenerates roots
  on resident triangles and retains the springs of surviving patches.
- [Meadow planting](../../crates/foliage/src/grass/meadow.rs) places seven
  blades around a shared crown for every two solitary blades. A continuous
  pattern in world coordinates mixes fine, arching fescue, broader ryegrass
  and stiffer wild oats with hanging seed heads. Fescue favours the low end
  of the brush length range and oats the high end. The brush chooses the
  mixture automatically. Existing strokes keep their footprints and seeds,
  but regenerate with the new root positions and heights.
- [Batch](../../crates/foliage/src/strand.rs) owns four critically damped
  guides for local physics. Each responds to relative air velocity, contact
  pressure and slip. The simulation exposes these offsets to callers.
  Individual contact offsets do not deform the instanced mesh.
- [GrassDraw](../../crates/render/src/foliage/grass.rs) shares one mesh
  per tuft variant. Each placement supplies a terrain root, height and
  yaw. The same plant wind moves standalone and landscape grass. Nanite
  and conventional instancing consume the same source geometry.

## Grass mesh standard

Build one reusable mesh from a **group of blades**. It may include several
root points. Fan leaves out from the roots and vary their height and lean.
The built-in [tuft](../../crates/render/src/foliage/grass.rs) uses sixteen
crowns of seven blades for nearby short grass and six crowns for other forms. Choose the grouping that suits
the species. Keep the base at ground level and instance the whole mesh.
Check that adjacent groups overlap at walking height, with smaller leaves
visible between them.

Under short grass, [turf.glsl](../../crates/render/shaders/turf.glsl) adds
grainy soil, moss patches and dry stems. Both the Nanite and conventional
paths use the meadow colour once those details become too small to resolve.
The painted area and the last eraser govern the ground
cover as well as placement. Check the transition at grazing angles and
with the camera looking down.

A brush stroke can include a weighted `mix`, for example
`[{"mesh":"grass:0","weight":3},{"mesh":"grass:2","weight":1}]`.
Each weight is a positive integer. Genos keeps the selection stable at
each root as tiles stream. Omit the list to use the default variants.

For ferns and other understory plants, add `"ground":"litter"` to the
stroke alongside `mix`. This selects leaf litter beneath the whole brush.
Omit `ground` for the usual grass material. The newest stroke determines
the ground material at each point. A zero-density eraser clears both the
plants and the ground layer.

To keep the painted ground under buildings, paths and fences while blocking
plant growth, include object footprints in the top-level paint document.

```json
{
  "exclusions": [
    {"polygon": [[5,2],[5,12],[6,12],[6,2]], "clearance": 1, "source": "garden wall"}
  ],
  "strokes": []
}
```

Each simple polygon takes 3 to 256 world XZ corners in metres. Omit the
closing duplicate. A generator can use the optional `source` to replace
its footprints after moving objects. Exclusions apply across all strokes,
including later repaints. Save and reload preserve them. The foliage
viewer's stats report the count under `exclusions`.

Grass clumps reserve their maximum wind radius and ground details reserve
their height. A painted disc whose sampled roots all fail that radius still
keeps one shortest-length clump at the centre when the centre can hold it. Shrubs reserve one plant height and trees half their height
for crown spread. Optional nonnegative `clearance` adds metres to both
woody radii, defaulting to zero. Increase this margin for unusually broad
or leaning plants. The distant canopy uses the same rule at its sampling
points. Ground colour and hand-placed objects remain unchanged. To check
repainting, streaming placement and persistence run
`cargo test -p genos-foliage --test grass_exclusions`.

Density controls how much of each tile's placement budget is used.
Zero erases. Density reaches the full budget at 110 for brush heights
below 0.35 m and 225 otherwise. Above those values, the placement count
stays capped. On solid short lawn, expect about 18 clumps per square metre
through 24 m, falling to about two at 44 m. A taller terrain template
also gets this near-camera infill for `grass:` entries when the maximum
brush height times the maximum mesh scale is below 0.35 m. Infill uses
the same terrain coverage and mesh weights as the original stroke.

Choose **Dense grass 1–8** (`grass:dense:0` through `grass:dense:7`)
to keep the 112-blade near mesh and infill when the brush or bundle grows
above 0.35 m. The ordinary **Grass bundle** entries (`grass:0` through
`grass:7`) retain automatic selection. Both use the same distant meshes.
To check the difference, preview a 0.55 m brush at walking height and run
`cargo test -p genos-foliage --test terrain_templates dense_grass`.

Check the grouped mesh and the local density separately.

```sh
cargo test -p genos-render --lib tuft_groups
cargo test -p genos-foliage short_lawns_feather
cargo test -p genos-foliage --test grass_mix
```

## Link terrain and plants

Define named terrain types in the brush history. Each one pairs a ground
surface with its plant choices. A group template gives those terrains
relative area weights and patch sizes. A stroke places the group by name.
The same terrain can belong to several groups.

Set both `grass_density` and `plant_density` on a terrain to control
two independent sets of placements. Each value ranges from 0 to 1.
For example, 0.1 and 1 give sparse grass and full shrub and tree density.
The stroke density scales both sets. Each set uses its own relative mesh
weights. Built-in `grass:` meshes use the first set. All other plant meshes
use the second. Rigid detail has its own density.

Files without the pair use `coverage` and one shared mix. Flora Studio
shows the share of coverage for each type. The first density or mix edit
separates their placements, so roots can move once. Later density edits
keep the other type in place. Inspect the saved values with
`foliage_stats` and `dump` enabled. Run
`cargo test -p genos-foliage --test terrain_templates independent_densities`
to check roots and canopy after reload.

```json
{
  "terrains": {
    "Clearing": {"ground": "dirt", "coverage": 0},
    "Grove": {
      "ground": "litter",
      "coverage": 0.8,
      "mix": [
        {"mesh": "tree.glb", "weight": 5, "scale": [12, 16]},
        {"mesh": "fern.glb", "weight": 4, "scale": [0.5, 1]},
        {"mesh": "fern.glb", "weight": 1, "scale": [1.4, 2]}
      ]
    }
  },
  "templates": {
    "Forest edge": [
      {"terrain": "Clearing", "weight": 3, "clump": [3, 8]},
      {"terrain": "Grove", "weight": 7, "clump": [6, 16]}
    ]
  },
  "strokes": [
    {"template": "Forest edge", "center": [0, 0], "radius": 60,
     "length": [0.8, 1], "width": 0.03, "density": 180, "seed": 9}
  ]
}
```

Use scene mesh paths and register interactive trees in the scene flora
catalogue. Trees use a separate seven-metre grid. Their weight controls
selection at tree candidates, so a high weight still leaves room for ferns.

* Choose `grass`, `litter`, `dirt` or a named material. Coverage retains a fraction of candidate
  plants from 0 to 1 and defaults to 1. Set it to 0 for bare ground.
  An omitted mix otherwise uses the built-in grass.
* Give each group 1 to 16 distinct terrains with positive integer weights.
  The example targets 30% dirt over a large area. A small stamp can fall
  entirely inside one patch.
* Give each terrain two ascending clump scales in metres, from 1 to 10000.
  The larger scale shapes broad stands and the smaller one breaks up their
  edges. Equal values use one scale. Connected patches can merge, and a
  zone boundary can cut a patch short.
* Use a disc or polygon with a `template` in place of `mix` and `ground`.
  The optional stroke multiplier `patch_scale` ranges from 0.1 to 10.
  For matching patches across neighbouring zones, use the same seed and scale.
  Change the seed to vary placement. The latest stroke wins even on bare soil.

Open a terrain in **Flora Studio** and select **Material** to browse or
create a surface. A custom material uses two sRGB colours and a grain
scale in metres (0.05–100). The shader samples three scales of world-space
noise and filters out grain smaller than a pixel. The scene paint file
stores the palette alongside the terrains. A material can serve many
terrains with different planting and edge rules.

```json
{
  "materials": {
    "Clay": {"low": [92, 52, 36], "high": [180, 111, 78], "scale": 1.4}
  },
  "terrains": {
    "Red bank": {"ground": "Clay", "coverage": 0},
    "Meadow": {"ground": "grass"}
  },
  "templates": {
    "Riverbank": [
      {"terrain": "Red bank", "weight": 20, "clump": [3, 8], "variance": 0.5, "region": 100},
      {"terrain": "Meadow", "weight": 80, "clump": [5, 15]}
    ]
  },
  "strokes": []
}
```

**Weight range** sets the maximum relative change in a row’s weight.
The file stores it as `variance` from 0 to 1. Zero preserves fixed weights.
In this example the bank weight ranges from 10 to 30. Divide by the sum
of local weights to get the target share. A small patch can differ from
that target. A 100% decrease leaves a minimum of 0.1% of the base weight.

**Region** sets the spacing of the smooth noise field in metres (1–100000,
default 100). Choose a size several times the largest clump. The stroke’s
patch scale affects both lengths. The seed and terrain name determine the
bias, so adjoining stamps can share it. Use **Region map** to compare
local targets around the preview origin. Zoom with **+** and **−**.
The colour ramp spans the sampled minimum and maximum for the selected
terrain. The gold square marks the centre.

A terrain can define its own side of the boundary between clumps.
For example, add these fields to a terrain to keep a hard edge except
where it meets a terrain named `Soil`.

```json
{
  "ground": "grass",
  "edge": {"blend": 0},
  "edges": {"Soil": {"blend": 0.56, "pattern": "dirty"}}
}
```

Each rule sets a relative blend width from 0 to 1. The default is 0.18
with a `smooth` falloff. Use `broken` for an irregular margin or `dirty`
to mix soil into the boundary. To keep the entire boundary sharp, set
both directions to zero. These three patterns affect the surface between
the two closest scores and leave the planting intact.

Use `"pattern": "patches"` on both terrains to vary coverage across a
boundary. Each point gets one material and its matching plants and debris.
The **Patch width** control uses the same `blend` field. A larger value
lets neighbouring terrain extend farther into the source terrain.
The source is the terrain with the lowest score before the patch mask.
Every neighbour within its permitted width can compete for a point.
World-space noise at 36, 10.5 and 3.5 cm breaks the boundary into groups.
Its influence falls to zero at the limit of the width.
Later strokes still take priority over earlier strokes.

Where litter meets dirt, both share a soil bed. The shader darkens the
soil under accumulated litter. It samples the placement probability at
each leaf centre across ten overlapping layers. Sparse leaves can land
on open soil and bare pockets can show through dense litter. Patch width
controls how far this scatter reaches. Each leaf keeps its own colour.

The [sampler](../../crates/foliage/src/grass/terrain.rs) evaluates a smooth
field per terrain name and seed at world XZ. Each field produces a score
inversely proportional to its weight. The [shader](../../crates/render/shaders/grass_mask.glsl)
uses the same scores and patch mask for the ground and distant canopy. No per-tile random state or generated plant list is saved.

Run `cargo test -p genos-foliage --test terrain_templates` to check proportions,
patch continuity, tree and fern placement, overrides and reload.
Run `cargo test -p genos-render --test gate_presented terrain_templates -- --nocapture`
to compare the rendered ground with the placement sampler. The close view
also checks for exposed soil inside litter and dark cover inside dirt.
A correct planting mask alone can still leave a hard seam.

Painted terrain samples grade-adjusted heights every 4 m. Each sample
sends runoff downhill to its lower neighbours in proportion to grade.
Flow diminishes by 9% per step. After 20 steps, incoming flow and local
slope control damp colour and decay. The response fades between 42 and
72 m from the eye. The grid follows the viewer in 64 m steps and refreshes
after nearby height edits. This models likely damp ground under steady
rain. It does not track weather, standing water or drains in meshes.

### Paint a rock formation

Use one plant terrain in the template. Put a `formation` object on the
terrain to supply defaults. One example is
`{"diameter":5,"gap":0.32,"exposure":0.39,"clumping":0.88,"slope":0.83}`.
The source meshes should stand 1.9 m above their local origin at unit
scale with extra depth below it. Set the palette scale range so the
average footprint matches `diameter` in metres. A solid mesh needs the
same closed collision geometry as any surveyed plant.

In Flora, select a zone to change **Site density**, **Gap**, **Exposed**,
**Clumping** or **Slope**. The zone stores its own values. Gap adds 0–4 m
to the 0.64 diameter pitch. Exposure is 5–100% of crown height with up
to eight percentage points of variation. Clumping correlates size and
density and splits some anchors into related fragments. With full slope
influence a rise of 0.8 m per metre fills eligible sites at any positive
base density. A zero density still disables the zone.

The editor regenerates the rock sites on a zone edit. Within the old
outline it uses the surveyed surface to avoid the old rock collision.
Use explicit exclusions there for other obstacles. The saved sites drive
both server collision and rigid rendering. The renderer keeps rock batches
fixed in wind and samples metre-scale mineral colour, grain and normal
variation until a pixel covers 15 cm of the surface. The footprint follows magnification through a scope. A separate ground stroke supplies grass or scree.

Compare the same draft at different slopes with
`genos-foliage-view --load-paint FILE --rock-grade 0.8 --rock-zone JSON`.
Use a draft without `plants` and a template from the file. The grade is
rise per unit along Z. The output gives the grade, site count, seed and
settings. Add `--dump` to include positions. Compare against grade zero
using an unoccupied area. Counts include fragments and exclude masked sites.

### Edit surveyed plant layers

Choose **Modes → Flora** and click terrain to list overlapping layers. Select a row for
the local boundary or use **Studio** beside it to tune the shared template.
**Edit plant palette** previews the mix on 25 sample sites. Density and scale
apply to the original sites when you save. A plant layer leaves the ground
and the grass under it intact.

Drag a boundary or the **Site density** slider to preview plants and shadows
in the scene. Click the track to jump to a value between 1% and 100%.
Scroll over the slider for one percentage point per step or hold Ctrl for ten. **Cancel** restores the original bed. **Apply** keeps the
preview and updates collision and sight lines.

**+ New with this group** starts a separate bed. In **Modes →
Flora Studio**, select the group and choose **Place group** or **Save &
place**. The preview starts at the third corner. Finish the outline and
choose **Create zone**. Use **Save
scene** to persist the sites.

Each new placed zone gets its own random root seed in the stroke's `seed`
field. The template keeps no placement seed. One brush drag shares a seed
across its stamps. Reopening the scene preserves each seed and saved site.
The root drives three bands of world-space density noise, candidate positions,
orientation, mesh choice and scale for new plant sites. Mesh width and scale set the
spacing. The widest low branches set the clearance. The editor tests the
opening terrain floor, water, grades, decks, collisions, trunks and the
saved exclusion polygons. Only loaded ground can receive new sites.
`plant_templates` records which groups use plant sites even after their
last zone is deleted. Older histories infer that from existing zones.

Add a `plants` array to a template stroke for authored planting. Each site
stores `[x, y, z, yaw, mesh_roll, scale_roll]` in world metres, radians and
unit intervals. Positive yaw turns X towards Z. The first roll chooses a GLB
by weight. The second interpolates the scale range as a multiplier of its
native dimensions. Stroke density is a percentage of the sites inside the
boundary, multiplied by the terrain's plant density. Clipping the boundary
retains hidden sites for later edits. For textured brushes the renderer
samples embedded base colour at the vertices.

Use `Grass::planted_instances` in the live scene or `grass::planted_instances`
on a saved history. Both feed `grass::planted_models` for game queries.
Run `cargo test --locked -p genos-foliage --test plant_layers` and
`cargo test --locked -p genos-editor --lib grass_brush` to check the workflow.

### Debris around planted roots

**Flora Studio → Litter** edits library defaults for the entire paint
history. Each configured category has a chance per placement, an inclusive
piece count and a radial range in metres. A zero chance disables the
category. Supply the weighted rigid mesh palette in the project's paint
file. An example follows.

```json
"litter": {
  "trees": {
    "sources": ["fig.glb"], "ratio": 0.9,
    "count": [12, 36], "radius": [0.2, 5],
    "mix": [{"mesh": "leaf.glb", "weight": 4, "scale": [0.03, 0.06]},
            {"mesh": "twig.glb", "weight": 1, "scale": [0.04, 0.09]}]
  }
}
```

Use the same fields for `grass`, `shrubs` and `rocks`. Count limits are
1–64 and radius limits are 0–8 m. Optional `sources` lists assign model IDs
to categories without changing physics. Formation rocks, tree rigs and
built-in grass have implicit categories. Other models default to shrubs.
A project without these rules keeps its existing terrain detail.

The placement seed and root coordinates determine the roll. The same
root retains its pieces across tile refreshes. Exclusions, erasers and
later paint mask pieces. Each nearby 16 m source tile can contribute up to
4096 pieces from 8192 roots. Rigid detail retires at 20 m. The terrain
renderer samples the broader influence of surveyed roots on a 3 m grid.
Overlapping crowns accumulate humus and rocks add mineral colour. The
grid approximates boundaries. Use an exclusion and a surface overlay for
a narrow worn path.

The renderer groups these samples into 9 m tiles with a shared border.
Each tile stores a hash bucket and a link to the next tile in its chain.
Both raster paths compare the full tile coordinates before interpolation.
The main Nanite view shares the paint data with the world. Each frame
slot reuses its upload until paint or runoff replaces that data.
Compare `RENDER_US palettes` across a stationary view and a fresh paint stroke.

Run `cargo test -p genos-foliage --test litter_scatter` for placement,
masking and replay. In Studio compare a zero chance with full chance,
save the library and reopen the same preview seed.

### Rigid ground detail

For small rigid objects such as gravel, add an optional `detail` field to
the terrain. This example scatters an average of four stones per square
metre, even where plant coverage is zero.

```json
"detail": {
  "density": 4,
  "mix": [{"mesh": "gravel.glb", "weight": 1, "scale": [0.02, 0.06]}]
}
```

Set `density` from 0 to 16. Supply at least one mesh with a positive integer
weight. Each `scale` pair sets the final height range in metres (default
one metre). Plant length, coverage and mesh weights do not affect the stones.
By default only the winning terrain supplies detail. Later paint masks
still apply. Set `spread` in metres (0–20, default 0) inside `detail` to let
a bank scatter stones into the rest of its stamp. Each candidate samples a
random direction and distance up to that radius. As less of the bank falls
within reach, fewer candidates pick a stone. A spreading terrain keeps
its own detail. Elsewhere the first successful source in template order
supplies the mix and density.

Set `grass_scale` (0.01–1, default 1) on a spreading source to shorten
nearby built-in short grass. A tuft uses that scale if any of three
samples reaches the source. Plant roots, shrubs and the underlying terrain
stay in place. Check the margin with `cargo test -p genos-foliage --test terrain_templates detail_spreads`.

Detail thins from
10 to 20 metres from the camera. Inspect `Grass::terrain_definition` for
the saved values, `Grass::detail_meshes` for the assets in use and
`Grass::details` for visible placements. Run
`cargo test -p genos-foliage --test terrain_templates detail` to check
density, masks, height and repeatability.

## Flight over a painted landscape

When a grid moves, new and dirty patches query a [spatial index](../../crates/foliage/src/grass/index.rs)
of brush centres. Five grid spacings bound the search by brush radius.
Patches include tuft spread and replay overlapping discs in paint order. A brush centred outside the
window can still add or erase grass inside it. Run
`cargo test -p genos-foliage --test landscape` to check both operations.

```sh
cargo run --release -p genos-foliage-view -- --flight --play --steps 120 --screenshot
```

The route descends from 2,300 m to 1.7 m while crossing 16.26 km of a
16 × 16 km hilly test field. Inspect `genos-debug/foliage/flight-0.png`
through `flight-8.png` and compare the `tiers` in `flight.json`. With 120
ticks per leg this renders 961 frames. Omit `--play` to draw just the nine
captures. Omit both window options to exercise selection, simulation and
draw preparation headlessly. The fixture supplies its own terrain samples.
The survey tile test below exercises the scene loader separately.

For a waist-high field, use the following flight. At 35 m in `flight-4.png`,
look across the valley. Clumps should thin on the opposite slope and still
break up the left and right ridgelines. Compare the hill behind the seed
heads in `flight-8.png` with the view from 4 m in `flight-7.png`.

```sh
cargo run --release -p genos-foliage-view -- --flight --steps 16 --screenshot --wind 3 \
  --stroke '{"center":[0,0],"radius":12000,"density":225,"length":[0.75,1.25],"width":0.025,"seed":733}'
```

[Landscape grass](../../crates/foliage/src/grass/clumps.rs) uses three
main sets of fixed world tiles and an extra layer for short lawns. On a move across a 16 m boundary, Genos keeps
overlapping tiles and fills the new ones. Editing paint or terrain refreshes
the affected tiles. An unchanged placement revision skips rebinding.
The camera position updates on a 2 m grid in all three axes. Each bundle
has a fixed world position and its own entry and exit distances. The
overlapping ranges thin gradually with distance and altitude. A square
tile boundary must never cut through visible grass.

| Tile side | Maximum bundles per tile | Enters | Thins to zero |
| --- | ---: | ---: | ---: |
| 4 m lawn infill | 256 | Close up | 24–44 m |
| 16 m near | 512 | Close up | 45–144 m |
| 64 m middle | 384 | 52–128 m | 176–640 m |
| 256 m distant | 128 | 260–560 m | 640–2,048 m for bundles under 0.35 m high, otherwise 640–4,096 m |

Each main band has eight shared meshes. Short grass has eight additional
near meshes shared with the infill. The farthest placements can be smaller
than a pixel. Ground colour carries the field beyond the visible geometry.
Run `cargo test -p genos-foliage --test grass_flight -- --nocapture` to
check counts and repeatability across altitude changes.

### What Nanite can simplify

A short-grass tuft keeps all 16 crowns. Below 26 pixels of projected
height Nanite merges seven blades per crown into three wider blades.
Below 10 pixels it draws one per crown. The same tuft then costs
112, 48 or 16 triangles. The outer grass rings still thin by distance.

Painted shrubs keep their original roots from the 16 m and 4 m grids.
The [shrub cache](../../crates/foliage/src/grass/clumps/shrubs.rs) stores
them for the lifetime of the paint, including roots on unloaded ground.
A terrain update projects those roots onto the new height samples. Brush
edits mask earlier roots. Large shrub zones cost memory in proportion to
their planted area.

At 1×, shrubs use their original mesh through the first kilometre. At
1, 2 and 4 km the renderer targets 70%, 30% and 10% of the original
triangle count. A 4× scope moves the same thresholds to 4, 8 and 16 km.
Viewport resolution alone cannot turn nearby shrubs into coarse shapes.

The [reducer](../../crates/render/src/foliage/nanite_foliage/reduced.rs)
collapses edges of the source mesh and caches each level per species.
It stops early to keep the final triangle of separate leaves and at least
80% of the summed triangle area projected along each axis. Overlapping
leaves contribute separately, so check actual concealment in the rendered
view too. Collision and projectile rules stay unchanged.

Run `cargo test -p genos-render --lib zoom_changes_triangle_cost` to
verify counts at the thresholds and with an 8× scope. Check the same
road at ground level for rounded shapes on the verge.

### Tree detail and branch visibility

Beyond 48 m of view depth, trees with at least 12 clusters can use two
intermediate meshes. The renderer projects the extent at its nearest edge.
The switch to medium falls between 180 and 220 pixels. The next switch
falls between 60 and 76 pixels. Each root sets stable thresholds within
these ranges. Magnification brings finer meshes back. Orthographic views
and views that also draw a mirror keep the full tree.

The reducer targets 60% and 30% of the original triangle count. It stops
early to keep at least 94% of the summed projected area along each axis.
It preserves leaf boundaries, stem colour, hard edges and the original
wind and sky coordinates. Up to two background jobs build levels on
demand. The renderer installs one completed level per frame. It draws
the full mesh while waiting.

The [branch hierarchy](../../crates/render/src/nanite_world/branches.rs)
groups the clusters of a dense tree by position. Each branch holds up
to 16 clusters and shares the root's transform and wind. These spatial
groups can span more than one botanical fork. This works on imported
trees without a skeleton. In the second visibility pass, one lane in
eight tests the branch against the current frame's depth pyramid. Only
clusters in that branch on that instance can share a rejection. Mixed
groups and uncertain visibility still get individual checks.

[Plant submission](../../crates/render/src/nanite_world.rs) stores an
[80-byte transform](../../crates/render/src/nanite_vis.rs) per triangle
placement. It [packs repeated slices](../../crates/render/src/nanite_world/candidates.rs)
in blocks of 32 candidates, with literal pairs at boundaries. Fewer than
eight placements share a single slice for the whole tree. Larger batches
repeat each branch across the placements.

Run the editor with `--performance-profile` and check `NANITE_MS`.
`plant_cand` counts cluster candidates on the plant path, including rigid
ground detail. `branches` counts instanced groups. `plant_full`, `plant_mid`
and `plant_far` count tree placements using triangles at each level.
`vox_cnt` counts voxel bricks. `cand_bytes` measures the packed stream for
all geometry. Splitting runs can increase its size even as `cand` falls.

If distant crowns disappear from the counters when looking toward +Z,
check that submission uses the current camera basis. A default -Z view
once sent all those trees through the full mesh path. Run
`cargo test -p genos-render --lib crown_detail_tracks_the_first_frame`
to check both directions and a near approach. Run
`cargo test -p genos-render --lib streaming_both_levels` to check that
each fork keeps its own mesh when zooming.

### How painted vegetation reaches the horizon

[Nanite plant submission](../../crates/render/src/nanite_world/plants.rs)
uses the current viewport, lens and scope magnification. Both views share
the finer detail while scoped. The editor also sets `World::vegetation_focal_px`
for grass streaming. Beyond the 48 m near region, multi-cluster trees switch
to a billboard between 7 and 12 pixels of projected extent. Each root sets
its threshold so a row of trees changes gradually. Shrubs switch at 16 pixels.
The cheapest available mesh remains visible until the atlas arrives.
Grass bundles and single-cluster crowns keep
their triangles. The distant grass fans retire between 0.02 and 0.14 pixels
of projected blade height. Terrain shading preserves the painted ground.

Before software rasterization, the cluster culler skips plants whose
projected bounds miss every pixel centre. It expands each sphere for
the current wind palette, world curvature and subpixel rounding. The
wind bound uses the greatest rotation change and displacement of a
point halfway up the local stem across the palette. Settled plants use
zero displacement. The culler uses the current view projection and
raster dimensions so zooming can recover a sample. Near-plane and
hardware draws retain their existing paths.

When the camera moves, the terrain runtime keeps overlapping grass tiles.
It splits large batches of new tiles across up to four threads and waits
for them before drawing. The order of the tiles and their seeds stay fixed.
Long paint outlines use horizontal strips to limit the edges tested at each
root. Exclusions use the same index.

The [canopy index](../../crates/foliage/src/grass/canopy.rs) stores species
weights and heights for each woody brush and indexes occupied 4 km squares.
Each view subdivides those squares by projected width down to 16 m. The
terrain runtime uses aggregate patches only for trees beyond 1,024 m. Each leaf
samples the latest paint at nine points. Erasure and polygon boundaries
apply at each sample. A narrow strip can fall between samples, and a crown
can extend past a boundary. Keep clearances in the paint around paved areas.

During movement, a [worker](../../crates/scene-program/src/terrain/foliage/canopy.rs)
reuses samples from squares shared with the previous view. It processes one
view at a time. The editor keeps the last complete canopy while it waits,
so distant crowns can lag behind a fast camera. Painting or restoring the
field discards pending work and refreshes the canopy immediately.
Run `cargo test -p genos-scene-program --lib movement_matches_fresh_paint`
to compare the streamed patches with a fresh selection.

Each leaf supplies up to four [shared crown instances](../../crates/render/src/foliage/canopy.rs)
per layer on resident terrain. Their proportions come from patch width and
painted height. They use a generic silhouette and palette. The renderer
phases them out between 0.22 and 1.08 pixels of height. Terrain carries
the remaining coverage through the visible horizon, subject to fog.
The renderer uses the same paint records for both terrain shading paths.
No new scene files or network state are required. Nearby trees retain
their placement keys, physics and damage state across render changes.

Use `foliage_stats.canopy_patches` for the number of selected patches before
height sampling and pixel rejection. Run
`cargo test -p genos-foliage --test grass_canopy -- --nocapture` to check
zoom, mixed zones, erasure and the 32 km forest case. Run
`cargo test -p genos-scene-program --lib painted_grove` to check the flight
into a grove, the return to the distant view and undo.

The [simulation grids](../../crates/foliage/src/grass/landscape.rs)
track distance in three dimensions. The 1 m and 4 m grids update local
guides. Terrain scenes use `Grass::terrain` and `Grass::terrain_from_json`
to skip the seven coarser CPU grids. `Grass::landscape` retains the
additional grids for flight diagnostics.
The renderer borrows grass placements with `Grass::visible_clumps`.
`Grass::clumps_for_view` returns owned copies in the same order.

During travel a [grass worker](../../crates/scene-program/src/terrain/foliage/prefetch.rs)
uses the last camera displacement to prepare one frame ahead. It shares
resident heights and immutable roots with the live scene. It computes the
new clumps, guide patches and visible mesh groups in paint order. It also
builds spatial indexes for meshes already in the scene. New meshes still
register on the frame thread.
The frame accepts a result only when the actual camera selects the same
clump cell, guide grids and focal length. Existing guides keep their current
wind and contact motion. The renderer installs the placements in the
original order.

A missed prediction, late worker or teleport uses the actual view on the
frame thread. A change to ground samples or support geometry discards
the prediction and replaces the shared height data. Paint and palette
edits also replace the worker. The previous frame's vegetation never substitutes
for a missing prediction. Fast turns and changing speed can therefore
still cost a full update.

Compare `EDITOR_US stream` on the same camera path with
[`--performance-profile`](editor/README.md#measure-the-renderer-during-a-capture).
Check `grass_prefetch_hits` and `grass_prefetch_misses` in `foliage_stats`
for accepted and missed predictions. Run
`cargo test -p genos-scene-program --lib grass_prefetch` to check wind
during a prediction, a camera jump and an edit before delivery.
Run `cargo test -p genos-foliage --lib parallel_travel` to compare placement
and guide order with serial travel. Run
`cargo test -p genos-render --lib clumps_reuse_geometry` to compare the
packed placements after a camera move and a wind change.

The [ground cover](../../crates/render/shaders/grass_cover.glsl)
continues to the visible terrain horizon. Density, blade area and the
most recent brush at that point determine coverage, including erased
regions. Altitude alone never removes paint on the active terrain floor.

## Game use

Open a terrain scene with `terrain-grass`, `terrain-tree` and `terrain-wind`.
The [terrain record](terrain.md#paint-grass-and-place-trees) gives a complete
example, the `scene.foliage_*` commands and the `LiveScene` calls.

For hair, fur or fibres construct a `strand::Batch` with four corners in
00, 10, 01, 11 order, a rest direction, a guide length and a list of
`Root` values. Supply a position, direction, width, length and patch UV for
each root. Use `genos_render::foliage::StrandDraw::new` once. Call
`Batch::translate` with the patch displacement, `Batch::step` with the
time and contacts, then `StrandDraw::sync` to send the four guide offsets.
Each patch can have its own orientation. Attachment to deforming character
skin, rotational following and strand self-collision remain future work.

## Viewer arguments

| Argument | Effect |
| --- | --- |
| `--catalogue` | Export the [model catalogue](flora-inventory.md#how-the-engine-stores-a-model), base inputs, revisions, current evidence, profiles, weights and heights as JSON and exit. |
| `--biome ID` | Register 10,000 sites headlessly and report [instance counts and vertex bytes](flora-generation.md#choose-plants-by-biome). Unknown IDs fail. |
| `--flight` | Fly the [survey route](#flight-over-a-painted-landscape). Use `--steps` for ticks per leg from 1 to 100,000. Default 16, or 600 with `--play`. Accepts paint, wind, dump and output options. |
| `--scene meadow` or `--scene bare` | Start painted or empty. Meadow is the default. |
| `--view tree`, `--view grass`, `--view paint` | Start at the tree, near the blades or overhead. |
| `--load-paint FILE` | Replace the opening brush history with this JSON file. |
| `--stroke JSON` | Apply one [stroke](terrain.md#paint-grass-and-place-trees). Repeat in order. Zero density erases. |
| `--wind MPS`, `--gust FRACTION` | Set X velocity from −100 to 100 m/s and gust from 0 to 1. |
| `--hit JOINT NS` | Strike the middle of a connected segment along X. Repeat for cumulative damage. |
| `--sweep` | Move a 40 kg sphere across the field for three seconds. |
| `--steps N` | Run N ticks at 60 Hz. Default 90, continuous in play. |
| `--replay` | Compare all segment poses, damage and guide offsets on two runs after every tick. |
| `--dump` | Include the paint, segments, patch guides and species counts in the JSON report. |
| `--play` | Open the window. Use 1 and 2 for scenes, P for pause, V for view, R for reset and H for the panel. Loop repeats five seconds. |
| `--mcp-port PORT` | Serve MCP during play. The default 0 chooses a free port. Read the URL on stderr. |
| `--guides` | Draw bone and guide lines on screen or in the saved picture. |
| `--screenshot` | Write the final frame and metrics to `foliage/field.png` and `foliage/field.json`. |
| `--save-paint` | Write `foliage/grass.json`. |
| `--out DIR` | Select the output root. The default is `./genos-debug`. |
| `-h`, `--help` | Print usage. |

## Probes and checks

Use `scene.foliage_catalogue` for the same data as `--catalogue`.
Check the recipe IDs when two species look alike. Check weights when a plant appears too often.
Run `genos-foliage-view --biome mojave-scrub` to check that 10,000 shrubs share ten meshes.

Use `scene.foliage_stats` with `{"dump":true}` to read segment endpoints,
parents, damage, point impulse and chassis energy thresholds (`break_j`),
`stump`, `cut_from`, the wind sample, patch corners and guide
offsets. `roots` counts simulation roots. Each patch reports root counts
by `species` under `fescue`, `ryegrass` and `wild_oat`. Each `tiers` row
reports `spacing_m`, patches, roots, simulated guides and a historical
`stems_per_root` estimate. For landscape placements, check
`resident_clumps` and `clump_variants` in the terrain report. The separate
`resident_details` count shows the rigid placements in range of the camera.
A spacing of zero marks the fixed field. In flight,
`cpu_follow_step_sync_p95_ms` covers grid updates, simulation and draw
preparation. It excludes rendering and image readback.
`max_bend` is a fraction of rest length. `step_us` times the last CPU step.
The viewer excludes drawing from that time. A missed hit returns an error.
Snapshot before experimenting, then restore to compare the same tick.

Run `bash scripts/ci-gate-knockout.sh` to check both the normal and
disabled grass paths. The failing assertion must name the disabled guard,
for example `(guard grass_clumps)` when the hill loses its tufts.
CI rejects a failure without that marker, even if the test exits with 101.

| Failure to check | Reproduction and evidence |
| --- | --- |
| A body between guides has no effect, or work scales with strand count | `cargo test -p genos-foliage` checks local pressure, recovery and matching offsets with 1 and 10,000 roots. It also checks isolated fork breaks, fallen wood and frame-rate changes. |
| Painting over unloaded terrain breaks the next load | The grass tests cover an over-budget stroke on absent ground and count height queries after repainting. |
| Repainting allocates duplicate meshes | `cargo test -p genos-render --lib clumps_reuse_geometry` checks sharing across edits and wind ticks. |
| Guides move in a dump while the screen stays still | `cargo test -p genos-render --test gate_presented --features knockout strand_guides -- --nocapture` reads the presented tips and roots. With `GENOS_KNOCKOUT=strand_bend` the same command must fail. |
| The field has a horizontal seam at eye height even with full ground coverage | `cargo test -p genos-render --test gate_presented --features knockout waist_high_grass -- --nocapture` looks across the blades at 1.7 m. It checks for foreground detail and limits jumps shared by nine of twelve strips to 28% of foreground contrast for brightness and 19% for texture. Set `GENOS_KNOCKOUT=grass_canopy` to disable colour matching and see the check fail. |
| The hill turns into flat colour when viewed from 4 m | `cargo test -p genos-render --features knockout --test gate_presented grass_clumps_cover -- --nocapture` uses red ground under a slope from 100 to 500 m. Stems must cover over half of each sampled band, move on the near slope and stay still at the ridge. `GENOS_KNOCKOUT=grass_clumps` leaves only one stem per distant anchor. |
| Dense grass stops in a line across the valley from 35 m | `cargo test -p genos-render --features knockout --test gate_presented grass_clumps_thin -- --nocapture` counts green pixels against red ground. From 180 to 395 m, at least six of eight bands must contain both dense and open patches. The old fade passed only three. On the slope from 600 to 2,500 m, coverage must decrease and stay above 10% on the upper slope. With `GENOS_KNOCKOUT=grass_clumps` the check must fail. |
| Streaming shifts roots or fills erased patches | `cargo test -p genos-foliage visible_grass_keeps` checks all three ranges, tile crossings and erasure. |
| Grass vanishes on a climb or turns to soil | `cargo test -p genos-render --features knockout --test gate_presented grass_ -- --nocapture` counts tuft pixels through the fade and tests paint, erase and repaint at 2.3 km. It checks that coverage stays above 99% on descent through the grid boundaries to 4 m. Set `GENOS_KNOCKOUT=grass_lod` or `grass_cover` to see the matching check fail. |
| Climbing within one loaded tile leaves physics running | `cargo test --release -p genos-scene-program terrain_foliage` descends and climbs within a 16,384 m survey tile, comparing resident guides and uploaded palettes. |
| A car tunnels through wood or breaks a trunk at a joint | `cargo test -p genos-editor --bin genos-editor terrain_foliage` checks a 10 m/s impact at 10, 30, 60 and 120 frames/s, stump height, stopping, reversing, sliding, wall order and two trunks within one step at 34 m/s. |

## Limits and decisions

The standalone viewer reserves at most 100,000 painted roots. It limits
brush radius to 128 m and work per stroke to four million candidates.
Terrain and flight store the brush history for the whole field. Missing
height samples suppress placements. Cover follows painted terrain in the
distance. Each clump samples its root height once. Blade tips can extend
past the paint boundary and outer blades can sit above or below the
terrain on steep slopes. Geometry storage scales with the number of
variants and instance data scales with the resident placements.
The grass shares the scene's draw and shape budgets. A tree has its own mesh.
Standing tree batches and streamed canopy models share a triangle tree per
model. Every placement can block sunlight and lamp rays, even outside
the view or when the player sees a billboard. The 2,048-plant preview
limit only applies to extra preview plants. Ordinary grass blades have
no individual shadow mesh.

Wind leaves the shadow geometry at rest. Cutting a tree keeps a fixed
stump and gives each detached joint its current transform. These surfaces
can block rays and return colour at beam hits. They have no separate GI
reflector grid. Run `cargo test -p genos-render --lib tree_shadows` to check
branch gaps, streaming, cuts and removal. Run
`cargo test -p genos-render --test gate_presented replanting_standing_trees`
to check the first picture after placing, moving, clearing and restoring
a tree under the sun, a flashlight and a headlight.

Terrain changes reproject paint on the frame thread. A fallen assembly
rests on a horizontal plane at the tree base. The [editor car](editor/README.md#vehicle-contacts)
uses two-way contact with standing wood. Cut stumps and fallen assemblies
do not block vehicles. A plain sphere `Contact` only drives vegetation. The [world plan](world/plan.md) still covers
biome scatter, masks, tree impostors and large-world streaming.

## Networking

The following contract is planned. The current implementation runs locally.

- Replicated state includes wind velocity, gust, seed and tree breaks with the segment ID, cut fraction, impulse and tick. Terrain paint and tree placements are scene content.
- Authority belongs to the server for wind, breaks and vehicle impulses.
- Clients interpolate the vehicle and replay confirmed breaks. Prediction and rollback exclude cosmetic guide and branch motion.
- Determinism relies on seeded placement and explicit time. Each camera selects local grass detail. Network peers need no bitwise pose agreement.
- A headless server can step tree contacts without a renderer and omit grass. The debug viewer can also replay both systems without a window.
