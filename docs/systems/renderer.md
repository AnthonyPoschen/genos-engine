# Renderer

The renderer owns the Vulkan draw. It turns a world and a camera into one presented frame. Lighting runs inside that draw.

## Diagnose a device loss

The editor saves stderr under its output directory in `sessions/`. Match
the PID in the first line to the kernel journal. An ae-world flight ended
at frame 41622 with `flight wait failed: -4` and NVIDIA Xid 109. That wait
observed the failure of earlier GPU work. The error alone did not identify
the pass or resource.

1. Check `gpu_diagnostics` for the device, driver word and checkpoint support.
   Search for `gpu_device_lost`, `gpu_report`, `gpu_wait` and `gpu_shape_range`.
   A wait line means a fence passed the 50 ms threshold. A range line means
   a vertex or index span exceeded the selected shape buffer.
2. Match `seq` across `gpu_history` and `gpu_page`. The last 32 draw attempts
   include camera pose, flight slot, submission status, copy volume, retire
   counts, lighting field keys and sampling settings. The last 64 page events
   identify allocations, copy destinations, retirement and release by buffer
   handle. A draw interrupted before submission can still show the previous
   draw's bound state. Use `presented` to find nearby memory and streaming
   records. If execution stops before the report, look for `gpu_progress`
   every 120 draw attempts that reach submission.
