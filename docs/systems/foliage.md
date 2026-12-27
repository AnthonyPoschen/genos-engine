# Foliage and wind

## Goal

Paint grass on the same triangles a player walks on. Let wind, moving bodies
and fallen branches bend it. Keep clumps visible on distant slopes as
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
88 square-metre patches. Its 352 guides occupy three draws when fully visible.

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
  guides. Each responds to relative air velocity, contact pressure and
  slip. Contact support extends into the patch so a small body can part
  the strands between guides. The CPU steps the guides once per patch.
  The [vertex shader](../../crates/render/shaders/strands.glsl) interpolates
  those offsets with bilinear weights and bends two half-lengths along
  their tangents. Roots stay fixed. Depth and colour use the same function.
- Near grass keeps one resident triangle per root and one extra triangle
  for the hanging spikelets of each flowering oat. Three Vulkan instances
  select successive triangles from the shared leaf, seed head or spikelet
  shape in the vertex shader. Wind and contact update only the guides.

## Flight over a painted landscape

When a grid moves, Genos first selects the brush discs that overlap its
window, including the spread of the outer tufts. Individual patches test
only those discs in their original order. A brush centred outside the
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

[Landscape grids](../../crates/foliage/src/grass/landscape.rs) measure
three-dimensional distance to the eye. The closest grid draws individual
leaves. On the coarser grids the CPU stores a terrain anchor and a local
slope. The [vertex shader](../../crates/render/shaders/grass_tuft.glsl)
grows groups of stems around shared crowns. All grids and the terrain
use the same [world-space pattern](../../crates/render/shaders/grass_palette.glsl)
to place dense stands. A dense stand keeps its finer stems as the coarser
clumps appear. Open patches thin sooner. The distance over which a tuft
fades increases from 1.85 patch widths on the near grids to 2.6–2.67
patch widths beyond 195 m. Width fades faster than height, and the last
stems approach the mean colour of the stand.

At long range, one triangle represents a group of leaves. Its silhouette
gets taller and narrower as the group takes up less of the view. Zooming
in resolves the shorter, wider shape again. This affects the drawing only.
The brush lengths, physics guides and wind range stay the same. The
distances below are upper bounds including the stagger. Patches remain
resident on both sides of the fade.

| Patch side | Maximum anchors per patch | Stems per anchor | Last possible geometry | Guides per patch |
| --- | ---: | ---: | ---: | ---: |
| 1 m | 248 | 1 | 6 m | 4 |
| 4 m | 104 | 14 | 24 m | 4 |
| 8 m | 58 | 24 | 48 m | 0 |
| 16 m | 48 | 36 | 96 m | 0 |
| 32 m | 36 | 64 | 192 m | 0 |
| 64 m | 28 | 92 | 384 m | 0 |
| 128 m | 24 | 104 | 768 m | 0 |
| 256 m | 16 | 104 | 1,536 m | 0 |
| 512 m | 16 | 80 | 3,072 m | 0 |

The last grid extends the view across valleys. Its clumps fade with both
distance and elevation difference. At 1,536 m above the ground directly
under a clump, that clump has faded out. The CPU tests the nearest patch
edge and allows for the spread of its crowns and camera movement between
grid updates. A crown extends at most 56 m from its terrain sample.

A 4 m patch simulates one sixteenth as many guides per square metre as
the finest grid. Beyond those two grids the GPU samples the same wind
waves from one shared record. Their amplitude fades from 85 m to zero at
320 m. More distant clumps keep their shape. On descent the guides start
responding to passing bodies before their blades grow into view.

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
offsets. `roots` counts resident roots before frustum culling and fades.
Each patch reports root counts by `species` under `fescue`, `ryegrass` and
`wild_oat`. One distant root represents a whole tuft.
Each `tiers` row reports `spacing_m`, patches, roots, simulated guides and
`stems_per_root`. Multiplying the last value by `roots` gives the number
of candidate stems before culling and fading.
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
| Thinly scattered grass consumes all draw slots | `cargo test -p genos-render --lib a_sparse_field` paints a 64 m radius disc at one blade per square metre. It checks that 39,366 triangles need at most 2,600,000 bytes of packed shapes. It also checks every guide and confirms hidden draws upload none. |
| Guides move in a dump while the screen stays still | `cargo test -p genos-render --test gate_presented --features knockout strand_guides -- --nocapture` reads the presented tips and roots. With `GENOS_KNOCKOUT=strand_bend` the same command must fail. |
| The field has a horizontal seam at eye height even with full ground coverage | `cargo test -p genos-render --test gate_presented --features knockout waist_high_grass -- --nocapture` looks across the blades at 1.7 m. It checks for foreground detail and limits jumps shared by nine of twelve strips to 28% of foreground contrast for brightness and 19% for texture. Set `GENOS_KNOCKOUT=grass_canopy` to disable colour matching and see the check fail. |
| The hill turns into flat colour when viewed from 4 m | `cargo test -p genos-render --features knockout --test gate_presented grass_clumps_cover -- --nocapture` uses red ground under a slope from 100 to 500 m. Stems must cover over half of each sampled band, move on the near slope and stay still at the ridge. `GENOS_KNOCKOUT=grass_clumps` leaves only one stem per distant anchor. |
| Dense grass stops in a line across the valley from 35 m | `cargo test -p genos-render --features knockout --test gate_presented grass_clumps_thin -- --nocapture` counts green pixels against red ground. From 180 to 395 m, at least six of eight bands must contain both dense and open patches. The old fade passed only three. On the slope from 600 to 2,500 m, coverage must decrease and stay above 10% on the upper slope. With `GENOS_KNOCKOUT=grass_clumps` the check must fail. |
| Distant stems increase CPU mesh or spring work | `cargo test -p genos-render --lib far_grass` checks one triangle per anchor and a single shared wind record across visible distant patches. Hiding the grass removes the upload. |
| Grass vanishes on a climb or turns to soil | `cargo test -p genos-render --features knockout --test gate_presented grass_ -- --nocapture` counts tuft pixels through the fade and tests paint, erase and repaint at 2.3 km. It checks that coverage stays above 99% on descent through the grid boundaries to 4 m. Set `GENOS_KNOCKOUT=grass_lod` or `grass_cover` to see the matching check fail. |
| Climbing within one loaded tile leaves physics running | `cargo test --release -p genos-scene-program terrain_foliage` descends and climbs within a 16,384 m survey tile, comparing resident guides and uploaded palettes. |
| A car tunnels through wood or breaks a trunk at a joint | `cargo test -p genos-editor --bin genos-editor terrain_foliage` checks a 10 m/s impact at 10, 30, 60 and 120 frames/s, stump height, stopping, reversing, sliding, wall order and two trunks within one step at 34 m/s. |

## Limits and decisions

The standalone viewer reserves at most 100,000 painted roots and groups
up to 32 patches per draw. It limits brush radius to 128 m and work per
stroke to four million candidates. Terrain and flight store the brush
history for the whole field. Each resident patch has a reusable draw slot.
Missing height samples suppress geometry. Cover still follows painted
terrain in the distance. The closest blades use exact root heights.
Distant stems follow a plane around each anchor. The brush limits the
spread of their crowns at paint and erase boundaries. On sharp ridges or
steps the local plane can diverge from the ground. Mesh memory scales
with anchors, while GPU work and overdraw scale with the stems drawn.
The grass shares the scene's draw and shape budgets. A tree has its own mesh.
Foliage receives lighting and currently contributes no traced occlusion.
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
