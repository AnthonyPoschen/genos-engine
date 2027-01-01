# Terrain

## Goal

A scene can display several heightfields. The editor streams the ground near the camera and can switch floors at the same horizontal position. Games supply the height, color and scenery data.

## Intent

A terrain cell contains 256 intervals on each horizontal axis. Each cell stores its own copy of the shared edge. The editor can read any cell with one seek. The scene controls the distance between samples. Height values stay in meters.

## Curvature and gravity

Terrain scenes use a radius of 6,371,000 m. The planet centre lies that
far below the map origin. Heights measure radial altitude. Keep X and Z
in map metres for asset placement, cell indices and terrain sampling.
Packing, saved groups and collision samples use the original coordinates.

Each stream slot caches a `CellFrame` with its map centre and inward unit
vector in planet axes. `LiveScene::terrain_frame(position)` returns the
finest resident frame for that point, including inset cells. Use
`down_at(x,z)` for the direction at a particular point. Cell-centre
directions differ across a boundary but the corrected directions agree.

The terrain camera assigns this frame to its Genos physics world. A game
with a separate `genos_physics::World` can assign its own `terrain_frame`
from the stream. In map coordinates radial gravity acts along negative Y.
The integrator accounts for the changing tangent when moving horizontally.
Applying the planet-space gravity vector directly to map X/Z would make
stationary objects slide. The configured gravity strength stays constant.
Flat worlds retain the default `None`. When a physics world rebases,
the integrator adds its origin before evaluating the terrain frame.

For custom movement, pass absolute map position and velocity to
`genos_math::curvature::acceleration`. For projectiles, use the same
`genos_physics::projectile::Flight` for sight zeroing with `direction`
and swept motion with `advance`. Supply a muzzle position and a relative
target offset in map metres. An optical range along a camera ray converts
to a map point with `Sightline::map_point`.

For visibility, construct `genos_math::curvature::Sightline` from two map
points. Use `direction` for the field of view, `at` to sample terrain and
`segments` to trace obstacles. Values above 1 extend the ray past the
target for skyline checks. Apply `above_horizon` where sea level blocks
sight. Local scenes with floors below sea level can rely on geometry alone.

Run `cargo test --locked -p genos-math --lib curvature` to check horizon
and camera agreement. Run `cargo test --locked -p genos-physics --test terrain_frame`
to catch origin-dependent acceleration and double-counted drop in flight.

The perspective renderer approximates the local patch with a sphere
tangent below the observer. It lowers each vertex by
`d² / (R + sqrt(R² - d²))`, where d is horizontal distance from the eye.
This avoids subtracting two large, nearly equal floats at short range.
At 50 km the drop is 196.2 m. The same projection drives terrain, scenery,
water, cell outlines and map picking. Zooming out never changes cell IDs.
This local projection is intended for regional terrain, not global travel.

The editor retains the distant mesh's regular height samples while its
slot is resident. Near the camera it uses detailed heights. Over the ocean
it uses mean sea level from above and the bed from below. Outside resident
coverage it estimates the surface at sea level. The distant grid is an
approximation near terrain seams. The sampling cache does not extend
physics collision residency.

Run `cargo test --locked -p genos-render --test gate_presented a_50_km_target`
for the rendered drop, `cargo test --locked -p genos-editor-dock --test world_grid`
for picking and `cargo test --locked -p genos-physics --test terrain_frame`
for motion across a boundary.

## Game use

### Pack and inspect a grid

Build the tools from the engine root.

```sh
cargo build --release --locked -p genos-terrain-view -p genos-editor
export PATH="$PWD/target/release:$PATH"
```

Use a raw grid of `(256 × NX + 1)` columns and `(256 × NZ + 1)` rows. X increases across each row. Rows follow increasing Z. The height input contains unsigned little-endian 16-bit values. The optional albedo input contains one sRGB triple per sample in RGB order.

Run this example in an empty directory. It creates two adjacent cells with a level surface at 12 m.

```sh
rustc -o make-grid - <<'RS'
fn main() -> std::io::Result<()> {
    std::fs::write("grid.r16", vec![0; 2 * 513 * 257])?;
    let mut row = [165_u8, 136, 89].repeat(257);
    row.extend([111, 133, 79].repeat(256));
    std::fs::write("grid.rgb", row.repeat(257))
}
RS
./make-grid
genos-terrain-view pack grid.r16 plain.terrain --cells 2 1 --origin -1 0 \
  --height-m 12 120 --albedo grid.rgb
genos-terrain-view metrics plain.terrain
genos-terrain-view dump plain.terrain 0 0
genos-terrain-view sample plain.terrain -1 0 255.5 40
```

`pack` requires a new output path. The origin identifies the first cell. The two heights map sample values 0 and 65535 to meters.

| Probe | Result for this example |
| --- | --- |
| `metrics FILE` validates the header and file length. | 660554 bytes, including two cells of 330245 bytes each. |
| `dump FILE X Z` reports the cell offset, size, hash and height range. | Cell (0, 0) starts at byte 330309. |
| `sample FILE X Z LOCAL_X LOCAL_Z` accepts local coordinates from 0 through 256. | Bilinear height 12 m and nearest color `[165, 136, 89]`. Without albedo the color is `null`. |

### Open the terrain in the editor

Save this file as `plain.scene` beside `plain.terrain`.

```text
name terrain-example
kind terrain
terrain plain.terrain
checkpoint start 0 95 190 look 0 12 128
check start mean 5
sun 1 -0.68 -0.5 3.8 3.25 2.75
sky 0.38 0.58 0.89
```

Run `GENOS_SCENES="$PWD" genos-editor --scene terrain-example`. The first checkpoint shows brown ground on the left and green ground on the right. Terrain paths resolve from the directory of the scene file.