3. On a driver-reported device loss, read `gpu_checkpoint` for each distinct
   graphics and compute queue when supported. Shape and texture copies share
   the graphics queue. Stage 0x1 is the top of the pipeline and 0x2000 is
   the bottom. Markers indicate positions reached in the command stream.
   Cone stage names mark the end of the corresponding recording interval.
   The interval between markers can span frames and cannot prove the cause.
   See [Vulkan checkpoint queries](https://docs.vulkan.org/refpages/latest/refpages/source/vkGetQueueCheckpointDataNV.html).

If the timeout coincides with the first `ready=true` draw, check the
scene buffer layout. In one ae-world build the CPU wrote the first lamp at
byte 448 while the landscape shader read byte 288. The GPU then read the
wrong grid entries. `cargo build --release --bin genos-editor` checks the
compiled landscape shader's `SceneData.tail` offset against `pack::SCENE_TAIL`.
Keep the fixed fields in `scene_data.glsl` and `pack::scene_bytes` in the same
order. The offset check cannot detect two fields exchanged within the header.

From the game root, run `GENOS_GPU_TIMES=60 genos-engine editor -- --frames 240`.
Check for `gpu_progress` with `ready=true` after the handoff and a clean exit.
This also prints the history at draw 32. GPU checkpoint queries require
a lost device. Run `cargo test -p genos-render --lib a_lost_queue` to
check decoding with simulated driver replies. Default operation adds no
GPU readback or synchronization for diagnostics.

### Match a synchronization warning to a buffer

`gpu_bindings` records the raster descriptor sets and buffer handles at
setup and on a report. Match handles within the same session. For example,
synchronization validation flagged a fragment read of binding 0 after a
previous flight's copy. The handle matched `scene`. If there are no scene
deltas to upload, `update_resident_scene` still orders transfer writes
before fragment reads of that buffer.

With the Khronos validation layer available, run
`VK_LAYER_SYNCVAL_SHADER_ACCESSES_HEURISTIC=1 cargo test -p genos-render --test particles_gpu overlapping_flights`.
The first run must have no hazard. The test then removes the particle
barrier to verify that validation detects the missing dependency. This
test checks queue synchronization and cannot identify the cause of a
particular device timeout.

### Read the last picture after an acquisition failure

If `set_keep_pictures(true)` was active, `read_earlier_frame` consumes the
picture retained before the latest draw attempt. A failed acquisition
leaves the next flight unsubmitted. Its host buffer can be empty, so the
renderer remembers which flight actually submitted the retained picture.
An unavailable or consumed picture returns an error before Vulkan maps
memory. Run `cargo test -p genos-render --test particles_gpu an_out_of_date_acquire -- --nocapture`
to exercise the error report, readback and next draw.

## Camera roll

A game can return a tilt in radians from `Preview::camera_roll` after each
update. Positive roll tilts the top of the camera to the left. The horizon
slopes down to the right. Screen overlays stay level. The default is zero.
For direct draws, set `Camera::roll` after `set_pose`, which levels the view.

Use the debug `camera` command with `{"roll":0.5}` to inspect a tilted
view and `{"roll":0}` to restore it. The reply includes roll. Camera paths
use level poses. Run `cargo test -p genos-scene rolled_camera` to check
both directions of tilt and confirm that the centre of aim stays fixed.

## Goal

A game can submit fixed shapes today, and can submit meshes, particles, and shader draws as those features grow. Objects outside the view are not rasterized. Hidden objects are not rasterized. Both still feed the light field when `affects_light` is true.

## Project view limits

Call `Renderer::set_view_quality` before drawing to cap the camera’s far
plane in metres and choose a direct shadow level. Either argument can be
`None` to use the scene default. Editor Play clears both limits on exit.
Terrain streaming and gameplay still use the full scene.

Off skips direct shadows. Low, Medium and High let the cone renderer trace
sun shadows up to 75 m, 300 m and the full view respectively. Moving lamp
maps use 5, 13 and 21 rays per cell. Indirect lighting still respects walls.
Run `cargo test -p genos-render --test gate_presented landscape_props_block_the_sun_until_hidden -- --nocapture`
to compare presented sunlight with and without a caster, at two ranges,
with a clipped far plane and after restoring the default.

For repeated landscape props, point each glTF node at the same mesh.
Genos expands each rigid primitive once per import and shares its local
shadow tree. Each placement has independent bounds, visibility and pose.
The mesh holds positions, normals, UVs and colours in shared `Arc<Vec<_>>`
arrays. Edit an attribute with `Arc::make_mut` to detach only that array.
Large primitives split into world cells still expand at each pose.
Run `cargo test -p genos-render --lib repeated_terrain_uses_one_cpu_payload -- --nocapture`
to measure the unique backing arrays for 10,000 placements.
Run `cargo test -p genos-render --lib repeated_landscape_nodes -- --nocapture`
to compare the Nanite geometry upload, live pool and colour atlas bytes
for one and 100,000 placements of the textured quad. Instance records and
cluster candidates grow with the placement count.

The terrain stream uses `World::terrain_parts` for scenery that keeps the
same mesh and material across placements. Repeated primitives stay resident.
The main Nanite view groups fixed terrain in 128 m cells and separates
sizes by powers of two. The CPU rejects cells outside the view or too small
for even their largest member to cover a pixel at the closest depth.
Each surviving cell contributes runs of instance indices to one batch per
primitive. Cached transforms follow that order in memory. The speculative
scan visits each shared root through its fixed prototype. A visible copy
can still request its own detail. Camera clearance uses the same cell
bounds to skip distant groups. In a `RENDER_US` trace compare `pack`,
`prefetch` and `nanite_finish` while flying toward a dense stand, then
compare the reverse flight to check the cost of offscreen instances.
Run `cargo test -p genos-render --lib clustered_scenery` to check that the
groups keep every visible placement and preserve the nearest distance.

The GPU reads the cached transform and conservative bounds of each fixed
copy. The rigid instance uses two spare skin words for three half extents
and a pivot offset rounded upwards. Before requesting pages, the cluster
kernel skips placements below one pixel in both dimensions. Remaining
clusters go through frustum and depth tests. The CPU still handles nearby
height refinement and packs zoom, reflections and wireframes separately.
The shadow tree keeps offscreen placements. Run
`cargo test -p genos-render --lib gpu_filters_subpixel` for the Vulkan check.

During import, call `World::fix_terrain_placement` only for objects that
will always keep the same pose, visibility and bounds. Damageable objects
must stay live so that shadow and camera checks see movement.
If a controller takes over fixed objects after import, pass all their draw
indices to `World::release_terrain_placements` before the first change.
Otherwise, repeated parts can remain at their original positions.
Run `cargo test -p genos-render --lib cooked_terrain_keeps_visible_transforms`
to check scene reload, hidden objects, scale, alpha masking and zoom.

Landscape objects with identical local triangle trees share one GPU copy,
even when their transforms or tints differ. Genos compares the encoded
words before sharing a tree. The mesh field reserves up to 12.5% for
growth, capped at 16 MiB when the allocation grows.
Each layer keeps a static tree and a smaller tree for objects that have
moved or changed visibility. The first change removes the object from
the static tree. Later poses update the moving tree without rebuilding
the region. Both trees refer to the same resident mesh triangles.
A geometry change resets membership. With `GENOS_SCENE_DELTA=1`, check
for `static rebuild=false` during continuous motion. The presented sun
test above moves a panel across the light path repeatedly before hiding it.

Moving draws each keep one local mesh root. Median splits keep their tree
size stable while the visible count stays fixed. A change in tree size
used to shift the following detail layer and upload about 9.8 MB on a
pump rotation. Check with `cargo test -p genos-render --lib animated_clusters`.

For a regional Play benchmark, start the ordinary player session. A
scripted vehicle preview can omit animated props elsewhere in the world.
In Assault Element run
`GENOS_GPU_TIMES=1 GENOS_SCENE_DELTA=1 ./editor --size 2494x1376 --drive '{"do":"command","id":"play"}'`
from the game root. Check the field report in `lighting.cone_stats` for
fine bricks and ground samples before measuring a minute of
`capture.timing`. Record the sun and camera because Play randomizes the
initial time of day. Inspect `field delta runs` for upload spikes while
the moving mesh count stays constant.
The renderer retains a CPU copy of the mutable field records for comparison.
It uploads the trees in batches when geometry or the buffer layout changes.
Use `GENOS_SCENE_DELTA=1` to inspect the bytes sent after a pose change.
Check `vk_traffic_rate` at frame 100 for large maps. Sending each tree
separately caused about 22,000 buffer allocations during startup on a regional map.

## Turning in a landscape

After five steady frames the renderer walks the current landscape once.
Only frames without visible geometry uploads can prefetch. Each batch
allows 32 MiB of source vertices and checks elapsed time after each mesh.
It stops at 7 ms or when the view changes. The renderer leaves 128 MiB
above the device reserve and checks the frame budget before each batch.
Prefetch requires a full batch of room within the first quarter of the
off-camera cache. For example, a 256 MiB cache with 48 MiB already
retained has only 16 MiB left for prefetch, so the next batch waits.
Copies share the graphics queue with drawing. A copy fence protects the
staging buffer and command pool until the upload completes.

Each heap sample includes the pages already on the GPU, including those
waiting for the last draw to finish. Subtract other allocations from the
heap ceiling to find room for geometry. If usage enters the reserve, trim
the farthest cached shapes until the remaining shapes fit. Reuse that
estimate until the next sample so a single deficit is charged once.

A small mesh mirror keeps its base material. A live reflection needs a
projected bounding rectangle of at least 256 pixels excluding scissor
padding. At higher resolutions the minimum grows to the square of
one sixty-fourth of the viewport height, rounded down before squaring. A live mirror replays the world and
prevents single-view batching, even when only a few pixels are visible.

To check retention, hold the camera still until the initial uploads finish.
With `GENOS_GPU_TIMES=1`, turn through 360 degrees twice and reverse
direction. Compare `gpu_shapes` cumulative `uploaded_bytes` across turns
and `RENDER_US` phases with `capture.timing`. A prefetched page used to
start at the world origin, so a distant camera dropped it on the next frame.
Run `cargo test -p genos-render --lib a_prefetched_distant_chunk` to check
that turning keeps it and travel releases it.

Wayland uses a separate presentation queue when the graphics family has
a spare queue. At most one present is pending. In this mode `present` times
enqueueing, `submit` includes any wait before the next image acquisition,
and the frame counter advances on enqueue. Captures present synchronously.
Run `cargo test -p genos-render --test swapchain_recreate -- --nocapture`
on a device that logs `dedicated Wayland presentation queue` to check resize.

## Transient defocus

`Renderer::set_defocus` controls scene softness on the current view. Read it back with `Renderer::defocus`.
Values above zero replace the edge filter with a square blur in the display resolve.
Values up to one blend in a seven-tap-wide filter. From one to two, the filter grows to thirteen taps per axis. From two to four, the same taps spread out and rotate to cover a wider area. The overlay stays sharp. Zero returns to the selected antialias mode.
The resolve supports 8-bit and 10-bit packed display formats. Floating-point scRGB bypasses it.
Run `cargo test -p genos-render --test gate_presented transient_defocus -- --nocapture`
to compare horizontal edge contrast before, during and after the effect.

## Window performance counters

The [project editor](project-server.md#native-settings) opens its renderer
with `Renderer::open_with_metrics` so the Performance panel can read
`gi_metrics_samples` without setting a process-wide flag. Agent captures
and other windows keep their own metric configuration.

## Static plant batches

Terrain import uses [World::add_terrain_plants](../../crates/render/src/landscape/plants.rs).
Each placement adds one bounding box to the landscape shadow tree.
All placements in a batch share the local triangle tree. This keeps
the number of world boxes independent of leaf count.

For small previews, call `World::refresh_plant_shadows()` after planting or
removing batches. Flora Studio traces the tallest 2,048 placements at least
0.5 m high, sharing each mesh across placements. The shadows follow the
sun and use the resting shape of the plant. Wind only moves the visible leaves.

[World::add_plants](../../crates/render/src/foliage/plants.rs) stores a unit-height, vertex-coloured mesh
and 1 to 65,535 placements with root, uniform scale and yaw. Each variant owns a surface slot.
Remove the objects and restore the surface mark to release the placements. The
[geometry viewer](geometry.md#instanced-comparison) exercises this path.

The CPU path checks batch and placement bounds against the view. Binding 8 carries the visible transforms.
The high bit of `ids.w` identifies a rigid plant palette. Each record holds root XYZ and scale in the first vector,
then cosine and sine of yaw in the second. Both main vertex shaders use the upper 16 bits of the Vulkan
instance index for the draw record and the lower 16 for the placement. Grass still uses the low byte for stems.

A reflector keeps the whole batch for secondary views. Portal views skip these batches because their shader
has no placement buffer. These static meshes supply no GI casters, individual object IDs or portal geometry.
Both depth and colour apply the same wind bend.

With `PlantCulling::Gpu`, the CPU selects LODs, admits meshes and builds a
[terrain skyline](foliage.md). The GPU keeps one 64-byte placement record per
plant across all LODs. Replacing a family refreshes these records after both
frames retire. Each frame uploads placement IDs, camera and wind parameters,
the skyline and draw metadata. [Compute](../../crates/render/shaders/plant_cull.comp)
classifies 128 plants per workgroup, scans counts per draw, then writes the
visible transforms in planting order into a reserved suffix of binding 8.
Barriers make counts available to indirect draws and transforms to vertex
shaders. Only captures wait for a CPU copy of the counts.

In `Gpu` mode the opaque depth and colour passes reuse the same indirect commands. The
depth shader needs only vertex positions. Each batch respects the device's
[draw limit](https://docs.vulkan.org/spec/latest/chapters/limits.html).
Without multi-draw support the renderer issues one command at a time.
Missing indirect first-instance support, oversized placement or dispatch
counts, textured or transformed plants, reflections and unsupported views
use CPU packing. See [capture counters](geometry.md#plant-visibility).

## Plant depth pyramid

`PlantCulling::HiZ` adds current-frame occlusion to the indirect plant path.
First draw opaque depth, including plant batches with at least 96 triangles
per mesh. Small meshes wait for the resulting depth test. This split only
chooses which objects can hide others. Every surviving instance keeps its
original mesh, wind and LOD. There is no previous-frame depth dependency.

[Compute](../../crates/render/shaders/plant_hiz.comp) reduces the stored
D32 attachment to maximum depth over 4 × 4 and 16 × 16 pixel tiles. Each
16 × 16 tile takes 68 bytes per frame in flight. At 2560 × 1440 the two
pyramids together occupy 1,958,400 bytes. Each flight binds its own depth
view after swapchain acquisition. A fifth compute storage binding is
required for the pyramid.

The [visibility test](../../crates/render/shaders/plant_occlusion.glsl)
projects the padded plant bounds separately for the main view and lens.
Both read the same depth attachment because the masks are disjoint. Each
tested tile must lie strictly in front of the nearest possible plant depth.
A coarse tile that overlaps the edge can descend to the finer tiles.
The clear value of one preserves gaps. Bounds crossing the near plane,
uncertain projections or rectangles spanning more than 13 tiles on either
axis keep the draw. Compute rewrites the indirect commands and palettes
after the early depth reads finish. The next pass loads depth, draws the
surviving small meshes into it and shades both groups.

Run `cargo test -p genos-render --test gate_presented hiz_keeps_plants_visible_through_a_gap -- --exact --nocapture`
on a compositor. A plant panel hides one plant beside a narrow gap.
The test compares presented masks with `Gpu`, checks that the hidden
draw disappeared and removes the panel to catch stale occlusion.
The `gpu_plant_hiz` knockout keeps the image but fails the submission check.

## Skinned crowds and distant scenery

In opaque views with at least 256 draws, rigid scenery beyond 32 metres
and four times its largest half extent can join the skinned batches.
Near geometry stays in the depth prepass. The distance check selects
the rendering path. Only a fully obscured bound can fail the depth test.
Height materials expand the bound to include displaced surfaces.

The renderer groups eligible draws by buffer page, vertex range and
index range. It binds each page before issuing its indirect commands. One compute workgroup
per range copies the surviving instance records into a separate part of
the current frame buffer. Each instance still selects its own material,
bone palette and correctives. The GPU writes one indirect command per
range. Wireframe, reflection and native scope views use direct draws.

With at least 16 candidates in a supported opaque view, the compute pass
checks each world bound against this frame's opaque depth pyramid. A box
crossing the camera or covering too many tiles stays visible. The pyramid
can serve both vegetation and soldiers in one frame. Culling saves raster
work after CPU animation and palette preparation.

Use `Renderer::set_skin_draws_enabled(false)` for a direct comparison.
`Renderer::skin_draw_stats()` reports candidates, batches, indexed batches
and pyramid use. Visible counts require a readback frame. Run
`cargo test -p genos-render --test skinned_regions` to compare coverage
with a wall hiding half of a batch.

## Returning from a preview

Call `Renderer::set_preview_world(true)` before drawing a separate preview and
pass `false` when returning. With enough reported heap space the renderer keeps
one set of scene textures and streaming state. It checks the material keys on
return and drops the saved images under pressure. The last visible scene mesh
pages can use up to one eighth of the usable budget, capped at 768 MiB. A preview
without mesh fields or terrain overwrites only the header of the existing field
buffer. The next scene draw restores the header or repacks a changed layout.

## Texture upload pressure

Each transfer shares the free device budget after the configured reserve.
The streamer checks the sum of the new mip bytes against that space, even
when a slow frame triggers the starvation rule. Devices without a separate
host staging memory type also reserve room for the staging copy. A refusal
keeps the current mip visible and retries when the budget permits. The
renderer refreshes the heap reading after a transfer. The limit covers mip
payloads. Vulkan allocation padding, minimum fallback pages and the sampled
atlas itself still require space.

A teleport can expose a large atlas at full resolution after a distant
view needed only its smallest level. After 30 frames without an admission,
the nearest requested texture can load its next level even on a slow
frame. Small levels of that same texture can share the transfer up to
256 KiB total. Larger levels still consume the whole exception. Each
level must fit the remaining heap and staging allowance.

Run `cargo test --locked -p genos-load teleport_recovers` for the
4096 × 18600 atlas case. Previously a 245-frame run above budget ended
at mip 7. Confirm actual presentation with the `texture_stream` line
in the renderer probe. For a settled full-resolution colour atlas,
`wanted=0 resident=0 shown=0` should agree. Check the rendered frame
as well, since residency alone cannot establish what was drawn.

## GPU memory diagnostics

Standalone games write a snapshot to `game.log` at startup and every ten
seconds during play. Look for `gpu frame=`. Compare `usage_bytes` with
`budget_bytes` to see the headroom the driver reports. Each row below the
snapshot groups device-local allocations by source file, line and resource.
Sites below 1 MiB share the last row. Together the rows sum to `local_bytes`.

The mesh field uses `field_bytes` of `field_capacity`. The capacity and
`mip_bytes` already appear in the allocation rows. Adding them again would
double count the mesh field and streamed mip pages. For a comparison, use
the same camera path and let the scenery cache warm up before sampling.

The [editor session log](editor/README.md#session-logs) includes the renderer's
stderr. Search for `gpu_memory` and `gpu_allocation_failed`. The renderer
samples at the first present, every 300 presents and before teardown.
Each sample includes the frame number and Unix time in milliseconds.

- Vulkan reports the process usage and budget across device-local heaps.
  Headroom is the remaining budget. These fields say `unknown` without
  `VK_EXT_memory_budget`. Capacity alone cannot tell you what is available.
- `local_bytes` counts live allocations on device-local memory types.
  The device, upload and readback counters divide that total by purpose.
  `parked_local_bytes` counts blocks held for reuse separately.
  `live_bytes` and `peak_live_bytes` cover all memory types, including host memory.
- Compare samples from the same view over time. If usage grows while local
  and parked bytes stay flat, check driver allocations outside the tracker.
  A lower budget can also reduce headroom.

Transfer buffers retain enough space for the largest upload in each
command slot. They prefer coherent host memory so a large scene load
leaves device memory available for shader inputs. On devices without a
separate host heap they use any compatible coherent memory. To check
this on a discrete GPU, compare `local_upload_bytes` after loading the
same scene and count allocation retries while turning through it.

After a driver memory error, `gpu_memory_retry` reports the result of
the retry after Genos releases parked blocks. Zero means success.
If an allocation attempt fails, `gpu_allocation_failed` identifies the
request size, resource, memory type, flags, source location and Vulkan result.
A fresh sample and the eight largest live allocations follow.
The renderer can still recover through a fallback memory type or texture
eviction. Check the editor error and exit code to identify a fatal failure.

Run `cargo test -p genos-render --test material_stream an_out_of_device_memory_retry_frees_device_memory -- --nocapture`
to see a 4096-byte texture failure with `result=injected` and successful recovery.
This check uses the renderer's failure injection before memory type selection.

## Shader builds

The build uses `glslc` and `glslangValidator` to compile the shaders. The
generated `shaders.rs` embeds each SPIR-V file by its name in the same
directory. The game can run without the shader compilers or loose shaders.

On Linux, check a build path that contains backslashes and spaces.

```sh
cargo check --locked -p genos-render --target-dir 'target/C:\Users\Game Dev\target'
```

Inserting an absolute Windows path into a Rust string used to fail on
the `\U` in `\Users`. This check exercises the generated Rust. Run the
game on Windows to check the native window and Vulkan driver.

### Allocation and reuse follow-ups

Use a repeatable walk, sprint and turn around the Long Rise FOB in Assault
Element. Record the first lap separately. At 1280×720 on an RTX 4070, the
renderer uploaded 2.94 GB of shape data through frame 1,500 and just 10.1 MB
more through frame 8,100. A trial with a 1,024 m radius uploaded 2.86 GB in
that second interval. Frame timing changes the route slightly.

1. Measure which allocations reach Vulkan. Compare changes in `driver_allocs`,
   `driver_frees` and `reused_allocs` per lap alongside `parked_local_bytes`,
   upload bytes and frame times at the 95th and 99th percentiles. Break misses
   down by resource, memory type and size before choosing a pool to change.
2. Check whether the same blocks are freed and requested again as the budget
   fluctuates. The parked pool in `gpu/traffic.rs` matches exact sizes and
   types up to a combined 256 MiB. Try trimming cold blocks as headroom falls
   and waiting for sustained recovery before expanding the mesh radius again.
   Keep visible geometry resident and test turns across both thresholds.
3. If staging allocations dominate, try a mapped ring and reuse each range
   only after its transfer fence signals.

Repeat with a 4 GB card, a slower PCIe link and without
`VK_EXT_memory_budget`. Track transient peaks during growth and resize.
The highest sampled process usage was 3.72 GB at 1280×720 and 5.15 GB at
3440×1440, with about 1.2 GB of geometry in both runs. Measure lighting and
other resolution-dependent allocations separately. Samples every 300 frames
cannot establish a 4 GB ceiling.

## Display-free capture

`Renderer::open_offscreen(width, height)` creates a Vulkan device and
render targets without a native window, surface, presentation queue
requirement or swapchain. Draw with readback enabled to obtain BGRA
pixels. Presentation is unavailable. Each renderer owns its temporal
history. The [project server](project-server.md#capture-a-view) bounds
resident views. Run `cargo test --locked -p genos-render --test offscreen`
for resize and readback without either display.

## Startup

`Renderer::open_with_overlay` presents the opening rectangles using the
ordinary raster and overlay pipelines before lighting startup. An empty
overlay preserves the scene runner's initial clear. The opening submit
waits for its own fence before reusing the vertex buffer. It leaves the
scene draw count and temporal history untouched.

The renderer builds independent lighting and cone compute pipelines in
groups. Up to four compilers, including the calling thread, share the
device's internally synchronized Vulkan cache. They publish the handles
together on success. A failure releases unpublished handles. Timings in
`pipeline_times()` follow registration order and may overlap. The
[cache and startup logs](debugging.md) distinguish compile times from
the elapsed launch time.

The launch preset and live scene use the same effective lighting settings.
The cascade and reach group is built when the full world cache is first
allocated. The direct pipeline is built when direct lighting or GI first
requires it. Both groups survive mode changes. Run
`cargo test -p genos-render --test lighting_frame lighting_pipelines_build_quickly`
on a compositor to exercise creation and reuse across a mode switch.

### Prepare a destination behind a loading screen

Present the loading picture first. Pass the destination world and the
actual arrival camera to `Renderer::prepare_scene`. Keep the handle until
the game chooses to reveal the scene.

```rust
renderer.present_loading(&loading_rectangles)?;
{
    let mut loading = renderer.prepare_scene(&world, &arrival);
    loop {
        let _ = window.pump();
        if loading.poll()? {
            break;
        }
        // Optional for an animated screen, using the current picture size.
        // loading.try_present_pixels(width, height, &bgra)?;
    }
}
renderer.draw(&world, &arrival, false)?;
```

Poll once per event loop tick. Keep the usual event pacing and quit checks.
A busy poll skips the optional image upload so a continuously animated
loading screen cannot starve the destination. Dropping the handle cancels
the request. Start another after a resize,
camera change or world edit. The handle borrows all three inputs, so the
game cannot accidentally reveal another target using an old readiness flag.

Each poll checks live GPU fences and submits at most one hidden draw.
A busy worker can finish without repeated GPU draws. The render thread
still packs the world, records commands and can incur driver setup costs.
The API does not load assets into a world or run a second game simulation.
Hidden draws update renderer caches and history without acquiring a
swapchain image. Only explicit loading images and normal draws present.

Readiness requires a completed destination draw with no visible geometry
deferred by the build budget. Materials have their base pages. Finer
mips and offscreen geometry keep streaming. Cone lighting waits for the
destination's fine field, initial visibility and relighting. Shadow queries
use the software trees if hardware acceleration is unavailable or fails.
This is the first usable frame. Progressive filtering can continue.
Run `cargo test --locked -p genos-render --test scene_preparation` to check
cancellation, retargeting, the loading image count and the reveal.

## Intent

One Vulkan path serves Linux, Windows, and macOS. macOS uses MoltenVK. The renderer loads the platform Vulkan library directly (`libvulkan.so.1`, `vulkan-1.dll`, or `libvulkan.dylib` / `libMoltenVK.dylib`). It does not use `ash`, `wgpu`, or `vulkano`.

`Renderer::draw` uploads new shape blocks and lamp parameters, then submits GPU lighting and raster. A normal submit does not wait for that GPU work. The caller does not build the field and does not pair lamps with objects. The engine keeps the field while the lights and the occluders stay the same. The engine keeps each shape block while a draw still uses it.

The GPU holds the resident shape pool. The CPU keeps offsets and counts
and releases pending vertex and index data after upload. Instances with the same
geometry key share one vertex range. Particles and the overlay use separate
buffers. The renderer admits visible shapes first. A turn can reuse the GPU
range of a nearby shape without another upload.

On a cache miss, rigid meshes check recent vertices at the same position.
Skinned meshes check all vertices after bind-pose morphs. The terrain worker
packs each inset patch once. All three paths compare all 64 bytes before
sharing a vertex. This preserves UV seams, hard normals, colours, weights,
corrective joints and the coarse terrain surface. Indirect plant draws
keep a separate key and use one vertex per corner.

When the new block is smaller, it holds vertices followed by local
32-bit indices in the original triangle order. Depth, colour and reflection
draws skip hidden triangle ranges in this same order. The vertex and index data stay
on the same page for the lifetime of the block.

The renderer can reuse shapes out to the terrain horizon during a turn.
An off-camera shape leaves the cache when the camera moves more than
1,024 m from its last view and the shape is also more than 1,024 m away.
The renderer measures shape distance from the eye to the nearest point
on the object bounds. When space is limited, previously drawn shapes
take priority over speculative uploads. Each group keeps the nearest
candidates first.

The maximum radius is the larger of 1,024 m and the terrain horizon.
The cache can use the space above the Vulkan reserve plus the space its
active pages already occupy. It reaches full radius at a quarter of the
heap budget. Below that point, halving this space quarters the radius.
At the reserve the cache empties. The renderer frees empty pages after
outstanding draws finish.

The scene budget limits the combined size of visible shapes, cached
shapes and particle images. The renderer indexes visible blocks by key.
It budgets cached blocks against the packed vertex and index sizes once
the visible blocks are ready. Off-camera blocks may use up to 1/32 of the
device budget after headroom, capped at 256 MiB. Visible geometry has
first claim on the scene budget and does not count against this cap.
Partly occupied pages can hold more bytes than the retained blocks.

Each `gpu_shapes` log entry gives the radius in metres and pool statistics
before that frame's transfers.

- `live_bytes` includes `cached_bytes` for off-camera shapes.
- `shared_bytes` counts vertex data that repeated instances share.
- `span_bytes` includes gaps in the logical address space. `capacity_bytes`
  counts the allocated bytes across active pages.
- `pages` counts active buffers. `added` counts new buffers this frame.
- `indexed_corners` and `indexed_vertices` count original corners and stored
  vertices across resident indexed meshes. Each shared block counts once.
  Hardware vertex shader invocations also depend on index order and caching.
- `uploaded_bytes` counts cumulative CPU-to-GPU vertex and index transfers.
  Subtract two samples to measure traffic across a turn or a lap.

Run `cargo test -p genos-render --lib pool::indexed` to check exact seam
preservation across page growth. Run `cargo test -p genos-render --test skinned_regions`
for GPU readback of a hidden region and a morphed quad.

Run `cargo test -p genos-render --test material_stream -- turn --test-threads=1`
to check cache pressure, turns and travel. With a 64 km horizon and ample
space, a mesh 2 km away survives a turn without a second upload. Travelling
1.5 km out of view makes the renderer upload it again on return.

Each resident terrain patch has its own GPU buffer, sized for its vertices
and indices. Other meshes share buffers called pages. The first shared
page starts at 64 KiB. Later pages double up to 32 MiB. A larger block gets
a page of its own. Each draw uses the page and the local vertex offset.
Indirect plant batches end at page boundaries. New pages leave all resident
blocks in place, even when the old buffers would not fit twice in VRAM.

The renderer uploads new records in batches of up to 32 MiB. One transfer
can write to several pages. The pool merges adjacent free ranges on the
same page after outstanding draws retire. Empty pages keep their logical
address for reuse. The renderer frees each buffer after its last draw.
Partly occupied pages
can retain unused space. On allocation failure, the renderer releases parked
memory and retries the new page once.

Run `cargo test --release -p genos-render --test gate_presented shape_growth -- --nocapture`
to check the presented image across page growth, an allocation retry and
replacement of a card on the first page. The cards on both pages must
retain their pixel counts.

Particle image pixels stay in one resident buffer. The draw uploads those pixels when the image is first admitted or when the pixels change. A later frame can move particles, age them, or select another frame of the same image. That frame does not upload the pixels again. The per-frame write is the positions, the ages, or the frame selection.

The renderer uses cached texture projections first. It distributes the remaining triangle samples across workers for large views.

Shape blocks and particle images share one byte budget. Required in-view geometry outranks unused blocks and optional particle images. A new admit that would pass the budget drops unused blocks first. It then shrinks or drops the particle image. Geometry that fits on its own stays resident.

For sampled colour and normal atlases, the transfer image of each mip
with at least 1 MiB of source data can leave VRAM once the copy completes
and the sampled atlas holds the result. Genos waits for the transfer fence.
It keeps smaller fallback images and can restore a larger mip from the
source chain when the requested level changes. Uploads still need temporary
space. The streaming budget continues to account for logical mip levels.
Compare `material_page_bytes` with the `shown` level in `stream_probe`.

Texture mips use a second, shared account: `VramBudget` in `genos-load`, filled from `VK_EXT_memory_budget` on the device-local heaps every few frames (`Renderer::vram_budget`). The texture target is what remains after reported non-texture bytes and the headroom. `Renderer::set_heap_budget_override` replaces that queried `heapBudget` and `heapUsage` for the next frames; `None` returns to the device query. `Renderer::material_stats` is those counters for the frame: committed bytes, the texture target, refused uploads, evictions, thrash, holes, the admit rate, and the base frame time. MCP `get_material_stats` and the stress log read that. Lighting does not read it yet. A texture upload that returns `VK_ERROR_OUT_OF_DEVICE_MEMORY` is an error string `out of device memory`, not an abort. The retry goes through `allocate_texture`: it evicts the lowest-priority mip and frees that mip's device memory before allocating again. `Renderer::fail_next_device_allocs` makes the next device allocations return that error without calling the driver. `Renderer::device_bytes` drops only when that retry's free reaches the driver. Each loaded atlas is registered as a mip chain. `World::stream_textures` adds more chains after the colour and normal atlases; each names the object whose triangles supply distance and derivatives. The frame passes those into the streamer. All the draws that read the colour atlas (or the normal atlas) share its one resident mip, so its demand is the finest footprint of all its visible draws, and its distance is the nearest. The nearest draw used to set the demand alone: the editor viewer puts the soldier's five part maps in one colour atlas, and from the front a near part with large texels held the atlas at a coarse mip, so the torso and legs drew as square blocks (gate `atlas_stream`, guard `atlas_finest_draw`). `Renderer::stream_probe` is the probe: for each chain the wanted, the finest resident and the shown mip, and for each draw the mip that draw alone wants. MCP `get_material_stats` returns it as `stream`, and `genos-editor --frames` prints it after the last frame (`texture_stream` and `texture_stream_part` lines). Transfer submits copy staging bytes into a device-local mip image for the mips that are in flight, on the dedicated transfer queue when the device has one, otherwise the graphics queue's transfer support, then blit the finest resident mip into a device-local atlas. The frame polls the fence. The fragment shader filters each sample within its own rectangle. The RGBA path uses a linear blit to stretch the resident level to mip zero. Block images use their original mip. The atlas blit takes the resident page image and not the staging buffer. Before that blit the submit fills the staging buffer with zeros, then reads texel 0 back from the page image. A staging copy into the atlas cannot be that texel.

A profiled draw writes Vulkan timestamp queries around the GPU draw. The GPU time is that timestamp span. A fence wait is not the GPU time. `Renderer::draw` does not write timestamp queries. A stage with no GPU work has GPU time 0.

`World::from_scene` makes one object for the floor, one for each wall, and one for each solid. Extra objects include meshes, terrain, particles and shaders.

`DrawKind` is the set of draws:

- `Fixed` is the floor, a wall, or a solid from the scene.
- `Mesh` is a triangle list plus a column-major pose. Optional object-space normals and texture coordinates ride with the vertices. `surface` indexes a material in `World::surfaces` (colour and normal atlas rectangles, and an alpha cutoff). Empty texcoords and `surface: None` keep the vertex albedo. Replace the pose each frame to move the mesh.
- `Terrain` holds a triangle patch, a surface index and a blend weight. Its bounds must cover both levels.
- `Particles` are cards. A card can face the camera or yaw by an angle. `lit` multiplies the base albedo by world light. `emission` adds that card to the one ground fire term. An image is a loaded texture or one texture-map frame chosen from the particle age. Density above zero is still one fog card.
- `Shader` is `ShaderSpace::Mesh` or `ShaderSpace::Screen`. A mesh-space shader can carry a `Displacement` height map. The map builds a grid. A screen-space shader is recorded and is not drawn over the scene yet.

`hidden` skips raster. `in_view` skips raster when the bounds miss the camera frustum. `affects_light` set to false also removes that object from the light scene.

Each box face and each cylinder side is lit from a point just outside that face. One sample at the center of a wall lights the back face. Do not return to that sample.

Lighting is described in [Lighting](lighting/README.md). The raster writes a G-buffer; the lighting passes (`shaders/lighting_*.comp`) light it and compose the colour image.

### Foliage

[Tree and strand draws](../../crates/render/src/foliage.rs) keep bind geometry resident. Trees use the skin palette for joints. A new cut rebuilds the bind geometry at the contact plane and leaves the stump on the parent. A fixed field groups up to 32 patches per draw. Moving fields reuse one slot per patch. On individual blades and plain strands the first joint index selects four offset records and the weights interpolate the bend. Both vertex passes use [the same deformation](../../crates/render/shaders/strands.glsl). Packing copies each palette once, after visibility and shape admission. The [landscape grids](foliage.md#flight-over-a-painted-landscape) use four guides per patch on the two closest levels. All farther levels share one 32-byte wind record in binding 8 when wind is active.

[Tuft draws](../../crates/render/shaders/grass_tuft.glsl) keep one triangle per anchor in the vertex pool. One instanced draw expands all anchors in a patch. The low byte of the Vulkan instance number selects a stem and the high bits select the instance record. Depth, colour and mirror passes use the same numbering. The separate portal shader retains its original indexing and does not expand vegetation. A distant tuft uses a one-based wind offset with zero joint count. Zero offset means calm air.

[Meadow geometry](../../crates/render/src/foliage/meadow.rs) uses a species code, a canopy colour index and a stable fade phase per blade. The stem and seed head fade together. As the view widens, blades take on the [mean colour of their stand](../../crates/render/shaders/grass_palette.glsl). The terrain underneath uses the same world-space pattern and palette. Plain hair and fur ribbons keep their supplied colours.

Painted terrain shares a [spatial index of brush discs](../../crates/render/src/world/grass_cover.rs) in binding 8. The first visible overlapping patch uploads it. A zero skin count and a one-based offset let the fragment shader look up the most recent stroke. The [cover shader](../../crates/render/shaders/grass_cover.glsl) filters detail by the projected pixel footprint. Across the outer 45% of the brush radius, up to 6 m, the tint fades with the local moisture and grain. The terrain material adds its grain and relief after this blend, including under dense blades. The stroke still wins over earlier strokes throughout its footprint. See the [foliage checks](foliage.md#probes-and-checks).

Each branch bounds its descendants using the polygon vertices or
circular brush extents. The last edge stores the polygon bounds in
the space after the strip masks. The [paint lookup](../../crates/render/shaders/grass_mask.glsl)
rejects points outside that rectangle before reading any edge masks.
The inward fade uses the original brush radius. Check concave outlines
with `cargo test -p genos-render --test gate_presented grass_polygon`.

The [terrain material cache](../../crates/render/src/world/grass_cover/material_cache.rs) keeps the winning paint and its layer range for uniform 4 m squares in a 256 m window. It moves with the runoff grid. A square that may cross a blend or overlap a newer brush falls back to the stroke tree. For polygons with at least 16 edges, each of 32 horizontal strips lists the edges that can affect parity or blending. Pixel footprint, procedural weights, deposits and wetness still update at shading time. Run `cargo test -p genos-render --lib grass_cover` to check the cache.

### Landscape instances

`World::add_landscape_instances` returns a source instance and draw index
for each draw. Large landscape primitives are split into 256 m cells using
the first vertex of each triangle. Each draw has at most 43,690 triangles.
The importer keeps glass, mirrors and per-corner occlusion charts intact.
The [terrain stream](terrain.md#static-scenery)
uses the mapping to switch every material of a broken piece together and
move the visible bounds with the falling shell. Run
`cargo test --release -p genos-scene-program terrain_damage` to check the
packed draws before and after a break, collapse and reset.

### Height on nearby surfaces

[Terrain detail](terrain.md) and [opaque glTF height maps](loading.md#limits)
use the same linear alpha convention. Set the span with
`Surface::set_height_span_mm` or the asset fields. A span of 24 mm puts
black 8 mm below the mesh and white 16 mm above it. Allow enough clearance
when two surfaces overlap.

The [frame packer](../../crates/render/src/pack/relief.rs) subdivides static
mesh and terrain edges near the camera. It caches the result per 25 cm
camera cell. The finest target edge is 3 mm. Spacing increases
more quickly beyond 20 cm from the cell centre. A draw can add up to 600,000
vertices. If it exceeds that budget the packer retries at coarser spacing,
then falls back to parallax. Skinned draws retain parallax.

When the camera overlaps a large patch, the packer also checks each
triangle’s bounding box. If every box is outside the refinement radius,
the GPU keeps the original patch. The minimum gap tells the packer how
far the camera can move before checking again. Changing the geometry
or its transform invalidates that result.

Moving between cells can leave temporary gaps in a page. New blocks
can reuse those gaps once the previous draws have retired.

Both vertex passes sample the resident colour atlas. Displacement is full
through 0.65 m and fades into parallax by 1.25 m. The depth buffer and silhouettes
follow the displaced surface. Collision and shadow casters retain the original
triangles. Landscape sun rays start above the original mesh in recesses.
Check the silhouette with
`cargo test -p genos-render --test gate_presented height_changes_the_silhouette -- --nocapture`.
A uniform white ridge must extend farther at 120 mm than at 48 mm. A change
in texture coordinates alone leaves the outline fixed.
Run `GENOS_KNOCKOUT=detail_height cargo test -p genos-render --features knockout --test gate_presented height_changes_the_silhouette` to reproduce the failure.
On lavapipe the three edge columns stayed at 210 instead of 210, 213 and 219.
The assertion must include `(guard detail_height)` so `scripts/ci-gate-knockout.sh` can distinguish a fixed outline from a setup failure.

### Distant texture detail

A sharp texture near the camera can keep the entire atlas at full resolution. A single screen pixel on a distant surface may then cover hundreds of texels. A narrow stripe sampled at just one point can flash between white and dark as the camera moves.

When an RGBA colour or normal page changes, the graphics queue builds smaller levels for that atlas. Each linear blit reads the previous level. Transfer barriers order the clear, publication and blits.

For opaque RGBA8 materials the glTF importer stores tangent XY and its squared length in the normal atlas. The mip filter averages both. The difference between the mean squared length and the squared mean measures normal variation. The shader adds one eighth of that variation to roughness. A uniform slope keeps its original roughness.

When an opaque glTF visibility map shares the normal map's first UV set, sampler and dimensions, both fit in one lookup. The blue byte holds blocked light. Open texels contribute twice the weight of fully blocked texels to the average direction. The alpha byte combines roughness with the weighted squared length. Both G-buffer paths decode the average direction and the variation after filtering. Cone resolve and fill read visibility from the existing seven G-buffer bits. Separate UV charts and alpha cutouts retain their own lookup. Transparent neighbours must not reduce an opaque leaf's visibility. Native mesh colours already include occlusion, so their visibility only weights the normal. Cooked BC5 maps and finish layers keep their original formats.

Run `cargo test -p genos-render --lib gltf_draw::tests` to check opposing normals, filtered visibility and the independent chart fallback. Run `cargo test -p genos-scene-program --features mesh --lib packed_occlusion` for native map packing. Run `cargo test -p genos-render --test gate_presented landscape_occlusion_map -- --test-threads=1` to check that direct light stays constant on both packed and independent charts while bounce changes.

The shader filters opaque colour, terrain grain and packed normal, roughness and occlusion maps. It estimates the long and short axes of each pixel in texture space, including diagonal views. It blends adjacent mip levels across the short axis and samples along the long axis. Each tap stays within the material rectangle. Filtering stops before the shorter side of the rectangle drops below four texels.

The live visibility pass uses a linear sampler for a bilinear tap only when both image formats support it and the four texels are contiguous in the physical atlas. It clamps the footprint to the material before sampling. Cross-strip taps still fetch individual texels. Alpha tests and height tracing use the same explicit footprint as the visibility pass.

Plant and rock shaders share a local table of noise corners at the end of the shading uniform buffer. Its 1,008 planes hold the four XY corners of a cell. Adjacent planes provide the two Z slices. The table and the 224-byte camera prefix fit in 16,352 bytes. The GPU updates only the camera prefix on a view change. The same cubic filter and derivatives apply on both sides of the table boundary. The terrain and ground-cover paths use the original world-coordinate hash. Bark, blade and rock detail skip octaves whose entire contribution has faded to zero.

`MaterialSettings::anisotropy` limits the sample count. Choose 4, 8 or 16. The default is 8. Block-compressed images still have only the resident level. Height tracing and alpha coverage use the resident level so depth and shading agree.

Run `cargo test -p genos-render --test gate_presented anisotropic_normals -- --nocapture`. On a panel compressed along one axis, the normal view must preserve stripes across the other axis at the default setting. At 4× the wider footprint should reduce contrast. At 16× the stripes should be clearer than at 8×.

Run `cargo test --release -p genos-render --test gate_presented minified_stripes -- --nocapture`. A second draw holds the atlas at mip zero. A 4 mm camera shift used to change a presented stripe pixel by 192 levels. Check the logged range and maximum change. Set `GENOS_KNOCKOUT=atlas_minify` and add `--features knockout` to reproduce the fault. The tests in `material_filter` and `atlas_stream` cover magnification, material demand and the linear stretch.

### Terrain transitions

A [terrain patch](terrain.md) carries two samples per corner at the same X and Z.
The depth and G-buffer passes share `shaders/terrain_morph.glsl`.
At blend 0 the patch shows its fine height, normal and linear color.
At 1 it shows the coarse surface. Both samples fit in one 64-byte vertex.
The coarse height uses a float. The other coarse channels use 16 bits each.
A weight change updates only the instance. The resident shape keeps its key.

The terrain shader projects a shared detail map in world space.
The four grain bands start at a 4 m repeat and increase by a factor of 5.3.
With mip filtering, the shader keeps the first repeat within 16 m of the eye.
It allows a gradual switch from 16 to 48 m if the pixel footprint needs
coarser grain. Each subsequent switch uses the same range of four to twelve
repeats of the current band. This keeps a grazing view from enlarging nearby
ground features. Without mip filtering, the footprint alone controls the blend.
Both the regional mesh and its insets request the mip for the widest band
at the nearest patch bound. Using only the shortest repeat blurred the atlas
into patches and left diagonal stripes in aerial views.
This avoids a triangle scan. The estimate ignores slope and foreshortening.
Use `render.get_material_stats` to compare the requested and visible mip.
The texture budget excludes the terrain vertex buffer.

Run `cargo test -p genos-render --test gate_presented terrain_morph -- --nocapture` on a compositor.
The gate reads the silhouette, color and normal at both ends and halfway through the blend.
On a 320 × 180 lavapipe frame, the upper edge moved from row 94 through 76 to 57.
The blue channel rose from 0 through 128 to 255. The encoded normal Y fell from 255 through 242 to 204.

### Terrain depth

High viewpoints exposed speckles where nearby depth values rounded to the same number. For a perspective [terrain view](terrain.md#camera-residency), `World::projection` measures the clearance to the nearest visible object bounds. It advances the near plane only within that empty space, allowing for the longest corner ray. Other scenes and parallel projections keep their usual near plane.

At ground level, a road stripe 22 mm above the pavement broke into triangles 21 km from each horizontal axis. The matrix lost the small depth difference when it combined large world coordinates. Both raster passes now [subtract the eye before projection](../../crates/render/shaders/scene_projection.glsl) for perspective terrain views. They project the offset as a direction and add the original perspective depth offset. The G-buffer uses the same small coordinates for distance and shading derivatives. Terrain textures stay fixed in world space.

Run `cargo test -p genos-render --test gate_presented terrain_depth -- --nocapture` on a compositor. The test checks for dark gaps inside a white stripe and samples the dark road beside it. Some drivers keep the stripe intact even with camera-relative projection disabled. The test also crosses a white panel through a black one 32.768 km from the origin. The panels are 1 mm apart at each edge. The left sample should be black and the right white.

To reproduce the fault, set `GENOS_KNOCKOUT=terrain_depth` and add `--features knockout` before `--test`. Both panel samples then have the same depth ordering. This check covers close surface separation. The scene still stores positions as `f32` pending [ADR 0048](../adr/0048-64-bit-world-positions-camera-relative-rendering.md).

## Code

The crate is `crates/render`, package `genos-render`.

- `Renderer` is in `src/gpu.rs`. `draw_profiled`, `poll_gpu_times`, and `finish_gpu_times` record the draw's GPU time. The surface create is in `src/vk_platform.rs`. Wayland passes `wl_display` and `wl_surface` (`VK_KHR_wayland_surface`). X11 passes `Display` and the window id (`VK_KHR_xlib_surface`). Windows passes `HINSTANCE` and `HWND` (`VK_KHR_win32_surface`). macOS passes a `CAMetalLayer` (`VK_EXT_metal_surface`) and enables portability enumeration. The loader is `libvulkan.so.1`, `vulkan-1.dll`, or `libvulkan.dylib` / `libMoltenVK.dylib`.
- `Antialias` is in `src/aa.rs`. The filter commands are in `src/aa_gpu.rs`. The pass is `shaders/fxaa.comp`.
- `World`, `Object`, `DrawKind`, and `in_view` are in `src/world.rs`.
- Triangle positions are packed in `src/pack.rs`, and shape blocks are in `src/pool.rs`.
- `FrameMemory` in `src/budget.rs` counts those blocks and the particle image against one byte budget.
- The CPU particle step and the card builder are in `src/particles.rs`. Stage-1 GPU emit, simulate, and compact are `src/particle_sim.rs`, `shaders/particles.comp`, and `src/gpu/particle_pass.rs`. The keep pass draws them with `vkCmdDrawIndirect`. The CPU cards stay for the camera flame. The GPU path is off until `settings.particles` is enabled with a non-zero count.
- GPU lighting is `src/lighting_gpu.rs` and `shaders/lighting_*.comp`. `shaders/gbuffer.vert` and `gbuffer.frag` write the G-buffer. `shaders/overlay.frag` draws particle cards and the fallback picture before the lighting targets exist.
- `mesh::compose` and `mesh::tone` are the CPU direct-light checks the tests compare against.

- The picture clears to the scene's sky through the tone curve (black with no sky), so a pixel that meets nothing shows the light a ray that leaves the scene brings.
- `Renderer::take_light_builds` returns the GPU time of each light build that finished since the last call. `LightBuildTimes::passes_ms` holds the spans copy, world direct, world bounce and tier, in that order. A still scene in a settled tier runs no build and returns none.
- A wall draws its top face. A raised wall (`base` above 0) also draws its underside. A square solid draws turned by its `yaw`.
- Visible shapes share the smaller of the scene byte budget and the device-local heap budget after headroom. Each unique shape costs geometry bytes once. Each instance needs one record in the Vulkan storage binding. Slot zero holds identity and the draw encoding allows 65,535 more slots. Under pressure Genos admits ground first, then scenery, nearest bounds first within each group. It preserves the original draw order. Run `cargo test -p genos-render --lib nearer_props` and `cargo test -p genos-render --test gate_presented scenery_in_front` to check selection and ground coverage.
- Lamps, occluders and their grids are packed in the scene buffer tail. See [Lighting](lighting/README.md).
- Each light build reads its own copy of the scene. The picture reads the scene of the frame it draws (one buffer per frame in flight): its direct light, shadows, inside tests and near-field rays use the solids and lamps where it rasterizes them, while the bounce comes from the last finished build. A box that turned since that build never tests its own faces as inside its old pose (which left them black until the next build landed).

## Game use

```text
let world = World::from_scene(scene);
renderer.draw(&world, &camera, false)?;
renderer.draw_with_overlay(&world, &camera, &rects, false)?;
```

Each `ScreenRect` is a pixel rectangle. The draw places those rectangles after the world. The overlay does not test depth. The overlay does not write depth.

The renderer starts in `off`. The editor, Play and standalone games default to TAA. A project can override the mode through `Preview::antialias`. `Renderer::set_antialias` selects the next picture. FXAA is a luminance-edge pass on the scene color. It searches both sides of a luminance boundary together. Where one contrasting pixel lies between similar neighbours, it blends toward their average to reduce crawling on thin geometry. This can soften fine wires.

For closely spaced edges, FXAA samples five pixels across the dominant
edge direction. A stripe one or two pixels wide reverses the brightness
gradient within that span. The filter blends across such stripes, with
less weight at corners. A single monotone step keeps the usual edge
filter. This reduces flicker when a rib changes apparent width. A rib
that misses every pixel centre still leaves no colour to recover.

Run `cargo test -p genos-render --test aa_picture` to compare two-pixel
stripes, a one-pixel tip, a flat face and a silhouette with FXAA off and
on. In ae-world, frame the workshop downpipe beside LAND at 800 × 540.
Turn slowly along the side wall. Watch the distant ribs for alternating
dark dashes and check that the nearer ribs remain distinct.

Compare the same camera path with FXAA off to distinguish edge aliasing from changing illumination. The pass runs before the overlay. SSAA was removed with GI v1 (it drew through the v1 fragment shader); panel code 2 now selects FXAA. The overlay is drawn at the presented size after the filter. A switch back to `off` draws the unfiltered image. The filter keeps no history.

Set `object.hidden = true` to hide an object and keep its light. Push a `DrawKind::Mesh` and replace `pose` to animate. Push a `DrawKind::SkinnedMesh` with one bone palette in `World::skins` for GPU dual quaternion skinning (`skin_dqs.glsl`); only the palette changes per frame. Its `hidden` triangle ranges are skipped by the draw (the regions an equipped slot option hides), and its `morph` offsets go on the bind pose before skinning (the slot shapes); see [slot hides and shapes](slot-hides-and-shapes.md). A change of `morph` uploads the bind pose once.) Push a `DrawKind::Particles` to draw cards. `color` is the base albedo. Also set `lit`, `emission`, `face_camera`, `angle`, and `image`. Push a `DrawKind::Shader` with a `Displacement` to build a grid from a height map.

`World::add_gltf(&scene, &place, affects_light)` places a loaded glTF scene (`genos_load::load_gltf_file`): one `DrawKind::Mesh` per primitive per instance, posed by the node transforms after `place`. A textured primitive keeps its normals and texture coordinates. For a direct glTF import the raster multiplies the base-colour factor by each vertex’s linear `COLOR_0` RGB when present. White preserves the factor. This also works for `World::add_landscape`. The material mean used for lighting has no vertex tint. The colour atlas stores sRGB of the linear base texture. The G-buffer multiplies that by the instance colour. `direct_specular` (default off until the 4070 cost check) shades pixel direct with Appendix B `fresnel_mix`; readers still scale the stored base by `(1 − metallic)` for the Lambert bounce. `direct_specular=off` keeps the Lambert weight on direct irradiance. An untextured mesh keeps the diffuse mean and does not grow a lobe. An alpha mask, and blend treated as a cutoff of 0.5, discards in the depth prepass and in the G-buffer. A mesh with no texture keeps the mean diffuse albedo from `surface_mean`. That mean is the shared shade: base colour times (1 − metallic). The G-buffer and the world-space surface light cache multiply that albedo. They do not keep a second formula. `surface_mean` samples each map at its `texCoord`. The raster still fetches every atlas with `TEXCOORD_0`. Another set in the vertex layout waits on `crates/render/src/gpu.rs`, which the lighting branch owns. A placed mesh whose largest side is over 80 m is refused, so a centimetre import fails instead of blowing the world cache. With `affects_light` a mesh stands in as its bounding box, which also darkens the mesh itself, so models are usually added with it off. `add_gltf_traced` also bakes one SDF per mesh for the GI tracer. `genos-stress --gltf-at X Y Z SCALE --gltf FILE` does this from the command line. `SceneMesh::from_scene` gives the analytic scene as triangles for the CPU tracers.

For articulated models, `World::add_gltf_instances` also returns each source
instance index paired with its draw object index. Keep these pairs to animate
parts that share a material. Moving meshes can use `affects_light = false`
and supply [moving occluders](lighting/README.md#moving-occluders) for the
cone renderer through `World::moving_occluders`.

The camera steps a seeded emitter on the red solid. A stationary flame stays on that solid and animates in place. Embers and a smoke trail leave that flame. The fire light is at the center of the stationary flame. The draw submits those cards.

Open the renderer with the window display and the window surface. Call `resize` when `WindowEvent::Resized` arrives.

The camera calls `draw_profiled` in detailed profile mode. Basic mode and off mode call `draw_with_overlay`. The camera calls `poll_gpu_times` while a detailed frame runs. The camera calls `finish_gpu_times` before a detailed run exits.

## Limits

`Renderer::open` returns the renderer and a `genos_window::ShutdownPermit`. `Lifecycle::new` consumes that permit. Dropping the renderer any other way panics and does not call `vkDeviceWaitIdle`. The device is destroyed by the lifecycle. The seat thread dispatches during each driver call: the lighting resources (including the HDR post buffers and pipelines), the swapchain, the images and pipelines (including stream pages, transfer objects, and the froxel grid), `vkDestroyDevice`, the surface, and `vkDestroyInstance`. Each of those steps prints `lifecycle_phase=<name> ms=`. A submitted frame fence and a busy transfer fence are polled before those calls. A fence that is still up after 48 ms does not hold quit. `--lifecycle-block-ms` plants one extra wait inside that poll, with no seat dispatch, so the quit harness can fail a blocked drain on lavapipe.

There is no skinned clip player. A mesh animates only when the game writes a new pose.

A particle does not occlude. `affects_light` is not the lit flag and is not the emission flag. Emitting particles share one fire term. There is not one lamp per ember.

The stage-1 GPU buffer is a vertex-pulled quad, so a card is not in the G-buffer. When `legacy_bytes` is off the cards are drawn into an RGBA16F image and blended into the scene-linear target before bloom and AgX. The legacy shoulder draws them in the keep pass after the picture. The Low budget is 65536 particles and the two-flight stage-1 buffers, including both host compact mirrors, stay within 16 MB. Params, compact, the indirect args, and the timestamp queries are one set per frame in flight. The persistent ring is one copy; the next compute waits the previous compute's writes with a pipeline barrier. `sort` and `lit` are stored and are not passes yet. `half_res` is a deprecated alias. Depth collision samples the previous frame's scene depth when that knob is on. The scene pass discards depth otherwise. `fx.sort_ms` and `fx.overdraw_px` stay 0.

A screen-space shader does not run a custom program yet. Custom SPIR-V is not loaded.

The raster draws the opaque shapes' depth first, then shades with an equal-or-nearer depth test, so each pixel shades one opaque surface however many faces cover it. The depth prepass runs `depth_mask.frag` with colour writes off, so an alpha-tested hole is discarded before the G-buffer. The G-buffer uses early fragment tests, and a discard there would not punch the depth that was already written. Material atlases are storage buffers (binding 4 colour, binding 7 normal). Sampling repeats in 0..1. Clamp and mirrored repeat are not in the shader. A normal map perturbs the vertex normal with a screen-space tangent; the mesh does not store tangents. Lighting and raster are two GPU stages in one submit. The CPU does not wait between them. A normal draw does not stall on the GPU fence. There are two frames in flight. An acquire that returns out of date resets that flight's fence and does not submit. `read_earlier_frame` and `frame_fog_columns` wait a flight fence only when that slot still has a submit in flight.

### Native temporal antialiasing

In Play and standalone games, `Preview::graphics_capabilities` lets a project
check `Renderer::supports_dlaa()` before it handles input. The check requires
the [DLAA adapter](../../tools/native-aa/README.md#nvidia-dlaa), an NVIDIA
device with the required Vulkan extensions, a packed display format and
a successful NGX capability query. The renderer caches the query per device.
The first temporal draw still creates the feature and its image resources.
The x64 Linux and Windows [packages](packaging.md#package-nvidia-dlaa)
keep the adapter and NVIDIA runtime beside the executable. The standalone
loading screen credits the SDK when the adapter is installed.

Use `--aa taa` in the editor or `Renderer::set_antialias(Antialias::Taa)`.
TAA uses
two, four or eight centred projection offsets at display resolution.
Each frame samples one position. `taa` and `taa8x` select the original eight-position cycle.
At rest, `taa2x`, `taa4x` and `taa8x` give accepted history weights of 50%, 75% and 90%.
During motion the shader lowers history weight as each pixel moves farther
across the screen. Lighting retains distance and object IDs until the next
raster pass. When camera translation separates two depths by more than
half a pixel, the filter rejects mismatched history. Newly exposed edges
use a small spatial filter. When a camera cut or a new weather field
invalidates the entire image, the same filter uses only this frame's
neighbours. Tagged moving objects bypass the filter. Run `cargo test -p genos-render --test taa_motion`
to compare shrub detail during a pan and a strafe with the stationary view.
The renderer resets history when the mode changes. It reconstructs
camera motion from the G-buffer distance and the last submitted camera,
rejects disoccluded history by depth, and clips the cubic history sample
to the current colour neighbourhood. History holds packed RGB and distance
in two alternating GPU buffers (16 bytes per pixel total). The overlay
and particles draw after the resolve. Monitor `aa(Taa)` in `--gpu-times 1`.

History resets on a world or size change, a camera cut or a frame outside
the temporal path. Scopes own their jitter. Scopes, wireframe, diagnostic
views, orthographic cameras and defocus use the spatial path. Floating-point
scRGB skips packed AA. Tagged moving objects use current colour because
the G-buffer lacks previous skinned positions. Transparent surfaces have
no independent velocity and can leave trails.

Run `cargo test -p genos-render --test gate_presented temporal_aa -- --nocapture`
to measure brightness changes and local edge contrast during a continuous
pan over thin geometry. Compare settled and moving captures separately.
A single screenshot cannot establish temporal stability.

The swapchain uses mailbox when the surface lists mailbox. The next choice is immediate mode. The last choice is FIFO. `vkAcquireNextImageKHR` returning `VK_ERROR_OUT_OF_DATE_KHR` rebuilds the swapchain and tries once more. A second out-of-date result skips that frame instead of ending the process. A minimized window does not acquire. Each in-flight frame has its own dynamic patch. Both frames share the shape pages.

New blocks use fresh space or ranges that both frames have finished reading.

The profile is not part of `Renderer::draw`. There is no per-shader GPU time. The timestamp span does not include a CPU wait.

With `GENOS_GPU_TIMES=1` each draw also reports CPU wall time in
microseconds as `RENDER_US`. Compare packing, texture demand (`views`),
streaming policy (`stream`), transfer preparation (`materials`), flight
waits, field updates, draw preparation, geometry uploads, palette preparation,
scene updates, submission and presentation. Submission includes any requested
readback. CPU and GPU execution overlap. Disable these probes for FPS tests.

`--gpu-times N` prints a `GPU_MS` line every N frames. `GENOS_GPU_TIMES` is the mirror and applies only when that argument was omitted (`GENOS_GPU_TIMES=N`: every N; a value that is not a number uses 120). The line names the picture size and the present mode (`mailbox`, `immediate`, or `fifo`). It splits the non-lighting passes from the lighting span: `setup` (resident scene and mesh-field updates, the swapchain barrier, and the lighting header fill), `gbuffer` (the depth prepass and the shaded raster), `reflections` (including mirror views and water), `glass` (transparent surfaces), `aa` (the antialias resolve), `overlay` (UI, particles and HDR finish), `copy` (the swapchain copy, and the host copy when a readback asked for it), `nonlight` (those seven added), `lighting` (everything `lighting_passes` records), and `frame` (`nonlight` + `lighting`). `LIGHTING_MS` splits that lighting span. An overlay drawn inside the scene pass, which happens only when lighting is off and antialias is off, stays in `gbuffer` and `overlay` reads zero. A frame copies its picture to the swapchain; only a readback draw also copies it into host memory, and `read_picture` copies the last picture when called (`set_keep_pictures` copies every frame, for `read_earlier_frame`). It also gives each light build's passes: the tier copy, the world direct and bounce passes, and the tier rays, with builds per frame and rays per build. After a `|` come wall-clock builds per second (all builds, and those that ran tier work), the most tier rays one build traced, the ray budget of the last batch (`settle` while settling), `seen_settled`, the bricks in view with no work left out of all bricks in view, and frames per second. `GENOS_NEAR_RAYS=N` sets the near-field rays per pixel (0 turns the near field off), so the raster difference is the near field's share. `GENOS_TIER_MS` is the least GPU time a build may take (1.5 ms); a build may take as long as the running time between pictures, since it runs on its own queue and its measured time holds the frames it overlapped. The first line is preceded by `GPU_MEM`: how many of the buffers the CPU writes went to device-local memory (resizable BAR or the BAR window) rather than host memory the GPU reads over PCIe. `GENOS_PASS_TIMES=1` prints every light build. The tier learns what a ray costs from its timed builds: a faster build is taken at once and a slower one moves the cost only a little, since a build that shares the GPU with the picture only ever looks slower; only a build that used most of its budget can raise the cost, since a small build cannot fill the GPU. The budget holds in every scene: a pass bigger than what is left of it runs the share of the brick's probes that fits, and the rest in the next builds, so no build passes its budget by more than one probe's rays. A new brick shows once all its probes have their first light.

The picture does not read the tier's probes straight from the light field. Each frame, before the raster, a pass moves a view copy of each probe's coarsest cube toward the latest built one by `1 - exp(-dt / τ)`, so a build landing shows as a smooth fade, whatever the build rate. τ is `GENOS_TIER_VIEW_MS` (33 ms; 0 shows each build as it lands). The shown light is never dropped: a probe that dies (a moved solid now covers it) keeps its light with its sample count negated, so no reader takes it while the view holds it, and when the solid leaves it blends from that light to the new. A probe that moves a little (out of a solid's way) blends too; only a probe that never had light, or a slot that now holds another brick, snaps. A settling draw and a readback show the built field. A change pass traces the same rays for a probe every time, so the passes of one change only add samples, and they never jitter the picture; refine passes turn the rays every build. The built field is the working copy. The view keeps each probe's last whole update and blends to it; a brick's light becomes a whole update when its last change pass lands or its refining reaches its full samples, and only then does the view take it, in one blend; no value part way through reaches the screen. Where the camera stands never decides whether the view takes a whole update. A change that reaches a brick in the middle of its passes starts them over; once six change passes have landed since the picture last took the brick, that is a whole update too, so a brick whose light changes all the time still updates, every six passes. A probe that never showed light takes its first light at once. The tier ranks its work by what the camera sees. Each frame 32 x 18 rays across the view (turned by a sixteenth of a cell each frame) meet the nearest surface box, and each hit counts toward the bricks of the probes the picture reads there; the counts fade by a quarter a frame. Faces hidden behind others and everything off screen count nothing. A brick's priority is its share of the screen, times its nearness, times its staleness. The share is the rays that met it (about the pixels whose light it gives) plus `feed` (0.5) of what its most-seen neighbour got, since its light reaches them in one bounce; the rays reach `margin` (a quarter) past the screen's edges, where a hit counts `edge` (a quarter), so a brick the camera is about to turn to weighs something. Nearness is `near / (near + distance)` (`near` 4 m): a spinning box beside the camera matters more than one far off. Staleness is `1 + age / stale`, the age since the brick last finished an update (`stale` a quarter second), so under load the bricks the picture uses are refreshed in turn; a brick the picture does not use weighs nothing and gains nothing from waiting. A brick with a change under way also takes the share of the view's light the light that changed it brings: one view ray in sixteen (in turn) measures, for each light, its unshadowed light at the hit times the facing, when no shadow-casting box stands between, plus 0.3 of it for the bounce, faded like the seen counts; a change keeps `0.1 + 0.9 x` its light's share against the light that brings the most, so the light the view shows most lands first and a dim or hidden light lags until staleness brings its bricks round (a moved box or a new brick counts 1). An outside brick whose sun and sky light on an upward face (each directional light's height times its brightest channel, the sky as a sun straight up) has moved more than a fifth from what it last settled under takes its change passes: the shafts only mark where shadows moved, so a sun that set or a sky that faded left the open yard at day. Its priority gains eight times that relative change, so once in view the bricks holding day at night go before those that only follow a moving lamp; inside the building that term is zero. `TierStats` keeps the running settle times (change reaching a brick to its whole update) for the lights that bring at least half the top light's share, for dimmer ones, and for the outside drift, and the top light's share; the stress app's lighting text shows them. The weights are `TierWeights`, live through `Renderer::set_tier_weights`; `GENOS_TIER_WEIGHTS=near=4,feed=0.5,margin=0.25,edge=0.25,stale=0.25` sets them at start, and `GENOS_GPU_TIMES` and the bench print them. The tier spends its budget in that order: bricks the picture uses that wait for their first light take that cheap pass first (until then the picture reads the world probes there), then each brick takes its next pass, those with a change under way (their light is wrong) before those refining (right but noisy), each highest priority first, and inside a step of two in priority the brick furthest along first, so bricks finish rather than all creeping forward together. A pass that does not fit runs the share of its probes that does and the batch ends there, so the critical set is what the budget holds and the rest waits. One pass of many bricks keeps the GPU full; a round of a few bricks leaves most of it idle, its rays look dear and the budget shrinks. What is left deepens the bricks picked, in the same order: each takes every change pass it has left, as rounds of one pass each in the same build, before the next takes more. What the camera sees converges, bounces and refining included, while lights keep moving elsewhere. Bricks the picture does not use keep a quarter of the budget while any of them wait, so their light, which feeds what the picture shows, converges wherever the camera is. A brick whose update is done but whose light still moved by more than the notice band (and by more than its probes' noise) refines again, and its neighbours, whose bounce it feeds, take half that move toward their own refresh. With room for everything (a settling draw) every brick runs all its passes together. When solids move, only the boxes that changed are placed again: the bricks within the tier's reach of their old and new places get their probes again, the rest of the window keeps its probes. A brick whose probes came alive, died or moved keeps its light and takes the change passes, like a light change; a probe that came alive has no light, and readers skip it until its first pass. Only the bricks the move can reach take change passes: those within a metre plus two of the solid's sizes of its old or new place (its bounce, or the light it hid), and those a light reaches through its old or new place (its shadow). They join the same weighted order as a light change. A change of surface colours relights every brick. Each `BENCH` drop and rise line gives `view_ms`, when no brick on screen still had a change pass to take (they land one build later), `critical`, the most bricks on screen one batch took, and `batch_us`, the slowest CPU pick of a batch.

`genos-camera` with `GENOS_BENCH=<seconds>` runs unattended: a still phase, a lamp orbit, then the lamp drops beside the boxes and rises back, each until the tier is settled, one `BENCH` line per phase, then it exits. `GENOS_BENCH_SHOTS=<dir>` also saves the picture at fixed times (0 to 4000 ms) into each drop and rise, as drawn at the normal budget, mid-change (`Renderer::set_live_readback`); the captures stall the frame they are taken in, so time a separate run. A last flicker phase orbits the lamp a fixed step per frame (a tenth of a degree, the orbit's pace at 600 frames a second) and reads back every frame (`GENOS_BENCH_FLICKER=<frames>`, 240 by default after a 60-frame lead-in, 0 skips it). A pixel flickers when its 8-bit luminance turns back from one frame to the next (up then down, or down then up), by the smaller of the two steps; the moving lamp and a moving shadow edge change a pixel one way at a time, rounding included, so they read zero. Each of 4 x 4 screen tiles takes the mean of its pixels, so a small flickering patch counts. Its line gives the mean and worst tile and all 16 tiles, row by row; its frame times include the readbacks. Every bench readback is live: it shows the light as drawn at the normal budget, mid-change, never a settled field. Then the red box (or the first solid) is dragged: `Drag` moves it 1 m/s along x for 1.5 s and gives its frame times (spikes in `ms_p99` and `ms_max`), `Rest` holds it and gives its settle times like a drop, and `DragFlicker` moves it back a fixed step per frame (the drag speed at 600 frames a second) and reads every frame back for the flicker measure. Last, `Switch` moves every solid 0.37 m along x and z at once, off the probe grid, so every brick near a face places its probes again, as when another room loads, and gives its settle times. `Rest` and `Switch` read the picture back every 25 ms (every fourth pixel along x and y, as luminance) and compare each with the last, settled one: the pixels the change touched are those more than 6 of 255 codes off it in any picture (`touched`, a share of the screen), `conv95_ms` is when 95% of them came within 6 codes for good, `start_within` the share of them within in the first picture, and `start_err` the first picture's mean error over the screen. A bench draws without the panel and the graph.

Compose writes a scene-referred image (Rec.709 linear radiance, eye distance in the fourth channel) and then the display transform into the 8-bit picture. `display=agx` runs a later pass (`hdr_agx.comp`) that evaluates `agx_rec709`. The 32³ lattice is a CPU reference and is not uploaded. That evaluation is not a branch in the GI compose shader. `legacy_bytes` binds the plain compose compile, which is the pre-HDR shader. `display=legacy`, and `legacy_bytes`, keep the shoulder. `display=aces` also keeps the shoulder: `aces2_rec709` is still `None`. The compose shader multiplies that stored radiance by the exposure scale after the store, so the grade image stays pre-exposure. When bloom is on, a GPU pyramid (`hdr_bloom.comp`) of the scene image just stored runs before the display pass and that pass adds it, scaled by `bloom_intensity`. `bloom_pyramid` is the CPU reference of this additive pass. `genos-math::bloom` is the energy-conserving chain proposed in ADR 0028, and the renderer does not call it. Intensity 0 and `legacy_bytes` do not add bloom. `hdr_meter.comp` bins every scene pixel and compares stride-32 luma on the GPU. The CPU reads those counts after the fence, one frame late, and clips the tails with `histogram_ev100_from_counts`. `still_pop` is that pass's `moved / total`. `legacy_bytes` does not dispatch it and keeps the scale at 1. Auto uses the clip. Fixed and camera call the EV100 field or `camera_ev100`, then `exposure_with_compensation` and `step_exposure`. The histogram dump is `<out>/hdr-output/histogram.txt`. `get_hdr` returns `hdr_ms` (bloom plus the display pass, one frame behind, zero when timestamps are off) and `hdr_vram_bytes` (the scene image, its host copy when a read has not freed it, the bloom buffer, the encode buffer, the 16-byte descriptor stand-in, the parameter buffer, and the meter). Those two are the post-cost probe. They are not the 4070 ceilings. `create_targets` calls `surface_choice` (`resolve_swapchain`, then the listed pair). Fallback, Low, `output=sdr`, and `legacy_bytes` stay on the SDR search (44, then 37, color space ignored). A listed HDR10 pair is `A2B10G10R10` or `A2R10G10B10` with `HDR10_ST2084`. A listed scRGB pair is `R16G16B16A16_SFLOAT` with `EXTENDED_SRGB_LINEAR`. `VK_EXT_swapchain_colorspace` is enabled when the instance lists it. `VK_EXT_hdr_metadata` is enabled when the device lists it, and the HDR10 image gets BT.2020 metadata at a 1000-nit peak. An unlisted mode keeps the SDR image. On HDR the display pass writes PQ or scRGB as RGBA16F into a side buffer and the SDR bytes after that image. SDR does not allocate it. The picture gate can ask the same buffer to hold the bloom tent and lattice samples; that probe is not part of the 1440p steady budget. `Renderer::read_hdr_encode` unpacks the RGBA16F codes. A listed 10-bit image is packed in the pass. A listed fp16 image is copied from the RGBA16F region at the start of the buffer. `Renderer::read_scene` copies that image and calls `scene_read_from_rgba`. A path-trace grade uses `compare_linear` on that read. The 8-bit grade still undoes the legacy shoulder, and only when the scene image is absent.
### Checking FXAA on HDR displays

On HDR10, interpreting each packed 10-bit pixel as three 8-bit channels once covered the world in blue speckles. The toolbar and most of the sky stayed clean. The filter now takes its channel width and red offset from the active swapchain. It preserves alpha and applies the 8-bit dither only on SDR. A floating-point scRGB pixel exceeds the filter's one-word stride, so that output skips FXAA.

Run `cargo test -p genos-render --lib fxaa_uses_the_display_channels` to check both channel orders at both widths and the scRGB bypass. Run `cargo test -p genos-render --test aa_picture` on an SDR compositor to check edge smoothing and flat colours.

For the displayed HDR image, enable FXAA in a textured scene. Check that `render.get_hdr` reports `hdr10` and format 64 or 58. Capture the visible window at a fixed pose with FXAA off and on. On Wayland, use `grim -g "X,Y WIDTHxHEIGHT" display.png` with the window bounds. Look for saturated blue pixels across neutral surfaces. The editor's HDR screenshot reads the parallel SDR encode buffer, so it can look clean even when the filter corrupts the displayed image.

### Checking overlays in editor screenshots

On HDR displays, `editor.png` can show the terrain without the game interface.
The renderer writes the SDR copy before it draws the overlay.

Set `GENOS_HDR_OUTPUT=sdr` for the capture. For example, run
`GENOS_HDR_OUTPUT=sdr ./target/release/genos-editor --headless --frames 60 --out /tmp/genos-ui`.
Check `/tmp/genos-ui/editor.png` for the editor controls. This verifies the SDR overlay.
Use a window capture to check the HDR result.

## Building material atlases

Genos reads `maxImageDimension2D` from the selected Vulkan device. It checks
both axes of each colour, normal and extra streamed image before allocation.
For an oversized RGBA atlas it places strips side by side or stacks them.
Each bilinear sample maps its four texels separately so materials can span
a strip boundary. If the strips still exceed the limit, Genos tries the next
smaller mip. Cooked block textures use the finest existing mip that fits.
A cooked chain with no usable mip returns an error before upload.

[Terrain texture residency](terrain.md#texture-residency) can move the CPU
source into file-backed storage. The upload chain shares that source when
the material keys and dimensions match. The device image stays in place.

Compare `source`, `size` and `max_image_2d` in the `texture_stream` lines from
`render.get_material_stats`. For example, a 4096 × 34284 colour atlas fits
in 8192 × 17142 on a device with a limit of 32768. A zero hole count alone
does not establish that the GPU can sample the image. Run
`cargo test -p genos-render --test material_stream a_material_beyond` to
check the displayed colour of a surface beyond the original limit.

`World::add_gltf_instances` reuses existing colour, normal and occlusion
rectangles when their dimensions and pixel bytes match. Each instance
keeps its own transforms and materials. To unload a temporary group,
call `mark_surfaces` before loading, remove the draws, then call
`restore_surfaces` in reverse load order. Check the atlas sizes with
`get_material_stats` when spawning another copy of the same model.

Use `world.batch_surfaces(|batch| { ... })` when loading multiple materials. The batch exposes `objects`, `surfaces`, `add_color_surface`, `add_pbr_surface` and `add_finish_surface`. Each append keeps earlier rectangles in place. Colour and normal maps can reuse existing rectangles independently when the dimensions and pixel bytes match. The comparison includes all packed finish layers. Each material keeps its own settings. The renderer hashes each changed atlas once on return, including on an early return. A rejected normal image leaves the colour atlas unchanged. Earlier successful additions remain. Individual calls on `World` each complete their own batch.

For matching tile sizes, a power-of-two width can share a row across
batches. The allocator uses only the empty part of a row it created.
Restoring a surface mark clears the added texels and reopens that space.
Run `cargo test -p genos-render --lib surface_batch` to check placement,
mip colours, replacement and rollback.

Ground lighting jobs share the source pixels until the job finishes.
An edit detaches the pixels if a reader still needs the old image.
Direct uploads share the full-resolution pixels with the source atlas.
Folding an oversized image needs a separate pixel layout. Smaller mips
stay available for reuse after eviction.

The renderer stages only the pages due for transfer. Once the fence
signals, the next batch can reuse the buffer. An idle queue releases it
to the allocator. Check eviction and reupload with
`cargo test -p genos-render --test material_stream an_evicted_mip`.

Previously each new material copied and hashed all prior rows. On a release CPU probe adding 16 pairs of 1024×512 colour and 512×512 normal images, the 256 MiB of final atlas data took 740 ms to assemble. The batch took 78 ms and produced identical content keys. This measures CPU assembly only. Run `cargo test -p genos-render --lib surface_batch` for the regression checks on allocation reuse, pixel layout, final keys and rejected images.

The atlas upload runs on the graphics queue. Before an upload replaces a mip, it waits for fragment sampling and transfer reads of the previous atlas. The staging barrier covers the logical buffer with `VK_WHOLE_SIZE`. Driver allocation padding can extend past that buffer.

For a validation check, open a scene with a 4096 × 512 RGBA atlas and a full mip chain. Run 140 frames with `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`. Pass the log to `cargo run -q -p genos-lighting-tools --bin vk-validation-gate --`. An earlier run reported an invalid read stage (02819) and a staging range four bytes past the buffer (01189).

## Texture detail per frame

The default path in `material_stream/projected.rs` estimates texture
residency from world bounds. The shader still selects samples per pixel.
The renderer computes UV density once per new packed geometry key using
the bind mesh. Up to eight workers prepare new entries while the render
thread evaluates the visible groups. The frame waits for those jobs before
submitting requests. A world change resets the cache. Every 120 frames it
removes entries unused for more than 240 frames.

`AnimatedInstance::present_group` registers the body and attachments as a
single projection group. Other modular objects can call
`World::set_texture_group(range, leader)` for each range. Clear the group
before removing or repurposing those object slots. Each frame the renderer
combines visible bounds, projects the group once and adjusts each draw for
model scale, UV density, atlas rectangle and scope magnification. Terrain
keeps its world-space calculation. Tiny static triangles and quads, alternate
occlusion UVs and meshes without reliable density use direct sampling.

A view can include many more textured objects than the frame admits
for drawing. For these static meshes the renderer caches UV density
by the pair of shared vertex and texture coordinate arrays. Each placement
still projects its own bounds and model scale. Weak references prevent
address reuse after an edit and let the arrays release their buffers.
The cache prunes dead entries every 120 scans and drops live entries
after more than 240 scans without use. A world change clears it.

With `GENOS_SCENE_DELTA=1`, `mip_work` reports cached projections,
remaining direct jobs and their triangle sample budget. In validation
mode the second line is the reference calculation. At Talar from 974 m
above ground the final validation frame sampled up to 5,426 triangles
directly against 7,431,201 in the reference pass. No visible part
requested less detail across the 25 frames. Finer requests can increase
residency. Inspect both atlases with the stream probe.

When the world contains more than 8,192 objects and every shared atlas is
fully resident, the renderer rechecks the previous finest draw and then
nearby candidates. A visible draw can settle the whole atlas at mip zero
if even the longer texel axis requires it. Otherwise the full scan runs.
An independent streamed texture also requires the full scan. Interactive
probes list the examined parts. Use a readback frame or validation mode
for the complete per-part list.

New and approaching groups request finer detail immediately. The pending
list contains only visible groups that can drop detail. Each frame the
oldest requests go first, with larger projected objects winning ties. Up
to a quarter of the visible group count, rounded up, can drop detail per
frame. No pending request overrides a new need for sharper texture. A
request still depends on transfer bandwidth and available texture memory.

The projection includes the near side of the bounds and perspective
stretch. For coordinates of magnitude 8192 metres or more it requests one
extra mip to guard against rounding of short edges in world space. This
can increase residency. The closest tested disagreement before this guard
was an attachment near world Z −16365 m. Use the following checks when
changing the estimate.

In `genos-stress`, `--mip-mode` overrides `GENOS_MIP_MODE`. The default
is `estimate`. The environment accepts the same three values.

- `--mip-mode reference` uses the old projected triangle sampler
  (up to 4,096 triangles per draw) for the whole frame.
- `--mip-mode validate` renders the estimate and evaluates the old
  sampler for the same camera and draws. `mip_check` counts visible part
  requests, finer and coarser requests, losses within 12 m of the camera
  and losses after combining atlas views. `mip_loss` locates the first
  coarser part per frame. These counts compare requested levels. Use
  the stream probe to inspect the resident and displayed levels.
- With validation off, `GENOS_GPU_TIMES=1` reports the CPU cost in
  `RENDER_US views`. Unset both variables for FPS comparisons.
- Run `cargo test -p genos-render --lib material_stream` and
  `cargo test -p genos-render --test atlas_stream --test material_stream`
  for projection, lens, queue, texture sharpness and eviction checks.

### Earlier triangle sampling measurements

Previously the CPU converted both dimensions for every vertex and sampled the same draw again for each texture. In the Sponza atrium the median CPU time in `frame_views` fell from 5.30 to 1.32 ms over 720 frames per build. The table compares release builds against `02a78525` on a Ryzen 7 9800X3D and RTX 4070. Each range covers two 120-frame runs per action at 1920×1080 on headless Weston.

| Action | High original FPS | High updated FPS | FRAME original FPS | FRAME updated FPS |
|---|---:|---:|---:|---:|
| Hold the atrium view with the lamp at A | 72.4–72.6 | 101.5–102.3 | 75.6–76.0 | 106.6–109.6 |
| Turn the camera with the lamp at A | 70.6–70.7 | 99.0–99.3 | 73.7–74.1 | 99.4–100.2 |
| Move the lamp from A to B and back | 52.4–52.5 | 64.0–64.4 | 55.3–55.6 | 68.2–68.4 |

Use the [FRAME scene and lamp path](lighting/experiments/FRAME-cost.md#replay-and-checks). High keeps the scene defaults with auto-exposure, bloom and reflections on and fog off. FRAME uses High with EV100 fixed at −1 and bloom, fog and reflections off. The CPU probe used FRAME.

Omit `--gpu-times` and unset `GENOS_GPU_TIMES` for the frame rate check. Setting the interval to 0 prints every frame. Wait for the fine field and another 900 frames. For the turn, park the lamp at A and change yaw by 0, −0.35, +0.35 and 0 radians from the atrium heading over 126 frames.

Read `capture.timing` with `frames=120` for elapsed frame time. The FRAME crossing fell from 18.04 to 14.65 ms. Separate runs with `--gpu-times 1` measured 11.48 and 11.62 ms of GPU work respectively.

Check `render.get_material_stats` for both atlases at `wanted=0 resident=0 shown=0` and compare all 48 per-draw entries. The [atlas test](../../crates/render/tests/atlas_stream.rs) checks the presented detail. Run `cargo test -p genos-render --lib material_stream` to check the UV steps for different rectangle sizes.

## Normal maps on close and mirrored surfaces

The G-buffer builds the tangent directions from changes in world position and texture coordinates across a pixel. Both changes shrink as the camera approaches. A fixed cutoff of `1e-6` on either tangent length used to flatten the grooves on the near side of the Sponza arch. The shader now keeps nonzero axes and falls back to the mesh normal for a zero UV determinant or a zero axis. It also keeps the sign of the UV determinant. Dropping that sign flipped the grooves across a mirrored seam at the crown.

To replay the arch on High, run the [Sponza lighting scene](lighting/experiments/FRAME-cost.md#replay-and-checks) at 2526×1376 with the default exposure and effects. Set `scene.camera` to position `[-2.957712, 4.031332, -0.248656]`, yaw `3.930786` and pitch `-0.056001` in radians. Check both atlases are showing mip 0. Capture `normal` and `full` before and after moving 44 cm along the viewing direction to `[-3.269528, 4.006704, 0.060802]`. The grooves below the green banner should stay visible across the join. Check `scene.status` after the next present. In the docked editor the orbit camera can replace the requested pose before drawing.

`cargo test -p genos-render --test gate_presented -- normal` reads the presented normal view. One test approaches a mapped surface from four to two metres. The other mirrors U and checks that the tilt along V stays the same. Both use an unmapped direction as the reference. Run `scripts/ci-gate-knockout.sh` to verify that each test catches the old behaviour.

[Arch comparison at native resolution](img/arch-normals.png). Each pair shows the original and corrected shading, first at the starting pose and then 44 cm closer. The grooves continue across the crown in the corrected frames. Small dark marks remain along the lower lip of the trim.

## Runtime surface finish

`World::add_finish_surface(width, height, texels)` adds an opaque material to the source RGBA atlases. A game can keep the returned index and call `world.surfaces[index].set_finish(Some([wear, dirt]))` on each change. Both inputs clamp to 0–1 and use eight bits each. `None` restores the bake. The call returns false for ordinary materials. Give two objects distinct surface records if they need different values. They can share the same texture rectangles by copying a surface record.

The G-buffer reads two bits for layer availability and override state, then two bytes at bits 8 and 16 of the instance material word. Each row holds four colour tiles and two linear tiles as documented in `crates/render/src/finish.rs`. The maximum tile width is 1024. Each source texel costs 24 bytes before mipmaps and shelf padding. The shader samples filtered parameter tiles, so transitions at narrow edges can differ from the CPU reference. The source path excludes cooked BC atlases. Only surfaces with layers pay for additional samples. A game decides what drives the values and whether to replicate them. The renderer holds no gameplay history.

The presented-frame gate `the_runtime_finish_changes_the_presented_surface` checks four different states and a reset on the same card. The `runtime_finish` knockout removes the override. The viewer's `finish_scrub_keeps_the_mesh_and_both_atlases_resident` test deletes the fixture maps before sweeping all 256 steps.

## Scopes

A weapon optic is a screen-space lens on the one 1x frame ([Scopes](scopes.md), ADR 0052). `Renderer::set_scope` takes a `scope::ScopeView` for the next draws; `None` draws no lens. The caller keeps the camera's tangent at `ScopeView::render_tan` (the base tangent) and passes the weapon's pose through `scope::viewmodel_pose` (the near plane). A surface with `MAT_VIEWMODEL` is cut by the scope portal in the depth prepass (`depth_mask.frag`) and the G-buffer (`gbuffer.frag`): the raster layout's second push range (fragment, 64 bytes at offset 64, `scope_portal.glsl`). The display pass (`hdr_agx.comp`) draws the lens from 80 more push bytes (`scope_lens.glsl`) before the exposure; the lighting layout's push range is 128 bytes. At high quality with `temporal` on, the renderer jitters the raster by a sub-pixel step (`scope::LensHistory`, `scope::jitter_view_proj`) and the lens keeps a history in one storage buffer (binding 21 of the lighting set, 16 bytes a pixel, made on first use, freed on a resize; `scope_gpu.rs`). The lens adds no image (`scope_picture.rs`). The vertex shaders transform normals by the inverse transpose of the model matrix, so a scaled mesh keeps its true normals. With `legacy_bytes` there is no display pass and no lens.

## Water in a perspective view

Place [water regions](scene.md#water-regions) in the scene. Set `Scene.water_seconds` to the time of the physics step. The renderer samples `Scene.water` at that time. The `enabled` and `water` fields in `ReflectionSettings` control the draw. Neither setting changes buoyancy.

`draw`, `draw_with_overlay` and `draw_profiled` automatically start a [water thread](water.md#live-simulation-thread) when the scene has regions. A dry renderer needs no worker. A hidden water surface still allows physics queries. The worker receives just the shared water data, eye, projection inputs, clock, wake sources and light values. It builds the water vertices while the renderer packs the opaque scene. If the exact result is unavailable at upload, the frame computes it inline. A region edit, a different water time or a camera change cannot reuse stale vertices. No worker calls Vulkan.

`Renderer::water_worker_stats()` reports startup, worker and inline draw counts, and the number of buoyancy batches prepared and used. Run `cargo test -p genos-render --test gate_presented ordinary_draws_start_water_only_for_wet_worlds`. The gate switches from a dry deck to a river, then underwater in the ocean and back to dry. It checks the presented pixels against an independently prepared frame and checks the worker counters. With `--features knockout` and `GENOS_KNOCKOUT=water_worker`, omitting worker geometry must break the comparison.

Clients running their own complete fixed-step simulation on the worker can call `WaterFrame::prepare(world, camera, [width, height])` on the worker after updating visible poses and `World.water_motions`. The frame owns that world, camera, clock, water vertices, wake data and optics together. Send the new extent on resize. Until it arrives, the projection retains the aspect used to compute the waterline.

Call `Renderer::draw_water_frame` on the window thread with the latest complete frame. The overlay can change every draw. The renderer adjusts the water vertex offset to follow that draw's dynamic vertices and copies both slices into one mapped buffer. Vulkan upload, shading and presentation still cost frame time.

Run `cargo test -p genos-render --test gate_presented prepared_water_matches_a_serial_draw_with_a_changing_overlay` on a compositor. The presented river below the deck and the ocean from both sides of the surface must match the serial picture outside the UI strip, with and without an overlay. Run with `--features knockout` and `GENOS_KNOCKOUT=prepared_water` to omit the prepared vertices and make the comparison fail.

For up to eight waves, the renderer uses the GPU ocean path when no river or lake bounds intersect the view square.
The square extends one camera far distance along each horizontal axis.
A distant river used to force the CPU to evaluate every ocean vertex, including those behind the camera.
The renderer now sends one six-vertex template and draws instances for the visible ocean.
The host reduces the phase at the eye in double precision.

For a terrain coast, `water_mesh.rs` selects 8 × 8 cell tiles in concentric rings.
The nearest cells start at 25 cm. Spacing doubles at each ring and increases with camera altitude.
The CPU tests each tile against four view planes with room for curvature and displaced crests.
An unprojected snapshot retains all directions. The outer edge of each ring joins the next at alternate vertices.
The shader fades wave displacement between 130 and 280 m and keeps the curved horizon.
Above the surface, the shader reuses sky samples for near water and shortens the first air path.
Where the cache misses, it estimates lighting from the sky and extinction instead of tracing each ray.
The coast buffer holds at most 880 tiles and a 65 × 65 height patch.
At ocean intersections the shader blends the finished wash into the opaque scene
over the last 3.5 to 7.5 cm of estimated water depth. Dense foam narrows that
transition. Only partially covered pixels need the extra background lookup.
See [tides and surf](water.md#tides-and-surf) for physics and limitations.

Without a terrain patch, the GPU uses two grid axes with spacing from 0.5 m.
With more waves or a local water override in reach, the CPU samples the grid and sends camera-relative triangles. At a region boundary, the renderer searches along each crossing edge. Separate triangles keep a high lake from sloping down to the ocean. A narrow channel or island can disappear between samples. The grid grows to cover the camera view distance, up to 17 levels. Water vertices and frustum checks follow the same curvature as the terrain. Wave sampling, wakes and buoyancy use the original map coordinates. The surface normal follows the local slope of the curved sea even after distant ripples fade.

Run `cargo test -p genos-render --test reflections_parity -- --nocapture` on lavapipe to compare height, normal and horizontal velocity to the CPU solver. The absolute error limit is 1e-5. On a compositor, run `cargo test -p genos-render --test gate_presented the_gpu_ocean_matches_the_sampled_waterline -- --nocapture` to compare the presented image against CPU geometry. This caught ripple drift at 24 km when the GPU interpolated absolute positions. The fragment shader now adds the eye after interpolation. Use `--features knockout` with `GENOS_KNOCKOUT=ocean_waves` to flatten the GPU waves and make the picture check fail.

The mesh tests depth against the opaque scene, so a deck hides the water below.
For a sampled surface, `reflections_water.frag` also checks the copied opaque depth before computing ripples, reflections or the weather path. Reversed Z makes a larger depth closer. A strict comparison keeps equal-depth fragments for the hardware depth test, which also resolves overlapping water. This early exit applies only to the surface mesh. The underwater overlay and scope mask retain their own coverage rules.

To measure hidden work, compare the `reflections` interval in `GPU_MS` on a dry street above an ocean with the same camera and weather tick. Check visible water separately with `cargo test -p genos-render --test gate_presented -- water river --test-threads=1`. Those tests include the dry deck, deep-water haze, the magnified horizon and crossing the waterline.

The shader uses the sampled normals and carries ripple detail along the sampled horizontal velocity. It reuses the mirror target for a copy of the lit frame. A short offset along the refracted ray samples this copy. The [reflection design](reflections-design.md#water) supplies the dielectric Fresnel and Snell equations. The [water colour](#water-colour) comes from absorption, in-scattering and reflection of the sky, the sun and explicit shade planes. The surface does not yet write the G-buffer or feed the light cache. The optical ripples add no forces.

The **Water SSR** switch (`water_reflections`, on by default) adds nearby visible objects. A screen-space ray follows the reflected direction through the opaque depth copy. Each step projects relative to the water pixel with the camera's field of view. The first crossing gets five bisections. Reject gaps over 25 cm, the sky and rays leaving the image. Fade the result near image edges, over long paths and on distant water. The reflection presets allow 0, 16, 32 or 48 depth reads per shaded pixel, including refinement. The shader reuses the original lit image, without another scene draw or a history buffer. Off-screen objects and hidden faces can disappear. The sky and explicit shade planes still work on a miss.

Run `cargo test -p genos-render --test gate_presented a_visible_object_colours_its_water_reflection -- --nocapture`. A red panel turned green must change its reflection on the water. When the switch is off, the water stays the same. With `--features knockout` and `GENOS_KNOCKOUT=water_reflections` the reflected patch disappears.

Enable [Crest foam](reflections-design.md#debug-and-tests) to brighten compressed crests. The vertex shader sends the fractional horizontal area loss `1 − det(J)` to the pixel shader. The CPU fallback gets the same value from `Water::sample_with_compression`. Coverage starts at 3.2% compression and reaches full strength at 8.2% for the small swells in the trial. Ripple detail breaks the band into patches. Foam fades with distance and disappears as the crest passes. It has no history, bubbles or effect on physics.

Run `cargo test -p genos-render --test gate_presented crest_foam_tracks_compressed_waves -- --nocapture`. The foam must brighten part of the moving surface, leave the deck alone and have no effect on a flat sea. With `--features knockout` and `GENOS_KNOCKOUT=crest_foam`, no pixels brighten and the check fails.

### Moving rivers

For a river with [physical waves](water.md#river-motion), each vertex samples the same surface as the hulls. The grid uses 0.5 m steps near the eye, 1 m out to 21 m and 2 m out to 56 m along each axis. Beyond this it uses 8 m steps and doubles the spacing with distance. Distant vertices still follow the water height. Interpolation can miss narrow crests between vertices.

Four layers of fine ripples move with the current. Each fades according to the area a pixel covers. The shader breaks up foam separately so the short waves leave no regular stripes across a wake. Screen reflections fade with radial distance from 12 to 36 m. The riverbed receives a weaker light pattern from the same ripple phases. These shading effects leave the physics samples unchanged.

Run `cargo test -p genos-render --test gate_presented river_motion_reaches_the_far_bank -- --nocapture`. Water used to stop changing past 42 m and repeat after 1.5 s. The check compares the same strip at 53 m, both after 1.5 s and at a fixed time. With `--features knockout` and `GENOS_KNOCKOUT=water_clock` the strip stays still and the check fails. Run `cargo test -p genos-render --lib water_mesh` for a separate comparison of vertex and physics heights.

### Visual wakes on other surfaces

Submit moving bodies to `World.water_motions` each frame. For each `WaterMotion` set the center, velocity, half width and half height in world axes. The first six bodies that cross the surface and move at least 0.15 m/s through the water produce wakes. Only regions 0 to 65,535 support wakes. The shader draws two diverging crests and foam behind each body in its own region. It uses velocity relative to the current and the fraction of the body that intersects the surface. The effect has no history and exerts no force. Rivers with physical wakes ignore this overlay.

Run `cargo test -p genos-render --test gate_presented a_wake_requires_motion_through_water -- --nocapture`. A body in the air or drifting with the current must leave the frame unchanged. A body moving upstream must change more than 100 pixels. With `--features knockout` and `GENOS_KNOCKOUT=water_wake` that count drops to zero.

When the water crosses the camera, the surface can separate the dry and submerged parts of the image. The renderer uses the same signed immersion and normal as [`scene.water_sample`](editor/agent-inspection.md#water-at-a-point). Within one near-plane corner distance of the surface it adds grid samples at the eye and one near distance on either side, subject to the axis limit. The shader intersects the local tangent plane with the camera's near plane. Each pixel starts in air or water according to that intersection, with a two-pixel transition on the submerged overlay. Visible surface triangles still handle reflection and refraction beyond it. This approximates the surface over the lens. A ray that leaves the side of a finite region can show too much absorption.

Run `cargo test -p genos-render --test gate_presented surfacing_splits_the_view_at_the_waterline -- --nocapture`. At exactly sea level the old image matched a dry frame even looking down. The test now requires a dry upper view, a submerged lower view and a change at the centre when tilting the camera. Use `--features knockout` and `GENOS_KNOCKOUT=waterline` to reproduce the missing split.

Run `cargo test -p genos-render --test gate_presented water_flows_below_a_dry_deck -- --nocapture` on a compositor. The check compares the presented deck, bank, river, submerged view and ocean. With `--features knockout` and `GENOS_KNOCKOUT=water_clock`, both motion counts fall to zero and the check fails.

Run that check and `cargo test -p genos-render --test reflections_frame` with `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`. Check the logs with `cargo run -q -p genos-lighting-tools --bin vk-validation-gate --`. The old composite pass used incompatible dependencies on the scene framebuffer (00904). It also omitted a shader stage in each push (01796). The composite now uses the scene pass that keeps depth and pushes both stages.

On Fallback, the mirror and portal composite binds the shared reflection images even when the view budget is zero. Transition both images before the first composite after creation or resize. Waiting for the water pass caused Vulkan error 09600 on the colour and depth images at each size. `cargo run -q -p genos-lighting-tools --bin vk-validation-gate --` runs `swapchain_recreate` under the validation layer to catch this. The six successful presents alone did not catch the layout errors.

Also capture the editor with an overlay above water. Run `genos-editor --headless --scene water --frames 6` with the same validation layer. Check the log with `cargo run -q -p genos-lighting-tools --bin vk-validation-gate -- <log>`. The overlay used to inherit the water descriptor set (08600). It now binds the raster set before drawing the controls.

### Water colour

The shader in `water_light.glsl` integrates an RGB approximation along one ray in the existing pass. The same function handles the view from air through a refracted segment, a submerged camera looking at an opaque object, and light travelling from the surface to a submerged camera. Sky colour follows the scene's ambient scale. The first directional light supplies daylight while it sits above the horizon. A low sun gives a broad halo around its reflection. A compressed crest lets more green and blue light through when lit from behind.

The vertical light path and the view path have different attenuation rates. For a submerged object at depth `z` seen through `s` metres of water, the surviving colour fraction is `exp(-DOWNWARD * z - EXTINCTION * s)`. The in-scattering integral assumes that depth varies linearly along the ray. Red falls off fastest. Each [region](scene.md#water-regions) supplies a linear RGB scattering colour and a clarity multiplier. The renderer divides both attenuation rates by clarity. It uses the surface region for each triangle and the eye region for the submerged overlay. A ray does not integrate across multiple regions. The model omits volumetric shadows and multiple scattering. Refraction can only show objects in the opaque image. Total internal reflection approximates the light coming back from the water column down to the bed.

#### Research and tradeoffs

- [The Technical Art of Sea of Thieves, SIGGRAPH 2018](https://history.siggraph.org/wp-content/uploads/2022/09/2018-Talks-Ang_The-Technical-Art-of-Sea-of-Thieves.pdf#page=1) combines the sun, viewing angle and wave peaks to vary the colour. Genos uses compression from the Gerstner solve for both crest light and optional foam. It needs no FFT or foam history.
- [Rendering Water in Horizon Forbidden West, SIGGRAPH 2022](https://advances.realtimerendering.com/s2022/SIGGRAPH2022-Advances-Water-Malan.pdf) passes information about deformation and foam from vertices to the shader. Genos passes a scalar area loss. It has no authored breaker simulations or overturning waves.
- [Real-Time Underwater Spectral Rendering](https://zaguan.unizar.es/record/135350/files/texto_completo.pdf) motivates modelling the vertical loss of daylight separately. Genos uses three channels and a homogeneous medium. The paper uses spectral data and accounts for multiple scattering.
- [Real-time Realistic Ocean Lighting, Eurographics 2010](https://anato-data.inrialpes.fr/Publications/2010/BNH10/article.pdf) transfers unresolved waves into the surface reflectance model. On the trial bridge, distant samples of the short waves produced bright stripes. Genos fades the shading normals toward the mean between 16 and 62 m. This cheaper approximation loses distant sparkle and leaves geometry intact.

#### Colour check

Run `cargo test -p genos-render --test gate_presented water_appearance_follows_the_region_and_the_eye -- --nocapture` to compare a lake and ocean at equal height. Changing clarity must affect only the selected region. The tint must follow the submerged camera across the boundary. With `--features knockout` and `GENOS_KNOCKOUT=water_appearance` the two sides lose their distinct colours.

Run `cargo test -p genos-render --test gate_presented water_colour_follows_daylight_and_submerged_depth -- --nocapture`. With the opaque image held fixed, the sun must brighten the water and leave the deck unchanged. At the same distance from the floor, adding four metres of water must reduce red more than blue in proportion. A fixed deep colour fails the depth test. With `--features knockout` and `GENOS_KNOCKOUT=water_light`, switching the sun on has no effect and the daylight test fails. To inspect the result, capture the [boat trial](water.md#water-colour) at the same tick in the follow, under and dive views.

### Underwater caustics

Medium and High enable `image` caustics by default. The water pass reconstructs the visible receiver from the opaque depth, using the refracted sample when looking down through the surface. It traces back toward the first sun through a locally level surface. Four short optical wave trains focus the light in world space. The local area change of the refracted rays sets the brightness. The shader widens and dims lines narrower than a pixel, then applies the region's light loss. The effect fades between 8 and 20 metres of camera depth.

This approximation skips the sky, dry points and points below the local bed. It uses the surface sample or the camera column for depth, so a steep bank or a distant region boundary can disagree. It does not trace shadows toward the sun or write a light cache. `cache` currently uses the same approximation. Low and Fallback disable it.

Run `cargo test -p genos-render --test gate_presented caustics_light_submerged_surfaces_only_in_sunlight -- --nocapture`. The test compares presented frames with caustics on and off. With `--features knockout` and `GENOS_KNOCKOUT=water_caustics`, the sunlight pattern disappears and the test fails. This check measures visibility and coverage. The [reference flux comparison](reflections-design.md#water) is still pending.

## Networking

- **Replicated state:** `HdrSettings` only. The scene image, the pyramid, the histogram, and the swapchain stay on the client that presents.
- **Authority:** that client. A server does not choose the display transform.
- **Prediction / rollback:** none. Exposure is presentation. A rollback does not replay the histogram.
- **Determinism:** the CPU clip of the GPU bin counts is deterministic. The GPU binning is not cross-device deterministic. The analytic gate is deterministic. Pixels are not.
- **Headless server:** no swapchain, no pyramid, no histogram. It can store the struct and forward it.

## Decisions

- [ADR 0003](../adr/0003-one-vulkan-renderer-moltenvk-on-macos.md) keeps one Vulkan renderer.
- [ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md) forbids a renderer framework.
- [ADR 0015](../adr/0015-hdr-output.md) stores scene-referred radiance through the display transform.
- [Lighting](lighting/README.md) owns the light pass that this draw calls.

## Standalone performance profiles

Start the installed executable with `--performance-profile --frames 100`.
Check `performance-profile.log` in the game output directory. Expect one
hardware header, CPU intervals and render checkpoints. With Vulkan timestamps
available, look for completed `GPU_MS` samples after the first frames in
flight. The game drains samples without waiting for extra fences. Verify
that the selected GPU matches the device used to draw the scene. A normal
launch must leave the previous profile alone.

## Diagnose stalls when turning or closing a preview

Use `--performance-profile` for a packaged game. Compare two turns along the
same path. The `GEOMETRY` row separates visible uploads from speculative ones.
High `build_us` and repeated `visible_bytes` on the second turn suggest evictions.
Check `FIELD_US` for the time spent checking caster keys and updating light fields.

The renderer retains previously drawn mesh pages within the device budget.
The extra allowance is capped at a quarter of usable memory or 2 GiB, whichever
is smaller. It shrinks as the heap fills. Background preparation gets 1 MiB per
frame on machines reporting up to eight logical CPUs or up to 8 GiB of heap
budget, and 4 MiB otherwise. Visible misses can still build synchronously.

A preview saves the world's texture demand with its sampled images. When
a caster starts moving, its fixed tree entry becomes inactive and the moving
tree takes over. A geometry change or insufficient space triggers a rebuild.

The warmup scans a rotating window of up to 2,048 objects while the camera
moves. Distance and extrapolated camera direction order the candidates.
The worker packs rigid meshes off the draw thread. A newly visible mesh
that is still missing draws at full detail after a synchronous build.
Large visible batches share up to six CPUs. The 96 MiB limit applies to
input corners per parallel batch. The first draw that waits for a batch
includes that batch in its `build_us` and `slowest_us` timing.

Preview draws keep a separate object-key table. Pages visible in the
previous scene take priority over nearby pages if the heap gets tight.
The renderer can still release resources under pressure. A changed atlas
can also need a new upload. Stage recurring equipment tiles before the
first draw and use `AnimatedMesh::prepare_gpu` on a loader thread for
replacement meshes. Check `atlas` again on the frame that installs them.

`FIELD_US` reports total shadow casters in `casters`, pose checks in `checked`
and changed placements in `changed`. The renderer checks only mutable poses
after the first pass over a terrain stream. Replacing the stream checks
every placement again, even when mesh IDs and caster counts match.
For plants, an unchanged placement index and visibility let the renderer
skip a whole batch. Wind bends the drawn foliage but leaves its resting
shadow poses unchanged. Hiding or replacing the batch triggers a new check.
Run `cargo test -p genos-render --lib terrain_shadows_include_small_shrubs`
to check stationary frames, visibility and replacement at the same count.
Run `cargo test -p genos-render --lib shadow_checks_skip_fixed_poses`
to check a moving object among 999 fixed copies across two streams.

## Test a smaller internal picture

Packaged games accept `--render-scale N` with an integer from 50 to 100.
The default is 100. The SDR presenter uses a filtered Vulkan blit to fit
the rendered picture to the window. This includes overlays. Screenshots
use the internal size. HDR-capable surfaces and devices without linear
blit support stay native. Compare `size` and `surface` in `CPU_US` to see
the actual picture and window dimensions.

## Capture a failure at a material or scope transition

The game writes `GPU_BEGIN` before submitting a changed material set or
switching the scope on or off. It includes the requested colour and normal
atlas keys and sizes, preview state and current heap use. A successful
draw flushes the frame timings and another memory sample to the performance
profile. A successful submit does not establish GPU completion.

Look for `GPU_DIAGNOSTIC` in the game log or performance profile for a
draw error or the most recent failed allocation, including a recovered
retry. The record includes the requested bytes, memory type and allocation
site when available. A process or driver crash may leave only the preceding
transition. Run the Vulkan allocation and pressure checks with
`cargo test --locked -p genos-render --test material_stream -- --test-threads=1`.

## Keep the field ready under a menu

Use `Renderer::push_world_layer` before drawing a child and
`pop_world_layer` before drawing its parent. A project implementing
`Preview` reports the stack depth through `world_layer_depth`. The field
is depth zero, a wardrobe is one and its workbench is two. The project
owns the worlds and draws only the top one.

The renderer saves exposure and shape keys for each parent. It reuses
content-keyed geometry across layers and resets view-dependent feedback.
Saved texture images can be evicted under pressure. Drawing a different
root clears the geometry caches. Use the nested preview test in
`material_stream` to check image reuse, pressure and root replacement.

## Measure total lighting cost

In `--performance-profile`, use `GPU_MS lighting_total` for the combined GPU
budget. It includes `lighting` (including fog), `reflections`, `glass`,
`weather_sky`, `weather_shadow` and the asynchronous cone field update.
It excludes the rain shelter pass.
Do not add the total to `frame` or `nonlight`. Those older counters
already include some or all of its components. Use `CONE_MS` with the
same `collected_at` to break down the opaque lighting work.

### Check concurrent cone lighting

`CONE_QUEUE` reports whether a second queue with 64-bit timestamps is
available. The lighting experiment `cache_async` enables the parallel
path. It defaults to off. The graphics queue uploads the current scene,
light list, mesh field and clip data. A semaphore releases the compute
queue after these uploads and the previous frame's reads. While graphics
draws the G-buffer, compute updates the cone field and clears the lists.
Another semaphore makes the results visible before fog, probe insertion
and shading. The frame fence retires both branches. Startup direct
lighting and devices without a suitable queue keep the serial path.

Compare these `GPU_MS` fields in milliseconds on a moving route.

- `async_field` spans the cone field update and clears on compute.
- `async_overlap` measures the intersection with the graphics interval
  from setup completion through the G-buffer. It shows concurrent queue
  intervals. Contention can still increase frame time.
- `async_tail` measures field time after the G-buffer. The graphics
  interval for fog already includes that wait. The total adds only
  `async_field - async_tail`. The frame counter measures elapsed time.

Set `cache_async` on the same lighting settings for both paths. Compare
`false` and `true` on the same route. A build with the `knockout` feature
also accepts `GENOS_KNOCKOUT=cone_async` to isolate the cone branch while
retaining other asynchronous light cache work. Verify actual use with
`async_field`. On a 4070 running Veyra, the two queues overlapped but
increased GPU frame time. Keep the faster path for the device.
Compare frame times and presented images. Check the first frame after
a lamp moves or disappears. Run the Vulkan synchronization checks on
a device with a second queue. A single queue exercises only the fallback.

## Trace Nanite in a packaged game

Run with `--performance-profile`. The profile starts with `NANITE_CAPS`
for the Vulkan device. `NANITE_PATH` identifies each frame that uses
Nanite, or explains the legacy path. A Nanite frame can still contain
legacy draws. `runtime_builds` counts rigid shapes built during visible
preparation and drawing. Compare it with `RENDER_US prepare` and
`draws` to locate CPU stalls. The separate `GEOMETRY misses` count
covers the legacy mesh cache.

On devices with timestamps, `NANITE_MS` records GPU pass times, legacy
raster time, candidate and visible counts, geometry pool usage and
capacity in MiB, evictions, page requests and streamed bytes in MiB.
Match its frame number to the submitting frame. The record arrives
after the flight fence, so the last frames can lack GPU results.

Compare `cand_bytes` with `8 × cand` to measure the upload reduction.
The first cull pass expands blocks of 32 consecutive candidates from a
repeated mesh. Mixed blocks, explicit pairs and small lists keep individual
pairs. The second pass still reads the first pass’s deferred pairs.
`cand` counts logical candidates in both formats.

Run the profile check on a supported Vulkan device with
`cargo test --locked --release -p genos-render --test nanite_presented standard_world_room_renders_exclusively_through_nanite -- -- --performance-profile`.

For distant views compare `sw` and `shade` at the same visible cluster count.
The [software rasterizer](../../crates/render/shaders/cluster_sw_raster.comp)
skips triangles whose bounds contain no pixel centres. It evaluates edges
in 32 bits for spans up to 32,767 sixteenths of a pixel and switches to
64 bits above that limit. Run
`cargo test -p genos-render --test nanite_gpu software_raster_keeps_shared_edges`
to check coverage on both sides of that threshold.

For wind-driven plants, compare `sw_cnt`, `post`, `p2_sw`, `sw` and `p2_rast`
on the same camera path. The software queue uses the pixel centres inside
the projected sphere, including wind, curvature and vertex rounding. If
only one centre remains, a diagonal reach test can reject a corner miss.
The depth test covers those centres even at odd pyramid dimensions. In
two-pass mode, previous depth can defer work. The second pass checks
current depth before dropping a cluster. Plants fully inside the clip
range skip the per-vertex clipping data. The software rasterizer uses
64 lanes per cluster. Each lane loads its first triangle before the
vertex barrier and processes another vertex or triangle when needed.
This keeps the 128-vertex limit and the same triangle IDs. Shadows
still use the original world geometry.

Run `cargo test -p genos-render --lib software_clusters_keep_pixel_hits_wind_and_zoom`
to check a corner miss, a hit after rounding, wind and magnification.

The culler adds hardware draws, general software work, deferred
clusters and opaque plant clusters in a single scan. Each count fits in
one byte for a group of 64 lanes. The two software queues share a buffer
and grow from opposite ends. General draws use one word. Plant draws
use four words for the visible slot, instance, first packed triangle
and two counts. This lets the rasterizer load positions and transforms
in parallel. At 1.34 million candidates the queue reserves 32 MiB,
up from 8 MiB. If the device cannot fit a full plant record for
every possible draw, the pass uses the general queue.
Only two-sided plants with wind bounds
fully inside the clip range can take the smaller raster pipeline. Both
pipelines use the same wind deformation, visibility IDs and depth test.
The reported software count includes both. Run
`cargo test -p genos-render --lib software_plants_keep_coverage_and_depth_in_mixed_queues`
to compare surface and depth words with the general path. The test
includes four distant squares that each cover a single pixel.

The [plant cache](../../crates/render/src/foliage/nanite_foliage/visibility.rs)
appends a visibility stream after each cluster's ordinary indices.
It groups corners with identical position bits, wind joints and weights.
Different normals, colours and UVs can share one wind transform.
Each triangle uses one word of local indices in this stream.
Four columns hold the original X, Y, Z and packed wind inputs.
The material pass and hardware draws still use the original corners.
The extra storage belongs to the species and detail level. Compare
`pool_mb` and `strm_mb` alongside the two raster times. Use the
cluster header for triangle counts because the index span includes both streams.

### Reject foliage before expanding clusters

The [species cache](../../crates/render/src/nanite_world/branches.rs)
partitions compact meshes of at least 16 clusters into spatial groups of
8 to 16. With at least eight copies, the first pass receives one candidate
per group and placement. The high bit of the cluster index tags its first
record. The record supplies the conservative sphere and child count.
Sparse batches still submit individual clusters.

A failed previous-depth test defers the tagged group intact. Current depth
can reject it. Survivors expand in workgroup memory and still pass their
individual visibility and residency tests. Skin or wind animation, residency
updates, changed mesh selection and raster settings invalidate the static
depth shortcut. Output queues reserve the full expanded capacity.

In `NANITE_MS`, `cand` and `plant_cand` count first-pass inputs.
`branches` counts tagged inputs and `folded` counts the additional
children they represent. Compare `cand + folded` against the old flat
submission. `post` can exceed `cand` because a surviving group may
defer several individual children. Compare `cull + p2_cull` alongside
`sw`, `shade` and whole-frame time. Test the first frame after removing
an occluder with
`cargo test -p genos-render --lib uncovered_branches_match_the_first_unoccluded_frame`.

## Warm geometry before a turn

In a terrain world, Nanite scans nearby objects in all directions at rest.
During motion it estimates the next 150 ms of camera rotation and 600 ms
of travel from consecutive views. Every fourth frame ranks objects by
distance around the predicted eye. The other frames favour the expected
view direction. Large position jumps reset prediction.

The scan prioritises small cooked roots and leaves higher detail to GPU
feedback. It checks a 1 ms deadline between admissions. A single admission
can overrun the deadline. A root with more than 1,024 cluster records waits
for visibility. Speculative root uploads over the lifetime of the field
cannot exceed 64 MiB or one sixteenth of the current pool target. Existing
roots remain resident if that target shrinks.

Texture streaming and Nanite share the device heap sample and its reserved
headroom. Geometry growth uses at most half the remaining estimate after
accounting for non-texture work and outstanding texture transfers. This
limits optional resident pages and warmup. Visible geometry, root pages,
allocator padding and render targets can still require additional space.
When there is no room for a child page the parent stays visible, and
feedback can resume when pressure drops.

Run `cargo test --locked -p genos-render --lib nanite` for the prediction,
memory pressure and parent fallback cases. The two legacy cache tests in
`material_stream` use wireframe so the legacy shape upload counter tracks
the geometry being tested.
