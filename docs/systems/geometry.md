# Geometry benchmark

## Goal

Measure what the current renderer draws as an author adds vegetation to the same sightline.
[Phase 0](virtual-geometry.md#0-establish-the-reference-and-cost) starts with one static encounter and a repeatable pan.
The player looks across a valley at a soldier between two trees.
Compare the outline at 150 m, through an 8× optic, in a native 8× view and on approach.

See [Flora generation](flora-generation.md) for a first run and the
[experiment history](geometry/flora-progress.md) for the original captures and later comparisons.

See [rigid mesh detail levels](geometry/rigid-levels.md) to check imported buildings and props during a cook.

## Game use

Run from the repository root with the soldier and M4 Git LFS assets present.
The benchmark uses the existing renderer, scene loader, foliage and native mesh path.
It needs a compositor and a Vulkan device. Recording also needs Vulkan timestamps.

```sh
cargo run --release -p genos-geometry-view -- --play --mode reference
cargo run --release -p genos-geometry-view -- --scene forest --play --mode geometry --view canopy
cargo run --release -p genos-geometry-view -- --scene instanced --play --view canopy
cargo run --release -p genos-geometry-view -- --scene nursery --play --view needles
cargo build --release -p genos-geometry-view
target/release/genos-geometry-view --scene botanical --lod screen --height 1440 --play
for mode in baseline geometry reference; do
    target/release/genos-geometry-view --mode "$mode" --height 1440 --frames 60
done
```

| Argument | Effect |
|---|---|
| `--scene ridge\|forest\|instanced\|nursery\|botanical` | Choose the original ridge (default), unique stands, low-detail instances, individual source plants or a full source forest. |
| `--mode baseline` | Keep the engine's shape budget and texture streaming defaults. This is the default for ridge, forest and instanced. |
| `--mode geometry` | Raise only the shape budget to 512 MiB for ridge or 2048 MiB for other scenes. Nursery and botanical default to this mode. Compare with baseline to find missing geometry. |
| `--mode reference` | Use the larger scene budget, zero texture dwell and a mip bias of −12. Check the reported mip before treating the image as full detail. |
| `--lod source\|screen` | Default source keeps the original geometry. Screen selects a level per plant for botanical and nursery and appends `screen/` to the mode directory. |
| `--lens native\|screen` | Use a magnified raster inside the glass (default) or the earlier screen lens. The screen lens adds a `screen-lens/` directory. |
| `--flora-quality full\|economy` | Select the finest woody meshes in nursery and botanical. Default full. Economy adds `economy/` and keeps full grass. |
| `--branch-variants single\|paired` | Use the original planting (default) or two sets of forks per tree and shrub. Paired requires screen LOD and adds `paired/`. |
| `--wind N` | Set instanced plant sway from 0 to 1. Replay defaults to 0. Play defaults to 0.2 for instanced scenes. |
| `--culling linear\|frustum\|mask\|hierarchy\|gpu\|hiz` | Select a [plant visibility test](#plant-visibility). Default GPU. Use separate output directories for comparisons. |
| `--zoom N` | Set the scope and native control to a power of two from 8 to 1024. Default 8. Above 8 each mode writes into a zoom subdirectory such as `32x/`. |
| `--cover-test` | Compare the 150 m soldier with and without foreground cover. Requires `--scene botanical --lod screen`. Uses the scope checkpoint, fixed frames and no interactive review. |
| `--density N` | Keep 0 to 100 percent of optional vegetation. Default 100. Two trees remain at zero density. |
| `--view NAME` | Record one checkpoint or start review there. The default records all checkpoints in file order. |
| `--height N` | Request a 16:9 window at 360 to 2160 pixels high. Default 720. Check the actual dimensions in the report. |
| `--frames N` | Time 1 to 10,000 frames per checkpoint. Default 60, or 3 for botanical with source geometry. In interactive review an explicit count saves `review.png` and exits. |
| `--settle N` | Override the 0 to 1,000 untimed frames before replay timing and after the scope pan. Defaults to 5 for standard views and 64 for lenses. With `--cover-test` this controls the initial texture warmup (default 320). |
| `--play` | Start interactive review. Z doubles the optic and native control zoom, wrapping to 8 after 1024. V advances, R returns to the initial checkpoint and Loop advances every 3 seconds. Select density and press Apply. Keys 1 and 2 select 0% and 100%. H hides the panel. Escape exits. |
| `--out DIR` | Replace the default `./genos-debug` root. Writes under `DIR/geometry/MODE/` for ridge or `DIR/geometry/SCENE/MODE/` for every other scene. |
| `-h`, `--help` | Print usage without loading assets or opening a window. |

Each run replaces matching `VIEW-DENSITY.png` and `all-DENSITY.json` files.
A single view writes `VIEW-DENSITY.json` and replaces the same PNG as a complete run.
Use a different output root per repetition. A cold single view has different texture history from the full sequence.

## Intent

| Checkpoint | Inspect |
|---|---|
| ridge | Count the tree groups beside the path and check gaps against the mountains. |
| scope | Inspect the same target through the production lens. The base projection remains at 1×. |
| detail | Compare the center of the lens with this separate narrow-field render at 8×. The reference has no glass or reticle. |
| canopy | Follow coverage from the valley floor to the peaks in the forest. |
| mountain, mountain-scope, mountain-detail | Compare the same treeline at 1×, through the lens and at native 8× from the same eye. The aim point is 1,115 m ahead and 140 m higher. |
| understory | Inspect shrub leaves and grass at eye level in the forest. |
| clearing | Check the outline at 24 m and the grass at the edges of the trail. |
| soldier | Check the feet, uniform and weapon silhouette at 3 m. |
| kit | Inspect the webbing, cloth and pouches. |
| rifle | Inspect the receiver, optic and grip. |

Run the same route at densities 0, 25, 50, 75 and 100.
Ridge density selects a stable prefix of each population.
The full ridge contains 58 trees and 12 grass patches. Grass root counts come from the live generator.
Keep the camera, sun and pose fixed across modes.
Compare like resolutions. A frame that omits content cannot establish the speed of the complete scene.

## Dense forest

See the [frozen 1440p measurements and images](geometry/experiments/forest-before/README.md) for the first three repetitions and the missing soldier control.

The [forest](../../debug/scenes/geometry/forest.scene) keeps the ridge encounter and adds
[conifers](../../debug/geometry/src/forest.rs) and [shrubs](../../debug/geometry/src/shrubs.rs).
At full density it has 31,079 trees including the two original detailed trees, and 17,540 shrubs.
The 7,171,298 additional triangles are fixed geometry. A pine has 154 triangles and a bush has 136.
Neither changes with zoom. Use this scene to measure coverage and submission cost.
Individual foliage art, leaf materials and motion still need separate tests.

Each stand groups 8 × 8 jittered sites into one mesh. Site spacing increases from 5 to 10 to 20 m
at world Z coordinates −240 and −800 m. Planting reaches −2,720 m with a variable treeline around 520 m elevation.
These bands stay put as the camera moves. Density changes the acceptance threshold at each seeded site.
Grass uses landscape strokes with a gap along the path. The existing grass system follows each camera cut,
uses terrain cover at distance and generates nearby blades below 510 m. Root counts vary with the eye position.

Compare the default budget to geometry mode before judging zoom detail. Run the complete route first.
Record a single checkpoint separately to detect changes caused by earlier views.

### Instanced comparison

Use `--scene instanced` with the default 64 MiB shape budget. Compare with `--scene forest --mode geometry`
so both runs include the full scene. [The first comparison](geometry/experiments/forest-instanced/README.md) includes three runs per scene.

Both forests use the same roots, heights, density thresholds, encounter trees, grass and route.
The instanced run assigns a deterministic variant and yaw per site. Repeated crowns and leaves change individual
silhouettes. The 31,077 conifers share 20 meshes and the 17,540 shrubs share 30.
The two detailed trees framing the soldier remain separate. At zero density they are the only trees.

- `plant_meshes` counts stored stand meshes or populated variants. `stored_plant_triangles` counts their stored triangles.
  Top-level `stand_triangles` counts all triangles after expanding every placement.
- `fresh_cpu_pack.plant_draws` counts accepted plant batches for one pass. In the instanced scene
  the three stand counters include only placements passing the frustum check. These counts precede depth testing.
  A fully culled batch does not count as missing.
- Compare `accounted_bytes` for shape pressure, `device_bytes` for renderer allocations and `shape_upload_bytes`
  for vertex transfers. The CPU path uploads 32 bytes per submitted plant. GPU uploads are counted below.

## Procedural comparisons

See [plant recipes](foliage.md#procedural-plants) and the
[measured cover, draw counts and scope cost](geometry/experiments/native-scope/README.md).
The benchmark keeps 12 fir, eight broadleaf, 30 shrub and six grass recipes.
`variants` includes each seed and the triangle counts at each level.
By default, a given seed uses the original limbs at every site. In paired mode
the recipe seed and root coordinates select the forks before any camera culling.
`alternate_triangles` gives the extra stored triangles at each level.
Each instance uses one fork set. The fixed soldier test strip always uses
the original forks so the reference and reduced plants have the same structure.

```sh
target/release/genos-geometry-view --scene nursery --lod screen --branch-variants paired --wind 0.2 --play
target/release/genos-geometry-view --scene botanical --lod screen --branch-variants paired --flora-quality economy --height 1440 --zoom 32 --view mountain-scope
```

Replay advances wind by 1/60 second per pan sample. Still captures and all
soldier comparisons freeze the clock at zero. Use separate `--out` roots
for different wind strengths. Only an explicit zero strength disables sway.
In the view report, `plant_raster.main` and `plant_raster.lens` list plant
draws, placements and triangles before depth testing. Each counts the colour
pass once. `fresh_cpu_pack.plant_draws` counts accepted batches before splitting
forks or projecting the lens. Check `native_scope_active` for the actual path.

## Plant visibility

[Current-frame Hi-Z](geometry/experiments/hi-z/README.md) compares the two
GPU modes at full density and checks soldier cover with settled textures.

See [GPU culling and indirect draws](geometry/experiments/gpu-culling/README.md)
for 1440p timings, eight ridge headings and soldier visibility at 8× to 64×.
The [spatial culling experiment](geometry/experiments/spatial-culling/README.md)
compares the same camera paths and planted forest against the previous renderer.
Use `--culling` to isolate the work in the current binary.

| Mode | Work |
|---|---|
| `linear` | Check each plant against each frustum. This uses the current storage format. |
| `frustum` | Test groups against both frusta. Select the last LOD for a group only when every member qualifies. |
| `mask` | Also skip plants that the circular native lens masks out of either projection. |
| `hierarchy` | Also reject groups that the static terrain hides. This requires a supported view and an opaque terrain draw. |
| `gpu` | Keep screen LOD on the CPU. Test individual plants against the frusta, lens and terrain on the GPU and draw indirectly. Unsupported batches or devices fall back to the CPU hierarchy. |
| `hiz` | Build a [depth pyramid](renderer.md#plant-depth-pyramid) for the current view. Test the whole plant against it in each projection. Falls back to `gpu` when the extra storage binding is unavailable. |

The JSON field `culling` identifies the selected mode. For the final capture,
`plant_culling.nodes` counts group tests and `edge_tests` counts plants that
need individual tests in leaves. `masked` counts candidates behind the lens
in the main view. `terrain_rejected` counts candidates in hidden groups on
the CPU and individual terrain rejections on the GPU.
Group counts can include plants outside the frustum. Use `plant_raster`
to compare actual submissions. The independent `fresh_cpu_pack` has no
native lens mask or terrain occlusion. It still reports admission failures.

On a GPU capture, `plant_culling.gpu_candidates` counts placements sent
to compute. `gpu_record_bytes` counts resident placement data and
`gpu_upload_bytes` counts this frame's input transfer, including any
placement refresh. `indirect_commands` counts command records across both
projections for one pass, including zero counts. Vulkan can batch many
records in one call. Zero GPU counters on a populated capture indicate a
CPU fallback. Readback occurs after timing.

`hiz_active` confirms that the second visibility pass ran. `hiz_rejected`
counts remaining placements that passed earlier tests but failed the depth
test in every relevant projection. The raster counters report the final
colour draws. `hiz_early_triangles` counts plant triangles in the first
depth pass across both projections, including occluders that later failed
the colour test. Smaller meshes write depth after culling. Adding the early
count to the colour count omits that later depth work.

## Screen-space vegetation

For Nanite trees, check the final crown transition as a separate step.
Each placement switches to its 4×4×4 crown between 7 and 12 projected
pixels, staggered by the placement seed. The occupancy bake records
area-weighted RGB and sky visibility together. This adds 192 bytes per
shared crown. The shader retains the cell colours down to seven pixels,
then blends towards the two canopy tints as the crown shrinks to two
pixels. This blend depends on the current view and uses no frame history.
Run `cargo test -p genos-render --lib crown` to check colour variation,
gaps, wind and the first frame after a change in zoom.

At default zoom, press V to step from the ridge to the 8× optic and then to the native 8× control.
The mountain and nursery distance views use the same sequence. The lens covers 80% of
the image height. The benchmark changes the fixture locally. The game optic and
[earlier 4× captures](geometry/experiments/flora-source/README.md) stay unchanged.
See the [8× comparison](geometry/experiments/screen-lod/README.md) for measurements.

The [plant selector](../../crates/render/src/foliage/plant_lod.rs) partitions placements
before the usual frustum and memory checks. The four levels share the original bounds.
A placement contributes to exactly one batch. Each level with visible placements costs
one draw per visible fork choice in each projection. Root positions, yaw and scale stay fixed. No density or
draw-distance cut occurs at the coarsest level.

| Projected plant height in pixels | Original | Near | Middle | Far |
|---|---:|---:|---:|---:|
| Trees | ≥900 | ≥132 | ≥52 | <52 |
| Shrubs | ≥360 | ≥95 | ≥32 | <32 |
| Trail grass | ≥160 | ≥52 | ≥17 | <17 |

These are estimates for this procedural set. A threshold of 132 means an estimated
error of 1/132 of plant height. The [benchmark](../../debug/geometry/src/forest.rs)
passes those errors to the one-pixel selector. Depth uses the nearest source bounds.
During a pan, the selector holds changes across a 10% band. Replay cuts and still
captures start with no history. The scope tests a conservative projected box against
the circular field. Within it the selection uses the optic magnification. The extra
detail factor falls from 2 at the reticle to 1 at the field edge with squared radius.
Only the choice of geometry gets this extra factor. The image stays at the requested magnification in the glass.

Read `lod_instances` from finest to coarsest in each fresh pack. Compare their sum
with the trees, bushes and clumps. Check `unpacked_in_view_ids` for budget losses.
The inventory gives source triangles per variant and `level_triangles` for each level.
Stored mesh and triangle counts include the entire chain. Top-level `stand_triangles`
remains the full planting at source quality. The fresh pack counts the selected triangles.
`selection_ms` measures CPU selection during the pan and is included in `wall_ms`.
Check `scope_magnification`, `scope_field_deg` and `view_tan` before comparing views.

## Mountain zoom and soldier cover

The default lens now rasterizes a magnified view inside the glass.
Use `--lens screen` to reproduce the previous method.
The [earlier zoom sweep](geometry/experiments/mountain-zoom/README.md) compares the same
centre crop through the screen lens and through a native projection. The aperture
stays at 80% of the viewport height. Reticle angular size decreases with zoom so
the chevron stays the same size on screen. The camera outside the glass stays at 1×.
Read `source_trees`, `source_shrubs` and `source_clumps` in the fresh pack to check
how many instances reached the original mesh. They include the whole camera frustum.

```sh
target/release/genos-geometry-view --scene botanical --lod screen --height 1440 --play --view mountain-scope
target/release/genos-geometry-view --scene botanical --lod screen --height 1440 --zoom 16 --cover-test
```

The cover test adds a fixed strip of two shrubs and 80 grass clumps in the normally
open trail. Density adjusts the surrounding forest. The test writes six frames
and `visibility.json` in `cover-DENSITY/` below the normal output directory.
Each pair shows the same scene with the soldier present and hidden. `open` omits
the strip, `screen` selects levels on it and `source` forces the original strip
meshes. All surrounding vegetation keeps screen LOD.

The cover test warms texture streaming for `--settle` frames (default 320)
before the six captures. Compare runs with equal `settle_frames`. The viewer
prints the requested, resident and displayed texture levels for each visible
soldier and stops on a mismatch between requested and displayed levels.
At 64× a cold start with `--settle 0` showed colour mip 3 and normal mip 5
when both requested mip 0. Reproduce with the command above using
`--zoom 64 --settle 0`. This checks readiness on that run. It does not
measure steady-state FPS. Earlier fixed-warmup reports may differ.

Each capture clears lens
history with an unscoped frame and renders 64 scoped frames. Only the screen lens jitters.
A pixel counts if any RGB channel changes by at least 12 of 255 when the soldier
is hidden. Use the same zoom and resolution for both sides of a comparison.

## Full source geometry

Use the [nursery](../../debug/scenes/geometry/nursery.scene) to inspect the exact source meshes used by the
[botanical replay](geometry/experiments/flora-source/README.md). The nursery leaves out the soldier and wider forest.
The two trees use the same positions and dimensions in both scenes. The nursery adds two shrubs beside them.
The full replay uses the original 12 forest cameras including the 150 m soldier encounter and mountain scope.

| Nursery checkpoint | Inspect |
|---|---|
| front, quarter, side, rear | Compare crown shapes, branch spacing and ground contact from four sides. |
| needles, leaves, shrub, blades | Check individual sprays, leaf folds, layered shoots and grass seed heads. |
| medium, distant, distant-scope, distant-detail | Follow the same pair from 22 m to 150 m and compare the production lens with a separate 8× projection. |

The [engine catalogue](../../crates/foliage/src/catalogue.rs) gives each variant a stable seed.
The valley keeps the original tree and shrub sites and replaces the two framing trees with a fir and a broadleaf.
The existing landscape grass remains active. Six fixed clump meshes add a finer layer beside the trail from
Z −15.6 m to 160 m. These clumps share the world-space planting in both scenes. They are separate from camera-following grass.

The botanical scene also scatters mountain vegetation on an 8 m grid with jitter,
clusters and elevation falloff. The independent seed preserves the existing tree
and trail sites. At full density, 94,692 additional shrubs and 220,647 grass clumps
reuse the same 30 shrub and six grass meshes. The nursery and the older forest
scenes omit this mountain layer. The original 8× timing archive predates the layer.

Read `variants` for each mesh ID, species group, placement count and triangle count.
Here `stand_triangles` includes trees, shrubs and clumps, excluding the terrain, soldier and landscape grass.
The per-view values under `fresh_cpu_pack` count accepted instances before depth testing.
`clumps` counts the extra grass instances. `grass_roots` continues to count the landscape grass.

The source meshes use fixed vertex colours, ridged bark, individual needles, folded leaves and curved blades.
No screen-space selection changes these meshes. The full replay can take seconds per frame.
Use nursery for interactive inspection. Keep density, settle count, pan length, resolution and order fixed for comparisons.
Use a separate output root for a long timing run. Three samples cannot establish a reliable tail percentile.

## Code

The [shared scene](../../debug/scenes/geometry/ridge.scene) supplies checkpoints and the existing foliage script supplies sunlight.
The [viewer](../../debug/geometry/src/main.rs) replaces the script's test solids with [terrain and plants](../../debug/geometry/src/ridge.rs)
and the [dressed soldier](../../debug/geometry/src/subject.rs). The soldier carries the default M4.
The [interactive panel](../../debug/geometry/src/play.rs) can rebuild vegetation while the subject and terrain stay resident.

The [replay](../../debug/geometry/src/bench.rs) records first-draw wall time separately.
By default it warms 5 more frames, or 64 for the lens. Each 60 timed frames pan through one sine cycle of amplitude 0.015 radians.
The camera then returns to center. The lens repeats its warmup count before capture.
Wall time includes window pumping, drawing, presentation calls and polling. GPU time comes from Vulkan queries.
Readback, PNG encoding, final query drain and the CPU admission check are outside both distributions.
The report uses nearest-rank percentiles.

- `fresh_cpu_pack` runs the production packer again with empty memory and the base camera projection.
  It reports accepted draws, subject draws, bytes and the IDs of in-view objects absent from that pack.
  This diagnostic can differ from the live draw after reuse, near-plane adjustment and jitter. Verify the missing shapes in the images.
- `stand_trees`, `stand_bushes` and `stand_triangles` count whole stands in the unique forest, excluding the two detailed trees.
  In the unique forest they include every plant in an accepted stand, even those outside the frustum.
  `forest_grass_draws` counts packed forest grass draws. Per-view `grass_roots` counts generated roots before culling.
  `grass_focus_ms` measures grass preparation before the first draw.
- `streamed_atlases` gives requested, resident and displayed mip levels at capture. Level 0 is finest.
- `shape_upload_bytes` includes first draw, warmup and capture. `device_bytes` samples renderer allocations at capture.
- Compare `scope` and `detail` at native size. A legacy byte display bypassed the lens during development.
  The viewer now uses fixed AgX exposure. Check that the lens and reticle appear only in the scope shot.

## First measurements on 18 Dec 2026

The renderer was at `d63b94d7`. The benchmark used release builds, an RTX 4070, driver 620.85.02 and private headless Weston with the GL renderer.
Each of 3 repetitions ran baseline, geometry and reference in fresh processes at 2560 × 1440.
Each process captured all 7 views at 100% density with 60 timed frames per view.
These ranges cover the ridge checkpoint only.

| Mode | Fresh CPU draws | In-view objects absent | Median GPU time | p95 wall time |
|---|---:|---:|---:|---:|
| baseline | 24 | 70 | 3.43–3.95 ms | 5.28–5.40 ms |
| geometry | 94 | 0 | 4.48–4.58 ms | 6.02–6.32 ms |
| reference | 94 | 0 | 4.37–4.47 ms | 5.85–6.51 ms |

At 64 MiB the fresh pack accounted for 66,911,616 bytes. The wider budget admitted 246,099,264 bytes.
The 512 MiB limit is a diagnostic ceiling. It does not allocate that amount up front.
The ridge images show the missing foreground grass and tree groups along the trail.
The geometry and reference runs had no missing draws in the fresh check across all 7 views.
Both streamed atlases displayed level 0 in every reference capture.
The reference lens softened the soldier and foliage edges relative to the narrow view.
The narrow view also showed aliasing. Neither image establishes the correct shape of a subpixel feature.

A separate density sweep used `--mode geometry --height 1440 --view ridge --frames 60`.
The 100% row uses the first checkpoint of the third complete run.
Each row is a single observation. The sweep changes trees and grass together.

| Density | Trees | Grass roots | Packed draws | Median GPU time |
|---|---:|---:|---:|---:|
| 0% | 2 | 0 | 17 | 3.33 ms |
| 25% | 16 | 14,212 | 36 | 3.76 ms |
| 50% | 30 | 27,409 | 55 | 3.90 ms |
| 75% | 44 | 44,854 | 74 | 4.25 ms |
| 100% | 58 | 64,236 | 94 | 4.48 ms |

Keep the complete geometry capture as the comparison for subsequent optimization.
The first test for a cheaper representation is whether it preserves the missing tree groups and grass within the smaller budget.

## Limits

This is a diagnostic workload with fallback lighting, hemisphere ambient and fixed exposure.
The soldier holds the default rest pose. Replay freezes plant wind unless you set `--wind`. Ridge trees use their original full meshes.
The terrain is a procedural patch with a 6 km horizon. The soldier stands 150 m away.
The route cuts between views and pans at each stop. It does not test continuous world streaming.
The reference uses the same source art, material loader and renderer. It cannot certify art quality or a High preset FPS target.
Review actual images for absent textures, ground contact, dark terrain patches and aliasing.

## Decisions

[ADR 0050](../adr/0050-gpu-driven-rendering.md) defines the rendering tiers.
[ADR 0052](../adr/0052-scopes-are-a-screen-space-lens.md) describes the one-frame lens.
The narrow-field control uses a separate checkpoint and never supplies the in-game lens.

## Networking

- Replicated state — None for benchmark settings or camera checkpoints.
- Authority — The local viewer owns replay and captures.
- Prediction / rollback — None.
- Determinism — Placement seeds, poses and pan steps are fixed. Timings and texture readiness vary by device.
- Headless server — No viewer, render data or GPU work. Automated capture uses a client with a private compositor.