| Scene line | Effect |
| --- | --- |
| `terrain PATH` | Loads a source at all camera heights. Repeat for adjacent sources. |
| `terrain-level LOW HIGH OFFSET PATH` | Selects the source when `LOW ≤ camera Y < HIGH`. Adds `OFFSET` to decoded heights. All three values use meters. |
| `terrain-inset PATH` | Replaces one patch in the preceding terrain source with a finer square. It inherits the source's floor and vertical offset. |
| `terrain-spacing METERS` | Sets one positive horizontal spacing for the whole scene. The default is 1 m. |
| `terrain-detail PATH [span-mm=N]` | Supplies one shared detail texture. The shader combines triplanar samples at several scales with world-space noise. |
| `terrain-model PATH` | Adds a glTF model in world meters. Repeat for more models. Models stay visible across floor changes. |
| `terrain-stream-cells N` | Stream dense scenery around the camera. N is the full-detail radius in 256 m world cells. Omit to keep all models resident. |
| `terrain-vehicle CHECKPOINT JSON` | Park one editor vehicle at the checkpoint's position and yaw, independently of the opening camera. |
| `terrain-grass PATH` | Loads a [grass brush history](#paint-grass-and-place-trees) relative to the scene. |
| `terrain-tree X Z HEIGHT SEED` | Plants a tree at X and Z. Use meters, a height of at least 0.1 m and an unsigned 32-bit seed. Repeat for more trees. |
| `terrain-wind VX VY VZ GUST SEED` | Sets the wind (±100 m/s per axis), gust fraction (0 to 1) and an unsigned 32-bit seed. The default is calm. |

A model can cover the heightfield. For a gravel yard on a `terrain-model`, set the repeat in meters on `TEXCOORD_0` and use linear `COLOR_0` for site-specific wear. The direct glTF renderer multiplies this tint into the material. Changing `terrain-detail` only affects the exposed heightfield. See [ground material checks](../../skills/pbr-materials/TERRAIN.md) for a texture budget and a camera test.

Use a separate UV set for site-specific `occlusionTexture` when the colour tiles. Keep directional shadows out of the vertex tint. Visible opaque model triangles [block the sun](lighting/README.md#terrain-model-shadows) even within one draw. Hiding the model removes its shadow. Keep baked contacts on removable geometry so they leave with it.

For [terrain bounce](lighting/README.md#terrain-bounce), keep the base colour free of baked sunlight. The cone renderer reads the local texture and tint on all sides of opaque models, including the underside. Give closed props outward winding and model both finishes when a wall has different materials inside and outside. On streamed heightfields it reads the colour of the ground samples. Check a shaded wall beside sunlit ground and one under a roof in the bounce view. A close overlay such as gravel over a heightfield supplies the colour once. A raised deck or roof can reflect light separately from the ground below.

For [nearby geometry and distant parallax](renderer.md#height-on-nearby-surfaces), encode linear detail height in alpha. The default span from black to white is 16 mm. Alpha byte 85 marks the mesh plane. To change the span, use an integer from 1 to 1000, as in `terrain-detail gray gravel.png span-mm=48`. A `terrain-detail` image with varying alpha supplies height across the grain bands. Each coarser band scales the texture offset down with its UVs so the relief stays the same size in millimeters. Constant alpha keeps the color-only path. On a direct glTF ground model, opt in per material with [the base color alpha convention](loading.md#limits).

The [G-buffer](../../crates/render/shaders/gbuffer.frag) traces eight intervals, interpolates the first crossing and limits the offset at grazing angles. The distance factor stays at full strength through 64 m and fades smoothly to zero at 192 m. The shader skips offsets below an eighth of a texel. Depth, silhouettes, collision, grass placement and network state stay unchanged.

The former 8 m cutoff left a visible transition in an open yard. Follow the [height checks](../../skills/pbr-materials/TERRAIN.md#author-detail-height). Run `cargo test -p genos-render --test gate_presented height -- --test-threads=1 --nocapture` on Wayland. The long lens keeps raised and recessed edges measurable at 8, 64, 128 and 192 m. The second check compares the ground with and without height at an angle where the finest grain has disappeared.

The `terrain-vehicle` JSON uses the [vehicle preview](../../editor/src/vehicle.rs) fields. Give `body` and `wheel` as paths relative to the scene, `wheelbase`, `track` and `radius` in metres and `driver` as a local XYZ point. The opening terrain must cover all four wheels. An explicit `--drive` vehicle with its own models overrides the parked one for that session. A vehicle command with only `view` starts the scene vehicle in `chase` or `cab`.

For a liftgate, place the origin of a body node named `hatch` on its hinge. Set `hatch_degrees` to a positive angle about the node's negative X axis. Press **H** to open, close or reverse the hatch while parked or driving. The editor reports `camera.hatch_opening` in `editor.context` from 0 (closed) to 1 (open), or null for a vehicle without a hatch.

To check a parked vehicle, open the scene without drive commands. Verify `editor.context` reports `camera.vehicle_available`, then press **V** and check for `chase`. Load a scene without a vehicle through `scene.load` and return. Check the flag and **V** again. Checking only a launch with explicit vehicle models missed a missing car on reopen.

For a second floor, copy `plain.terrain` to `lower.terrain`. Replace the `terrain` line with these lines.

```text
terrain-level -50 10000 0 plain.terrain
terrain-level -500 -50 -120 lower.terrain
```

At camera Y = −50 m the editor selects the upper floor at 12 m. At camera Y = −51 m it selects the lower floor at −108 m. The loader rejects sources that overlap in both cell coordinates and camera height.

For a coarse survey, `terrain-spacing 19.53125` makes each cell 5 km wide. A 16 × 16 grid then spans 80 × 80 km. The CLI reads file units. Divide a world distance from the cell corner by the scene spacing before a local sample query.

### Paint grass and place trees

Replace the checkpoint in `plain.scene` with the first line below. Add the other three lines.

```text
checkpoint start 32 14 40 look 32 13.45 32
terrain-grass paint.json
terrain-tree 32 32 4 22
terrain-wind 5 0 1 0.5 11
```

Save this brush history as `paint.json` beside the scene. Open the scene in the editor.

```json
{"strokes":[{"center":[32,32],"radius":4.8,"length":[0.25,0.65],"density":130,"width":0.035,"seed":42}]}
```

The tree stands 4 m tall at (32, 12, 32). The grass varies from 25 to 65 cm.
Each stroke replaces grass in a disc. The center uses world X and Z. Radius, length and width use meters.
Density sets the fraction of the [placement budget](foliage.md#flight-over-a-painted-landscape) in use. Zero erases grass.
Keep landscape brush centers within ±131,072 m on both axes. Static grass fields retain the ±32,768 m limit. Terrain brushes accept radii up to 32,768 m. The [camera grids](foliage.md#flight-over-a-painted-landscape) cap roots locally.
Choose a terrain level whose active height range covers the whole flight.
The [foliage system](foliage.md) owns the brush format and simulation.

Choose **Modes → Flora Studio** or start with `--flora-studio`.
Select a terrain and add the plants you want. Set **Grass density** and
**Shrubs/trees density** independently from 0% to 100%. For a meadow without
shrubs or trees, set **Shrubs/trees density** to 0%. For a sparse understory
beneath trees, lower **Grass density**. A type needs at least one entry
in the mix. **Weight** sets a species’ share within its type.
The preview’s **Density** sets the overall planting rate for both types.

Drag **Time of day** to move the sun or moon in both the planted and ground
views. The studio opens at 09:00. The slider leaves the map and planting
unchanged. Scenes that follow a solar clock use their latitude and season.
Other scenes use sunrise at 06:00, a 60° noon sun and sunset at 18:00.

For repeatable captures, combine `--flora-studio` with `--flora-hour 16.5`
for 16:30 and `--flora-clean` to hide the controls. Set the same viewpoint
with `--flora-camera X,Y,Z,YAW,PITCH,TAN`. Angles use radians and TAN is
the tangent of half the vertical field of view.

Create a group, add terrains and tune their weights and clump sizes in metres.
Click a number to type a value. Drag to orbit and scroll to zoom.
The flat 32 × 32 m preview samples the world origin. Its proportions
can differ from the target weights and from a stamp at another location.
Renaming a terrain preserves links but changes its procedural seed.

Choose **Edges** in a group to preview a [transition](foliage.md#link-terrain-and-plants).
Hide the plants for a clearer view. Edit **Any neighbour** for the default
or select a terrain to override that pairing. **Use terrain default** removes
the override. The reverse direction has its own settings.

**Save library** updates all linked zones without drawing a new one.
**Save & place** saves and returns to the map to draw the group.
Use **Back to map** to leave without saving your draft.

To make a [linked terrain group](foliage.md#link-terrain-and-plants), select
a saved zone with a local mix. **Make template** copies that mix into a
numbered group. **+ Terrain** adds bare dirt. Use **Edit terrain** to choose
its floor and weighted plants. Use **Flora Studio** for separate densities.
These settings affect every group
that shares the terrain. Click **Apply** to preview changes in the world.
Choose **Template** on a new zone or brush. Cycle the group name and draw.
Select a linked zone to change its density, seed or patch size locally.
The shared weight and clump controls update every zone using that group
when you choose **Apply**. Use **Bring to front** and **Apply** to give a
zone priority over earlier paint. **Save scene** preserves the links.

Choose **Modes → Flora** or press **B** in the terrain viewport. Click painted terrain to edit an isolated ground zone or list overlapping layers. An eraser hides earlier paint from a normal click.

* For [plant layers](foliage.md#edit-surveyed-plant-layers), drag an edge out and click **Apply** to fill the added area. Choose **+ New with this group** to draw another bed. The editor keeps existing roots, checks for obstacles and applies both group and local density.

* **Shift-click** a point to list overlapping zones, newest first. Pick a row to edit an underlying zone. Later strokes still take precedence on the ground. **All zones** clears the point filter.
* Scroll the list or use **Prev** and **Next** to browse by distance to each zone centre. **Polygons** filters out circular brush strokes. Hover over a row to highlight its boundary. At altitude, the overview prioritises larger zones.
* Click **Frame** to select a zone and look down at its footprint beside the controls. Framing needs terrain height data at the zone centre. Click **Back** to return to the list.

* Choose **+ New zone**, click at least three corners on loaded terrain, then click **Create zone**. Drag a corner to move it or drag an edge to move both ends. Right-click an edge to insert a corner or remove its nearest endpoint. Existing circles stay round until you reshape their outlines. The editor then uses a 16-sided polygon as the starting shape.
* Choose **Clear mix** to start empty, then **Browse** to add plants from mesh previews. Select a row to replace, duplicate or remove it. A weight of 3 next to a weight of 1 gives the first entry about three quarters of the placements. The density control affects the whole zone.
* **Base** sets the upper end of the zone height range and adjusts the lower end proportionally. Each row multiplies sampled heights by its own random scale between **Min** and **Max**. The highlighted measurement shows the resulting height range. Hold Ctrl for larger steps. Duplicate a fern to mix mature and young plants without loading another mesh.
* Select a saved or applied zone and choose **Delete zone**, then **Yes, delete zone**. This removes its outline and planting instructions. Any older paint underneath becomes visible. **Undo** restores the last deletion. Use **Save scene** to keep the change.
* Switch the floor between grass and leaf litter independently of the plant mix. Click **Apply** to update the terrain. Use **+ New with this mix** to reuse the settings elsewhere. **Save scene** applies pending edits and writes the history to the scene's existing `terrain-grass` file. Undo cancels a pending draft or restores the last applied edit. Save again to persist an undo.

Choose **Paint** for circular strokes. Drag to paint, Shift-drag to erase, scroll for radius or Ctrl-scroll for height. **B** toggles Flora. The editor also accepts `--grass-brush` to start in paint mode. Releasing a paint drag exports a working copy to `<out>/foliage/grass.json`.

Add a file named after the scene, such as `plain.flora.json`, beside it in `GENOS_SCENES` to extend the eight built-in grass forms. Labels are optional.

```json
{"meshes":["plants/sword-fern.glb"],"labels":{"plants/sword-fern.glb":"Sword fern 01"}}
```

Supply rigid, untextured GLBs relative to the scene. One plant can include multiple rigid parts. Keep dense brushes on small, inexpensive bundles. The [foliage guide](foliage.md) covers mesh construction and distribution.

List interactive species in the optional `trees` array in the same scene palette. Use the exact GLB path from `meshes`. For example, `{"meshes":["plants/almond.glb"],"trees":["plants/almond.glb"]}` enables trunk and branch physics for that mesh. The editor sets a tree-sized scale when adding it to a short brush. Check the height readout before applying.

Trees use a jittered 7 m grid at full density. Each tree keeps the same root, yaw, height and species as the camera moves. Mix weights and density can leave small zones empty. The renderer instances standing trees within 1,024 m on resident ground. Walking in the editor checks wood and stumps while letting the camera push through leaf sprays. Within 128 m, the same tree simulation as `terrain-tree` handles wind, contact, swept vehicle impacts and breaks. The streaming centre updates after 16 m of travel. A damaged tree follows its own skeleton and keeps its damage across streaming. Snapshots capture this state. Saving the paint file writes planting instructions only. The scene palette must travel with that file.

Use `foliage_stats` to inspect the current `painted_trees` count and the `canopy_patches` selected for [distant vegetation](foliage.md#how-painted-vegetation-reaches-the-horizon). The resident painted trees follow the authored tree indices. Query again after traveling or editing before targeting an index with `foliage_hit`. The regression test `cargo test -p genos-scene-program --lib painted_tree` checks wind, a swept vehicle strike, erasure, snapshots and a direct hit after reopening a scene.

A stroke can include `"polygon":[[10,10],[20,10],[20,18],[10,18]]` in map XZ metres. Use 3–256 vertices without self-intersections or a repeated closing point. Each mix entry accepts an optional multiplier range, for example `{"mesh":"plants/sword-fern.glb","weight":3,"scale":[1.2,1.8]}`. The default is `[1,1]`.

Use these MCP commands on the open terrain scene. The example hit breaks the trunk.

| Command | Arguments and result |
| --- | --- |
| `scene.foliage_stats` | `{"tree":0,"dump":true}` includes the tree segments, grass patches and a `paint` object. Save that object as `paint.json` to keep a live edit. |
| `scene.foliage_snapshot` | `{}` saves the current paint, motion, wind, time and tree damage in memory. |
| `scene.foliage_wind` | `{"x":0,"z":0}` stops the example wind. Omit fields to keep their values. |
| `scene.foliage_paint` | Pass one stroke from `strokes`. Its center must have resident ground. Check `roots`, `patches` and `guides` in the reply. |
| `scene.foliage_hit` | `{"tree":0,"point":[32,13,32],"impulse":[500,0,0]}` returns the struck joint and the new state. Impulse uses N·s. |
| `scene.foliage_restore` | `{}` restores the latest snapshot against the current ground. Reopening the scene or planting another tree clears the snapshot. |

Tree indices start at zero in file order. The first checkpoint selects one floor for foliage.
The [terrain stream](../../crates/scene-program/src/terrain/foliage.rs) places roots on the same surface as Walk.
When the ground leaves memory, the stream releases the draw geometry. Returning regenerates the roots from paint and preserves tree damage. Camera height changes guide density even inside one tile.
The `resident` field refers to the selected tree. `trees` counts all placements. `step_us` covers the last foliage step and draw updates.

`LiveScene` exposes `paint_grass`, `paint_flora`, `save_grass`, `terrain_grass`, `restore_grass`, `plant_tree`, `terrain_tree`, `hit_tree` and `terrain_wind_mut`.
`terrain_wind()` returns the same wind parameters and time in seconds for GPU consumers.
Use `advance_with_contacts` for one step or `advance_with_physics` for a sequence of timed contact samples. `advance` supplies no external contacts.
For two-way contact, use `with_terrain_physics` to sweep the chassis against resident trees and apply the [tree response](foliage.md#intent-and-code) before advancing the car.
Then call `advance_with_wheels` to step the wind and loose wood. Wheel samples bend the grass without striking the tree twice.
Run `cargo test -p genos-scene-program terrain_foliage` to check paint replay, floor changes, tree damage, snapshots and scene edits.
Run `cargo test -p genos-editor --bin genos-editor terrain_foliage` to check bumper impacts between the wheels, sliding and reversing.

### Scenery residency

Use `terrain-stream-cells 10` for a 2,560 m detail radius.
The engine measures horizontal distance to the nearest point on each draw's bounds.
It requests detail two world cells early and retains it for two more on departure.
Terrain sample spacing does not change these distances.

During import, the renderer splits large compatible primitives on the 256 m grid.
It reuses matching texture tiles across models. Dense rigid draws get a distant
mesh when welding to a half-metre grid removes at least half their triangles.
Glass, mirrors, separate occlusion charts and transformed meshes can stay resident.
Collision, damage state, texture atlases and shadow trees stay available at every distance.

The loader builds a temporary file of full-detail corner arrays once per open scene.
The host needs writable temporary storage and enough space for those arrays.
All source models still pass through the loader at startup.
The worker reads up to four requests ahead and releases evicted arrays.
A camera update polls completed requests and keeps the previous mesh until a replacement arrives.
Each direction has a 4 MiB target per update, with the last draw installed whole.
For replay setup, `LiveScene::prepare_terrain` waits for the selected draws.

Check the opening `scenery` log for total and unloaded detail bytes.
After each pump, `LiveScene::scenery_stats` reports detail traffic, queue depth,
unready draws inside the radius and time on the frame thread.
A teleport can show distant meshes briefly. The camera determines detail for all views.
Run `cargo test -p genos-scene-program crossing_back` to check eviction,
stale reads, restoration of corner attributes and the retention band.

### Texture residency

On 64-bit Linux, `terrain-stream-cells` also controls the CPU copies of
RGBA colour and normal atlases of at least 16 MiB. A worker writes a private
temporary file per atlas after eight updates with unchanged material keys.
Keep space for the full atlas bytes and allow for overlapping copies during
a material change. If the filesystem lacks anonymous temporary files or the
write fails, the renderer keeps the owned bytes. Other platforms keep them too.

The worker prefetches rows two cells before the detail radius. It releases
them four cells outside that radius. It groups rows in 64 KiB pages. Any
nearby terrain draw can keep a shared page warm. Terrain detail stays warm.
Extra game textures added after terrain import have no terrain bounds. The
worker can release their CPU pages after upload. The original bytes remain
readable on demand. Atlas edits can require a full copy, and a cold read can
wait for storage. GPU mip selection and texture resolution stay unchanged.

Check `texture_stream target` in the log for the requested CPU bytes and
the changes in each direction. The target counts whole pages. The OS can
reclaim or read additional pages. Compare process RSS at the same camera
after upload and include mapped files. Heap totals alone omit mapped data.
Run `cargo test -p genos-render shared_pages_follow_nearest_use` to check
sharing, the retention band, eviction, byte recovery and edits.

### Landscape shadow casters

On 64-bit Linux, `terrain-stream-cells` also controls the CPU copies of
landscape shadow triangles. The GPU retains the complete trees. A distant
building can still cast a shadow into a nearby cell. Moving the camera
does not change shadow geometry, rebuild the instance hierarchy or upload
new triangle words.

At load time, Genos writes each shared tree once to a temporary file.
It groups trees by location and keeps their original word order within
each tree. The worker uses the nearest placement of each tree and the
same 64 KiB pages and margins as textures. With a ten-cell radius, it
prefetches through twelve cells and releases beyond fourteen. The main
thread submits camera positions without waiting for the worker.

The cache needs temporary storage for the full set of unique trees.
A full GPU reupload can read cold pages and wait for storage. The worker
sweeps cold pages again every 240 updates. Trees below 16 MiB in total,
unsupported platforms and failures to create the cache or worker keep
the original arrays in memory.

Inspect `shadow_stream` for file size, target bytes and prefetch and
release requests. Measure actual residency in the process mappings.
Run `cargo test -p genos-render distant_casters_reupload` to check the
uploaded words and instance offsets after eviction. Run
`cargo test -p genos-render shared_pages_follow_nearest_use` to check
the shared page policy.

### Collision residency

The same `terrain-stream-cells` radius controls solid triangles and tyre
surface patches on 64-bit Linux. After spatial sorting, each large index
writes the original triangle IDs and all nine coordinates to an anonymous
temporary file. Each 64 KiB page contains up to 1,638 triangles. Indices
below 26,208 triangles, steps, decks, damage state and the bounding trees
stay in memory. If the cache cannot be created, the index stays resident.
Other platforms keep resident geometry.

The worker prefetches pages whose horizontal bounds reach within two
cells of the detail radius. It releases pages beyond four extra cells.
A query keeps a page warm for three more worker ticks of about one second
each. This includes distant actors and projectile paths. A cold query can
wait for storage on first access. It reads the original coordinates and
returns the same triangle ID. Damage stays attached to that ID.

The terrain loader calls `Obstacles::stream_collision` after `build`.
The frame loop submits the camera position through `prefetch_collision`.
Adding a model or rebuilding restores the owned arrays and stops paging.
Call `stream_collision` after the next build to resume.

Inspect `collision_stream` in the editor log for initial page budgets and
subsequent prefetch and release requests. These byte counts describe
requests to the OS. Include file mappings when measuring process RSS.
Run `cargo test -p genos-terrain cold_geometry` to check a distant gate,
its road surface, destruction and an index rebuild.

### Static scenery

The damage controller registers hidden fragments with
`World::set_dormant_fragments` after import, stream moves and visibility
changes. The render and shadow passes can skip those fragments until the
next damage revision. Moving pieces and exposed fragments keep their live
poses. Check a hide and restore with
`cargo test -p genos-render --lib shadow_checks_skip_fixed` and the
scene transition with `cargo test -p genos-scene-program --lib terrain_damage`.

### Editable placements

In a resident terrain model, give each movable prop its own named `.solid`
mesh node with a distinct placement. Mesh nodes may share the same mesh.
The loader composes the parent transforms first. The editor uses the resulting
world transform and the mesh's local bounds. The rigid transform must have
no shear. Use a distinct name or source transform for each placement.

The editor skips identity transforms, skinned meshes, damage and loose parts,
and collision proxies paired with a visual node of the same base name and pose.
Scenes with `terrain-stream-cells` retain their fixed scenery index.
See [Move a prop](editor/README.md#move-a-prop-in-a-terrain-model).

Repeated editable props share the fixed scenery index until their first move.
Before the editor changes any pose, it calls `World::release_terrain_placements`
for all affected draws. This invalidates the spatial index and the list of
shadow casters to check. Undo and redo keep those draws live. Damageable
draws stay under the damage controller.

Compare `FIELD_US checked` and `RENDER_US pack` before and after a move.
Run `cargo test -p genos-scene-program --lib terrain_child_moves` for edits,
undo, redo, saved collision and reload. Run the shadow check above for
movement, visibility and restoration after release.

### Collision nodes

Give a mesh **node** in a `terrain-model` file a name ending in `.solid`
to block Walk and the vehicle preview. Split solid and passable faces into
separate nodes when they share a material. The loader transforms triangles
into world metres once and keeps their spatial indices across changes of
terrain detail. Without resident terrain there is no height sample.

Use `.ground` for tread tops and landings. The highest such triangle up to
0.5 m above the resident terrain supplies the step height.

For a bridge, give only the top faces a name such as `Bridge.deck`.
Match the ends to the road grade. Put rails and piers in separate
`.solid` nodes. A deck supplies support from above. It does not block
movement from below or act as a wall.

The editor selects the highest deck between the ground or step and 0.5 m
above the query point. Walk uses the eye. The vehicle preview uses the
spawn position, then the body or wheel hubs. A deck more than 0.5 m
above the query point leaves the lower path accessible. For a walker
with a 1.7 m eye height, leave more than 2.2 m of clearance.

Run `genos-terrain-view support MODEL.glb X Y Z TERRAIN_Y` to check one
model. Supply the query point and the bare terrain height in world metres.
The result gives the model's `deck_triangles` count, the selected
`support_y` and the tyre `surface`. An unlabelled surface gives `null`.

At a fixed X and Z, compare queries above and below the deck.
The live scene test places a 133 m deck above a 125.25 m step.
Previously the editor selected the step on both paths. The test also
checks that the deck stays at 133 m as a finer bed replaces the step.
Run `cargo test -p genos-scene-program a_deck_supports` to check this case.
Run `cargo test -p genos-editor --lib a_sprung_truck_crosses`
to check wheel contact on both routes.

The [sweep](../../crates/terrain/src/collision.rs) checks both faces of
each triangle along the whole move. The walker has a 0.6 m × 0.6 m footprint
and extends from 0.24 to 1.84 m above ground.
It slides along obstacles and parked vehicles. Pass the resident vehicles
to `walk_with_hulls` or `sweep_with_hulls` for the first contact in a move.
Use `Hull::overlaps` for a stationary clearance check. The sprung vehicle
sweeps the box around the chassis and a box at each wheel at 120 Hz.
It resolves the first contact and continues after a breach. The wheels
also sample the rolling surface along the tread. These checks run locally in
the [editor](editor/README.md#vehicle-contacts).

Near a wall 16 km from the origin, steady thrust can move less than
one floating-point unit per step. Keep the horizontal position in double
precision and recheck the previous contact plane while closing. This
prevents intermittent force spikes against a stationary wall.
Run `cargo test -p genos-editor --lib the_body_can_settle`
to check 120 combinations of approach distance and settling time.

Use `genos-terrain-view sweep MODEL.glb X Y Z END_X END_Y END_Z` to
probe a straight segment between two foot positions in world metres.
It reports `solid_triangles`, `ground_triangles`, the first `hit_fraction`
from 0 to 1 and the zero-based solid `triangle` in import order. Both
hit fields are null for a clear segment. It tests only the supplied model. In
`editor.context`, check `camera.solid_triangles` for the whole scene and
`camera.collision` for contact on the last attempted move.

**Tyre surfaces** use a node suffix or the first word of a glTF material.
Use `asphalt` or `pavement`, `gravel` (compacted), `loose_gravel`, `dirt`,
`grass`, `metal` or `mud`. For mud use an exact material name or a suffix.
Only a support or an explicit tag can assign metal.

Mark a driving mesh with `.ground` for low floors or `.deck` for elevated
paths. Put the material before the final suffix, as in `panel.metal.ground`
or `shoulder.loose_gravel.deck`. A tag takes priority over a mesh material.
A support must match the wheel's solved contact height within 1 mm.
An unlabelled support blocks the underlying material and reports a missing
surface. The editor uses dirt as the fallback. Without a matching support,
the nearest tagged overlay within 0.5 m supplies the material.

Use `genos-terrain-view support` to check `surface_source` and `surface`.
A null surface with source `deck` or `ground` identifies a missing label.
The editor wheel readout also exposes `surface_labelled`.

A **breakable piece** uses `damage.STRUCTURE.PIECE.ROLE.solid`. Identifiers
must be nonempty and contain no dots. Reserve `~` for generated part ids.
Reuse a piece id for the primitives of one section. Roles are `timber`,
`door`, `wall`, `support` and `shell`. The game sets
[resistance by role](editor/README.md#vehicle-contacts). Unlisted roles
stay fixed until collapse.

Use `Obstacles::pieces_in_sphere` to find active breakable surfaces within
a radius in metres. It returns one triangle per piece. Use
`LiveScene::terrain_piece_draws` to find the original objects for a structure,
including hidden ones. Bind again after a topology edit. Apply custom poses
after damage sync and restore them on reset.

`prepare_model` reads authored boxes in groups of 36 triangle indices.
Wall panels and supports become closed Voronoi cells. Their fittings
follow the cut. Roof slabs use coarser cells. The contact footprint and remaining
shared faces determine which cells break on impact. After each cut,
adjacent sections must still connect to the bottom of the panel.
Sections that lose this support fall under gravity, even inside the dust
radius. Only cells broken directly by the strike receive its impulse or
turn to dust. For a strike with a powdered core, the ratio of core
radius to panel thickness limits sideways spread. This helps fragments
clear the rim of a deep opening before they tumble.

Successive impacts and sustained pressure
accumulate per piece. Losing a third of a support by weight counts it
once. At the game's threshold, the rest of that structure falls.

Use `wear_chip` to record a contact that later strikes can deepen.
`nearest_fracture_chip` looks for the nearest contact on the same panel
face in the predicted cut. The search radius equals the radius of a
circle with the same area as the cut. The calculation excludes sections
that fall from loss of support. Ordinary `wear_cell` calls add damage
without creating a chip. Resetting damage clears the contacts.

When a wall cell disappears, nearby rubble wakes even if it had
settled into a static support. Fragments on a vehicle roof stay
dynamic so they can fall when the vehicle moves away.

To replay permanent openings, collect `Obstacles::broken_faces()`. Each
entry identifies the first triangle of one disabled draw in scene order.
Use the same assets, placements, cuts and support threshold on both sides.
Call `apply_broken_face(face, collapse_after)` for each entry. Repeated
entries have no effect. Support collapse releases the remaining structure.
Replay panes separately if they have their own state. This restores
collision and starts detached fragments at rest. It omits impact history,
fatigue and moving debris transforms. Use `reset_damage` before restoring
an older snapshot. Run `cargo test -p genos-terrain fracture::snapshot`.

For gradual local loss, call `wear_cell(triangle, loss, strike)` on a
prepared fracture cell. All triangles in one cell share a normalized
`cell_wear` value. At 1 the cell releases along with any disconnected
islands. The surrounding material receives no pressure impulse from this
operation. Use `fracture` for a spreading load. Reset clears partial wear.
Snapshots carry openings only. Verify with
`cargo test -p genos-terrain local_wear`.

A door made from one box detaches as a slab. Timber releases the original
posts and rails separately. Use `loose.STRUCTURE.NAME.wood` for free
furniture. Each assembly starts as a sleeping rigid body and separates
into its authored boxes under enough impulse. Loose bodies exchange
impulses with each other and with the vehicle. Their oriented boxes
approximate the render meshes. The tyres can climb supported pieces below
the hub. Loose debris does not add new static triangles to walking or
surface traces.

`LiveScene::sync_terrain_damage` follows the rigid bodies. Older scenery
without generated cells can still use `damage.STRUCTURE.PIECE.debris`
and `damage.STRUCTURE.pile.rubble` for the visible change.

Attach visual detail to a breakable solid with
`damage.STRUCTURE.PIECE.intact`. Add one optional label such as
`.handle-1` to distinguish several draws. Reserve the endings `.solid`,
`.shard`, `.deck`, `.walk` and `.ground` for collision geometry.
The detail shares the piece's visibility, fall and reset without adding
solid triangles or replicated state. Inspect the grouped draws with
`LiveScene::terrain_piece_draws`. Refresh the indices after a scene edit.
Run `cargo test -p genos-scene-program cached_draws_follow` to check the
packed draws and collision count before and after damage.

`reset_damage` restores the local preview. Run
`cargo test -p genos-terrain collision` for support loss, pressure,
timber, furniture, rubble and reset checks.

For **ordered surface contacts**, call `Obstacles::ray_faces(from, to)`.
It returns distance in meters, triangle ID and winding normal for each
enabled solid face along the segment. Equal distances sort by triangle ID.
Adjacent triangles can both report a shared edge. The caller decides
which contacts describe one surface. `solid_group(id)` identifies a
placed primitive by its first triangle when its material has a name.
A group alone does not guarantee a closed volume. Run
`cargo test -p genos-terrain --test ray_faces` to check shared edges,
instance identity, paging and destroyed pieces.

For **non-structural hits**, `Obstacles::trace` accepts a finite segment
and a game callback giving a `Passage` per piece. The read-only probe
`genos-terrain-view trace MODEL.glb RULES.json CLASS X Y Z END_X END_Y END_Z`
selects one class from a file such as the following.

```json
{"example":{"timber":{"retain":0.5,"deflection":0.2}}}
```

Each named piece scales the remaining effect once, even across multiple
faces. `retain` lies strictly between zero and one. `deflection` ranges
from zero up to but excluding one, with higher values bending the path
further towards the surface tangent. Fixed or unlisted surfaces stop it.
The report includes the endpoint, direction, remaining fraction, number of
pieces passed, blocking role and damage revision. The probe loads a fresh
model. In the editor, call `editor.surface_trace` with `from` and `to`
as XYZ arrays in world metres. Pass the selected class's rule object
as `profile`, for example `{"timber":{"retain":0.5,"deflection":0.2}}`.
The command and probe use `Obstacles::trace_query`. The command reads
the current index, so a removed panel clears the path until reset.
Run `cargo test -p genos-terrain --test collision` to exercise 1,000
passes through the same pieces, then remove a panel and query again.

A fast wheel step could cross a thin rail with both endpoints clear.
Run `cargo test -p genos-terrain --test collision` to check the crossing,
the gap beside the rail and sliding into a corner. Run
`cargo test -p genos-vehicles road_motion` to check stopping and reversing.

## Code

[genos-terrain](../../crates/terrain/src/lib.rs) exposes `pack`, `pack_with_albedo`, `Terrain::open`, `Terrain::offset` and `Terrain::load_cell`. The [debug binary](../../debug/terrain/src/main.rs) calls the same functions. The [scene parser](../../debug/scene-lib/src/lib.rs) reads the source list and spacing.

### Version 1 file layout

The [header](../../crates/terrain/src/header.rs) occupies 64 bytes. All numeric fields use little-endian order.

| Byte offset | Type | Meaning |
| --- | --- | --- |
| 0 | 8 bytes | Magic `GENTERR` followed by a zero byte |
| 8, 12 | u32 each | Version 1, payload offset 64 |
| 16, 20 | i32 each | First cell X and Z (`ox`, `oz`) |
| 24, 28 | u32 each | Cell counts `nx` and `nz` |
| 32, 36 | u32 each | File cell width 256 m, sample spacing 1 m |
| 40, 44 | f32 each | Minimum and maximum heights in meters |
| 48 | u32 | Height encoding 1, unsigned normalized 16-bit |
| 52 | u32 | Cell stride in bytes, 132098 without albedo or 330245 with albedo |
| 56 | u32 | Albedo encoding 0 for absent or 1 for RGB8 sRGB |
| 60 | u32 | Reserved, zero |

Each cell starts with a 257 × 257 height plane. The optional RGB plane follows it. Both cells and samples use X as the fastest axis. For an in-range cell, the reader uses 64-bit file offsets.

```text
index = (z - oz) * nx + (x - ox)
offset = 64 + index * stride
file_bytes = 64 + nx * nz * stride
```

### Camera residency

The [scene program](../../crates/scene-program/src/terrain.rs) loads the first window synchronously. One background worker handles subsequent requests. The editor keeps the previous view until a matching batch arrives. It discards stale batches and reuses resident samples when detail changes. The log reports loaded, evicted and resident counts.

[Grass placement](foliage.md#how-painted-vegetation-reaches-the-horizon) runs ahead of camera travel
on a separate worker. It uses only installed heights. Preparing a view can
therefore use the current vegetation immediately, even when a prediction
misses or a camera jumps to a different floor.

The camera keeps up to 29 × 29 cells in view. Distance in the table counts cells along the longer horizontal axis from the camera cell. Adjacent distant cells at the same level share the interior stride along their common edge. Near patches and transitions between levels retain every border sample so both sides meet without cracks.

| Distance in cells | Interior sample stride | Draws per cell |
| --- | --- | --- |
| 0–1 | 1 | 16 |
| 2 | 4 | 16 |
| 3–5 | 8 | 1 |
| 6–14 | 16 | 1 |

For the regional grid, only the nearest 5 × 5 cells keep their source samples after meshing. The [renderer budget](../../crates/render/src/budget.rs) allows 384 MiB for nearby geometry and 384 KiB per distant slot, up to 690 MiB for that grid. The stream adds the placed model vertices and the current inset geometry to the frame allowance. The renderer allocates on demand.

The far plane spans 3328 sample intervals. At 1 m spacing it reaches 3328 m. At 19.53125 m spacing it reaches 65 km. The full view fades into the sky over the last 40% of the [lighting range](lighting/README.md#terrain-range), which ends at the closer of the far plane and 64 km. This leaves room for the stream to advance one cell. A heightfield can end closer to the camera.

### Grade local terrain

Choose **Modes → Terrain**. Choose a row or click inside a polygon.
At an overlap the highest priority wins. Use **Frame** to look down at the
footprint, then drag corners to adjust it. **Save modifier** updates the
scene's `.grades.json` file and replaces the nearby terrain in the open
view. **Cancel** leaves the saved grade in place. **Delete** asks for
confirmation. It restores the layers below, including the untouched
packed terrain. **Refresh terrain** picks up [project bridge edits](project-server.md#edit-terrain-grades)
without replacing the scene.

- **Draw polygon** takes at least three map points. The first point
  sets the starting elevation. Use **Plane** for a flat pad, a sloped
  road or a drainage bed. Slopes are rise per metre along X and Z.
  Click the mode to switch to **Offset**. A negative offset lowers the
  existing terrain and a positive one raises it. Switching modes resets
  the height. The height buttons step by 1 cm. Hold Ctrl for 10 cm.
- **Model pad** takes a movable terrain child. Its initial rectangle
  follows the world bounds. Check the height against the doorway because
  the model may include a foundation below the floor. Saving a model
  translation moves the grade and restores the old site. Rotation and
  scale changes require manual footprint edits. **Detach** fixes the pad
  in map coordinates.
- **Falloff** sets the width of the smooth transition outside the polygon.
  Put narrow transitions under solid kerbs. Set broad transitions in
  open soil. Lower priorities apply first. Equal priorities follow file
  order. **Tint ground** blends sRGB colour into the existing terrain.
  **Grip** sets the contact surface on a plane. Explicit floors and road
  surfaces take precedence. Use Flora to paint vegetation.
- **Spacing** controls the smallest triangles along the boundary.
  On a 20 m grid, successive halvings reach 1.25 m, 31.25 cm and
  7.8125 cm. Flat interiors keep the regional triangles. A cell can
  hold up to one million additional grade samples. Increase spacing on
  long edges if the loader reports that limit.

Grade in map metres. The stream bisects shared edges in the full-detail
regional mesh and reuses the same midpoints for ground queries and
foliage. Coarse distant draws and separately packed insets use their
own heights. Keep large changes in the regional survey and avoid placing
a local grade across an inset. Terrain levels sharing XZ also share
the grade. The stream logs affected cells, layers and sample counts.

Run `genos-terrain-view grade island.grades.json X Z BASE_Y` for the
authored height at map coordinates given the original ground elevation.
The result includes each contributing layer and its blend. It excludes
model contact, current model translations and triangle interpolation.
Check both sides of a road at walking height. A correct plane can still
have a visible strip of bare ground if the Flora polygon ends too soon.

### Stream a detailed patch

Pack a square of 1, 2 or 4 cells per side. The square covers 64 base intervals, so divide the base spacing by 4, 8 or 16 respectively. Specify the origin in fine cells. Each coordinate must be a multiple of the number of cells per side. For example, at 19.53125 m base spacing, a 4 × 4 inset with origin `-68 -68` covers 1250 m on each axis starting at −21,250 m. Use 1025 × 1025 samples at 1.220703125 m spacing. Two insets cannot replace the same patch.

The camera refines an inset in stages. Distance includes height above or below the file's elevation range, with the floor offset applied. The outer stage measures distance to the square. Inside it each cell chooses its own level using distance to the cell bounds.

| Sample stride | When a 4 × 4 inset enters this level on approach | Spacing at 19.53125 m regional spacing |
| --- | --- | --- |
| 8 | Within 3.6 patch widths of the square | 9.77 m |
| 4 | Within 6 cell widths of the cell | 4.88 m |
| 2 | Within 3 cell widths | 2.44 m |
| 1 | Within 1.5 cell widths | 1.22 m |

A 2 × 2 inset starts at stride 4 and a single cell starts at stride 2. Both use the same outer distance. Each level holds for another 10% on departure. Even at 3.96 patch widths the parent cell remains at full resolution.

Between 70% and 95% of a level's entry distance, the [renderer](renderer.md#terrain-transitions) blends height, normal and linear colour into the next surface. The outermost level blends into the regional triangles. Triangle fans retain every sample along internal cell edges. The outside edge uses the exact parent segments. Extra vertices along those segments can expose sky pixels when the rasteriser rounds projected coordinates. Parent shading fades into the inset over one regional interval. The worker reuses resident samples across level changes. A complete square replaces its parent in one frame and returns it the same way.

Grade the regional grid from the detailed samples under buildings and roads. A mismatch can bury a building when the camera climbs. Placed models follow the separate [scenery policy](#scenery-residency). Walk mode calls `LiveScene::terrain_height` on the finest installed source triangles at the eye's horizontal position. The eye's elevation selects the active floor. Outside the loaded ground the query returns `None`.

### Check a descent

Run `genos-terrain-view lod INSET.terrain BASE_SPACING OFFSET_Y EYE_X EYE_Y EYE_Z` with distances in metres. For the example above, try `genos-terrain-view lod road.terrain 19.53125 0 -20689 1458 -20965`. It reports local cell coordinates, stride and blend on a cold approach. An empty list means the regional mesh suffices. The live stream can hold a finer level on departure.

Wait for the editor's `terrain:` line after a large move. A fixed number of frames can end before the worker finishes. Check `refined` for installed squares and the four stride counts for installed cells. The byte counts measure geometry before frustum culling. The regional and inset counts include shared vertices and their indices. The [shape pool](renderer.md) reports the actual draw storage in `gpu_shapes` after culling and indexing. The budget is the frame allowance. Use a device monitor to check actual VRAM usage.

Capture the same view just above and below the former one-patch cutoff. Check roofs, road widths and field colours. If a line repeats across unrelated fields, compare `albedo` and `normal` at the same pose. Repeating detail textures need wrapped atlas padding so filtered samples stay on the texture.

Run `cargo test -p genos-terrain a_flight_over_an_inset` for entry, departure and jitter. Run `cargo test --release -p genos-scene-program terrain` for triangle coverage, negative origins, ground queries and the handoff to the regional grid. The [presented-frame check](renderer.md#terrain-transitions) exercises the GPU blend.

### Check the horizon

At 19.53125 m spacing the former 448-interval clip plane cut through the ground at 8750 m. Run `cargo test -p genos-scene-program terrain` to check range, cell borders, streaming across files and floor changes.

For a visual check, use a sunlit survey scene with a continuous heightfield. Start 5 km above the ground and turn from a downward view to a nearly horizontal one. Call `capture.captures` with `{"prefix":"range","modes":["full","direct","bounce"]}`. Check that the full view fades smoothly, with no missing patches or speckled ground. Check that direct light and sky bounce reach the distant ground in their separate views. Cell counts alone cannot show a rejected draw or a lighting seam.

Ground checks need a second pose. Sample a vertex more than 20 km from the origin and move the eye 1.7 m above it. Look along a valley toward overlapping ridges. Capture `albedo` and `normal` at the same position. Black freckles on coloured ground with inverted normals used to appear when the renderer estimated triangle orientation from adjacent pixels. Both the depth and colour passes now use the upward winding of the terrain triangles. They skip the underside, including on cells without a detail texture.

## Limits

The ground query places the camera. Physics has no heightfield collider yet. The editor lacks shared [world streaming](world-streaming.md), distant tile pyramid, terrain brush or runtime deformation. The cascade reference cannot trace terrain. Separate files need matching edge samples. A large camera jump can expose missing ground until the worker finishes.

The [world plan](world/plan.md) covers terrain tools in W5 and W9. Planned work includes a heightfield collider, deterministic erosion, undoable edits, material layers and biome rules. Blades need resident height samples. Grass projection runs on the frame thread as the camera moves or samples change. The material covers painted terrain beyond the blade range. The [rendering plan](rendering/extras-plan.md) describes distant detail. Use meshes for caves and overhangs.

## Networking

The current stream runs locally. The [networking plan](core-networking/plan.md) guides future game use.

- **Replicated state.** Peers will compare terrain content hashes per cell.
- **Authority.** The server will own terrain changes.
- **Prediction and rollback.** Neither applies to the local display.
- **Determinism.** Peers will compare cooked data. Camera residency can differ.
- **Headless server.** The server will need height samples and colliders for resident cells. It can omit materials.

## Decisions

- [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md) proposes shared world cells. The scene spacing affects terrain only.
- [ADR 0050](../adr/0050-gpu-driven-rendering.md) proposes GPU culling.
- [ADR 0012](../adr/0012-gi.md) keeps stored light independent of the camera.

## Surface decals

For permanent paint on a road, apron or other surface, bake the artwork into
the receiving material. Run `genos-terrain-view decals plan.json tile.png`.
Use `tile.rgb` for raw row-major RGB8. The command reports the output
dimensions and the number of stamps. This example uses two local images.

```json
{
  "base": "concrete.png",
  "repeat": [4, 4],
  "bounds": [-10, -5, 10, 5],
  "size": [512, 256],
  "decals": [
    {"center": [0, 0], "size": [18, 0.25], "color": [245, 235, 180, 225]},
    {"center": [3, 1], "size": [2, 1], "yaw": 0.3, "image": "arrow.png"}
  ]
}
```

Image paths resolve from the plan directory. Set the output size in pixels
and distances in metres. Map the receiving mesh's XZ bounds to UV [0, 1],
with +X to the right and +Z down. The base repeats from the world origin.
Each stamp uses its centre, width and depth. Positive yaw turns +X toward
+Z in radians. Supply either RGBA bytes or an image with an alpha channel.

The [baker](../../crates/terrain/src/decals.rs) clips each stamp to the
tile and blends it over earlier stamps in sRGB byte space. It samples
16 points per covered pixel. The result is opaque. Keep each image and
the output at or below 16,777,216 pixels. For larger surfaces use adjacent
tiles and the same plan coordinates. Allow a filtering border around
each tile when its sampler wraps.

The mesh owns depth, normals and collision. This bake adds no geometry.
It does not change a moving surface at runtime. Use `cargo test -p
genos-terrain --test decals` to check tile alignment, clipping, rotation
and alpha.

## Sample a climate pack

Open a companion file with `genos_terrain::climate::ClimatePack::open`.
Call `verify_terrain` with the terrain path before starting the simulation.
The reader checks signed tile bounds and the SHA-256 digest of the terrain file.
Version 1 stores 20 × 20 records of 64 bytes per regional tile. Each record spans 256 m.
The index stores the offset, length and CRC of each tile. Opening the pack validates
each tile and retains regional averages. The reader caches nine decoded tiles for local use.

Use `cell` with signed detail indices for raw values. Use `sample` with absolute X and Z
in meters for interpolation between cell centers. The outer half cell clamps to its edge sample.
Positions beyond the pack return an error. Use `summary` for a regional average and
`profiles` for the monthly rows. The game supplies the calendar and scenario overrides.
