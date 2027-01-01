# Particle effects

World-space effects use GPU simulation and volumetric lighting. The original single-emitter pass remains available. Owner: Engine. Extends the CPU particles in `crates/render/src/particles.rs` and the [rendering extras plan](rendering/extras-plan.md) "Particles"; binds to [fog design](fog-and-volumetric-lighting-design.md) (#76), [HDR design](hdr-output-design.md) (#75), [GI design](gi-design.md).

## Short translucent streaks

Supply `World.streaks` each frame for fast, thin objects such as raindrops.
Each `effects::Streak` has a world-space centre, half the displacement
during exposure, a radius in metres, linear RGB radiance and opacity.
Keeping displacement separate preserves small motion at large coordinates.
The perspective pass culls before upload and accepts up to 65,536 visible
records. Subpixel widths reduce opacity. The HDR particle pass checks
opaque scene depth, including when the display output is SDR. Streaks
do not add light to the volume. Clear the list when the effect ends.

Run `cargo test --locked -p genos-render --test gate_presented translucent_streaks_obey_depth_and_share_the_particle_pass`
to check occlusion, opacity, coexistence with GPU simulation and removal.

## 1. Goal
Thousands to a million GPU-simulated particles per scene (sparks, smoke, dust, rain, magic), emitters defined as data, lit by the same lights/GI, fogged, HDR-correct, sorted or order-independent, inside a per-preset budget.

## 2. Where it sits today
| Piece | State | Code |
|---|---|---|
| Seeded CPU emitter, smoke from fire, card builder | done | `crates/render/src/particles.rs`, tests `particles.rs`, `particle_frame.rs`, `particle_resident.rs` |
| Particle atlas images | done | `pack.rs`, `ember.png`, `smoke.png` |
| Density card → fog card, fire → one light | done | `particles.rs`, `crates/load/src/emitters.rs` |
| GPU emit, simulate, compact, indirect draw | stage 1 | `shaders/particles.comp`, `src/gpu/particle_pass.rs`, `src/particle_sim.rs` |
| GPU bursts, continuous sources, wind, terrain and depth sort | Rust and the debug CLI | `crates/render/src/effects/stream.rs`, `shaders/effects.comp` |
| Volumetric light and extinction | World-space effects | `shaders/particles_light.glsl`, `shaders/particles.frag` |

### World-space effects

Create one `genos_render::effects::GpuEffects` per world and share its capacity across sources.
Use `burst` for an event or `start` for a rate in particles per second.
Update a source through `emitter_mut` and remove it with `stop`. Live particles keep their original properties.

Call `step(seconds)` once per game update and `present(&mut world)` before rendering.
A zero step emits a burst without advancing the clock. Each call accepts up to 10 seconds.
The renderer consumes pending steps once. Subsequent draws project the same particles for the current camera.
`clear()` cancels pending births and removes the live cloud.

The CPU schedules births and records changes to wind, ground and force fields.
Vulkan compute initializes each particle from its seed, integrates motion, resolves ground contact and evaluates appearance over its lifetime.
It culls particles outside the view, sorts the visible particles from back to front and writes the indirect draw count.
The original `Effects` integrator remains a CPU reference. `effects::present` replaces the GPU stream with a static list for authored frames.

For terrain, pass `LiveScene::terrain_wind()` parameters to `wind` and the foliage clock to `set_time`.
Gusts share the foliage phase. Turbulence adds local eddies.
Each spherical `ForceField` adds radial and directional acceleration with linear falloff.
`set_ground` samples a square height grid around a world position. Choose a spacing and extent that cover the cloud's travel.
Update the grid when the source moves or terrain changes.

A diagnostic draw with readback exposes `Renderer::effect_stats()` and `Renderer::effect_particles()`.
The latter includes live particles outside the camera view. Match records by seed because GPU compaction can change their order.
Run `cargo test --locked -p genos-render --test world_effects_gpu` for device agreement, repeated draws, capacity and source motion.

The renderer supports one active GPU stream per world and up to 1,048,576 slots.
Use a separate stream for each renderer. Switching streams replaces the persistent state on that device.
A queue that exceeds 1,024 pending steps or 128 MiB discards its backlog and resets the simulation.
Each height grid supports up to 1,024 samples per side.

### Measuring dense bursts

Use `Renderer::world_effect_times_ms()` after a diagnostic readback or a
profiled frame with completed timestamps. The six values measure simulation,
projection, sorting and gathering, lighting, drawing and composition in
milliseconds. Unavailable timings read as zero. Measure whole frames as well.
For a separate benchmark of simple unlit cards run
`cargo test --locked -p genos-render --test particle_throughput -- --ignored --nocapture`.

When testing overlapping submissions with Vulkan layers that disable
shader access checks by default, use
`VK_LAYER_SYNCVAL_SHADER_ACCESSES_HEURISTIC=1 cargo test --locked -p genos-render --test particles_gpu overlapping_flights`.
The negative control deliberately skips a barrier and must report a hazard.

Simulation still visits the pool. Sorting uses 16-byte keys in blocks of
512 and gathers visible cards once. The keys reuse lighting scratch space
before lighting starts. A 64 × 64 table packs four noise corners per entry
so animated billows can interpolate them with one buffer read.

A step with at least 128 soft billows can draw at half width and height
once sharp particles have expired. This requires an even HDR viewport of
at least 640 × 360. The pass reuses the full-size target. Both clipping and
reconstruction use the closest opaque depth in each 2 × 2 footprint.
Check foreground silhouettes during the transition and compare the same
camera and particle seeds at full resolution.

### Volumetric lighting

Each visible particle has eight light samples in its volume. The compute pass evaluates direct light with scene visibility and a directional scattering phase.
The cone backend traces six directions for indirect light. Low quality shares one central estimate across the eight corners. Higher quality levels trace at each corner. The cache backend samples the spherical harmonic field.
The lighting settings control bounce, sunlight and local lights. With lighting disabled the shader uses the supplied color and emission.

The fragment shader clips the ray to the sphere and, in HDR, to the opaque scene distance.
It interpolates radiance at four points along that segment and integrates scattering and extinction from front to back.
When fog is active, the shader estimates foreground in-scattering from the lit fog column and the optical depth up to each sample.
The result enters the HDR scene before bloom and tone mapping. The legacy path uses the depth-tested display pass.
The lighting grade controls how the volume returns light to other particles and surfaces.

### Particle lighting quality

Set `LightingSettings.particle_quality` or use **Pipeline → Particle lighting**.
The lighting settings command accepts `particle_quality=low|medium|high|ultra`.
For a standalone emitter use `genos-particles --gfx FILE --particle-quality high`.
The particle budget and wind stay the same at all grades.

| Grade | Added work |
|---|---|
| Low (default) | Receive scene lighting, integrate extinction along the camera ray |
| Medium | Accumulate optical depth along the sun direction and apply self-shadowing |
| High | Shadow opaque receivers and return scattered sunlight, lamp light and particle emission to surfaces |
| Ultra | Scatter the local light field again and return it to the cloud and nearby receivers |

`Renderer::particle_volume_ms()` reports the GPU time for field construction, receiver lighting and volume shading.
Call `finish_gpu_times()` after a profiled draw before reading it. A zero value means the measurement is unavailable.

The first grade above Low allocates 16 MiB plus a 56-byte header. The renderer retains this storage across frames.
Each frame starts with a cleared field. The GPU deposits the live spheres before visibility culling can exclude off-screen casters.
Only particles with positive density contribute. Two overlapping 64³ grids follow the camera in whole cells.
The inner cells measure 25 cm and the outer cells measure 1 m. Both grids align with the sun.
A column scan integrates transmittance. The renderer blends the grids at their edges and fades the outer grid to unshadowed lighting.

High gathers incident light along six axes for up to 12 cells. The phase function biases scattered sunlight in the forward direction.
The surface pass adds this local indirect light before composition. Static GI caches retain no particle history.
Ultra uses a second gather with a scattering albedo of 0.75. A particle can then receive light scattered by its neighbours.
This approximation limits the range and direction detail of the bounce. Thin walls can leak light between cells.
Only the sun casts particle shadows. The atmospheric fog pass remains separate.

Run `cargo test --locked -p genos-render --test particles_light` to check all grades.
The off-screen fixture measures the shadow, scattered colour, emission and recovery after clearing the stream.
Set `GENOS_KNOCKOUT=particle_transport` with `--features knockout` to verify that both transport tests fail.

### Emitter assets

Parse a UTF-8 `.gfx` file as an `Emitter` with Rust's `str::parse`. Each line has one field name followed by its values.
A hash starts a comment. Missing fields use `Emitter::default()`. Empty files, duplicates, unknown names and nonfinite values return an error.

| Fields | Values |
|---|---|
| `shape` | `smooth` (default), `billow` or `shard` |
| `origin`, `spawn_radius` | World x y z in meters and horizontal disk radius in meters |
| `velocity`, `spread` | World x y z in m/s and maximum random deviation per axis |
| `gravity`, `drag`, `bounce` | Downward acceleration in m/s², response rate in 1/s and restitution from 0 to 1 |
| `life`, `spin` | Seconds and radians per second |
| `radius`, `opacity` | Start, midpoint and end values in meters or opacity from 0 to 1 |
| `color`, `end_color` | Linear RGB at birth and death |
| `density`, `emission` | Optical thickness scale and added light multiplier |

Choose `shape billow` with positive density for smoke. A rotating,
age-dependent noise field folds the projected contours and varies the
light scattered along the clipped ray. Small projections skip the finest
octaves. Choose `shape shard` for angular, two-tone flecks. Give them
spin and a nonzero radius. Both shapes use the existing depth test,
wind, slot budget and lighting. These are GPU appearances. The CPU
reference and readback report the underlying particle motion and curves.
Static particle lists keep the smooth appearance.

A dense cloud could pass the opacity checks while looking flat. Run
`cargo test -p genos-render --test gate_presented billows_resolve -- --nocapture`
to compare fine and broad contrast on the presented edge. The same test
with `--features knockout` and `GENOS_KNOCKOUT=billows` must fail.
Compare a full burst as well, since overlapping particles soften the detail.

The caller provides the seed and burst count or rate. See the [debug example](../../debug/particles/README.md#world-space-effects).
Run `cargo test --locked -p genos-render --test effects` for drift, pressure, terrain, lifetime, budget, seed and asset checks.

## 3. Prior art
- Haar & Aaltonen, "GPU-Driven Rendering Pipelines", SIGGRAPH 2015 (persistent buffer, compute update) — extras plan already cites.
- Gareth Thomas, "Compute-based GPU Particle Systems", GDC 2014 (AMD): dead/alive lists, bitonic sort, tiled raster.
- Unreal Niagara (data-driven modules, GPU sim stages); Unity VFX Graph; Frostbite "Particle lighting" (Tatarchuk/Lagarde lit billboards, 2014–2018 talks).
- OIT: McGuire & Bavoil, "Weighted Blended Order-Independent Transparency", JCGT 2013; Wyman, "Stochastic Layered Alpha Blending", 2016. Soft particles: Lorach, NVIDIA 2007.
- Lighting particles cheaply: per-particle (vertex) lighting from the GI cache/froxels (Frostbite, Bungie Destiny "particle lighting" SIGGRAPH 2017).

## 4. Options
| Area | Option A | Option B | Pick |
|---|---|---|---|
| Sim | keep CPU | **compute: alive/dead lists, indirect args** | B |
| Render | expand cards on CPU | **vertex-pulled quads from GPU buffer, `vkCmdDrawIndirect`** | B |
| Transparency | per-emitter back-to-front + **GPU bitonic sort of alive list** | weighted blended OIT | sort for smoke/alpha emitters (exact, matches fog look); WBOIT as Low fallback; additive needs no sort |
| Lighting | unlit | **per-particle sample of froxel in-scatter + GI world cache at the particle centre** | B, half-res option |
| Emitters | code | **data file `.gfx` (spawn, forces, curves) + Rhai events** | data |

## 5. Recommendation
Stage 1: move simulation to compute (extras plan order: sim first, expander second), dead/alive ring, indirect draw, depth-faded soft particles, collision against the depth buffer. Stage 2: data `.gfx` emitters with curve modules (size/colour/velocity over life), sub-emitters, events from Rhai and physics impacts. Stage 3: lighting via the fog froxel grid (#76) and GI world cache, HDR emissive in scene-linear units feeding bloom/exposure (#75), bitonic sort per transparent emitter. Particles stay out of the G-buffer and the GI surface cache (extras plan rule) unless baked as a proxy; fire keeps its single promoted light.

**Deviation flags.** Lighting particles from the froxel grid instead of per-pixel follows Frostbite/Destiny practice, not Thomas 2014. Smoke with density keeps becoming fog cards (existing behaviour) rather than sorted sprites.

**Stage 1 as built.** Compute dispatches one thread per slot (workgroup 64, `ceil(budget / 64)` groups). Integrate, emit, and the compact each run that wide. The block sums are scanned in workgroups of 64, and those totals are scanned the same way, so no thread walks the whole group list. The scan keeps dead-ring pushes and the compact in slot order, which is the order `particle_sim.rs` walks, so the f64 mirror still matches. Emit is its own compute pipeline. It jumps the xorshift by four steps per spawn so those writes are parallel and still consume the same stream, and that jump is not in the integrate shader. The compact buffer is drawn with one `vkCmdDrawIndirect` and a vertex-pulled quad (`particles.vert`, `particles.frag`). When `legacy_bytes` is off, that draw targets an RGBA16F image and a compute pass blends the premultiplied cards into `scene_lin` before bloom and AgX. The legacy shoulder still draws in the keep pass after the picture, and that draw depth-tests when the keep pass loaded scene depth and does not write depth. The HDR card pass does not depth-test; the sim already retired particles behind the depth image, and the centre fade is in the compact colour. A frame that composited cards forces a full lighting compose, so a reused `scene_lin` does not stack the cards a second time. The CPU card builder in `particles.rs` stays for emitters that are not this path, including the camera flame. A disabled emitter, a zero count, or a zero budget does not dispatch. Particles are not written into the G-buffer. The fire stays one lamp. `fx.sim_ms` stops before the 4-byte sync witness. That witness runs only when a test turns it on. A shipping recording does not fill it. `fx.sim_init_ms`, `fx.sim_death_ms`, `fx.sim_emit_ms`, and `fx.sim_compact_ms` are the pieces inside that span. Teardown waits any live flight fence, then the device, before it frees lighting or anything else. The 48 ms drain can give up first; that wait still runs. The swapchain is destroyed after lighting.

Depth collision samples the previous frame's scene depth image on the GPU. The projection is that frame's view-projection, stored with the flight that wrote the image, so a camera move is tested against the view that produced the depth. That matrix already writes Vulkan depth in 0..1, which is the value stored in the attachment, so the particle's ndc z is compared directly. Moving geometry is one frame late: the image is the scene from the frame before. The compute step runs before this frame's scene pass, and it does not sample the attachment that pass is about to clear. `Renderer::set_particle_depth` remains the test override that fills a storage buffer. With no override, and once a frame has stored depth, the shader reads the image. The scene pass stores depth only when `depth_collision` is on. Other frames discard it. After the sample the image is returned to depth-attachment layout, which is the layout the reflection copy assumes.

Params and the timestamp query pool are one per frame in flight. Compact and the indirect args ping-pong per flight, so this frame's draw can overlap the next frame's compute. The persistent ring is one copy, in device memory, as are the slot buffer and the compact. A host-cached copy of those stores made the death walk cross the bus once per particle, and the cached compact made that span swing. The dispatch stays one thread per slot: a dead slot is still in the buffer and has to be visited. The CPU reads positions from a host mirror copied after the sim timestamps, and only when the frame copied the picture. The next compute starts with a pipeline barrier. Its source scope is the previous submission's compute writes. A 4-byte fill, recorded only when a test asks for the sync witness, keeps its own transfer barrier, so it is not that dependency. This layer records a storage-buffer shader access as a read, and it treats a later queue submit as already ordered with the previous one, so a cross-submit race does not show up. The barrier's transfer source orders a one-word fill to a compute read in the same recording; that is the race the layer can see. The canary fill keeps its own transfer barrier. The compute source is still the ring. The ring shader's stores are not a write the layer can check. There is no CPU wait of the other flight. Alive and spawned are copied into the flight's own readback at the end of its compute; the host reads that copy only after the flight's fence. `instance_count` is clamped to the compact capacity. The fade is one centre sample stored in the compact colour, not a per-pixel Lorach 2007 sample. `fx.sim_ms` and `fx.draw_ms` are read from the flight whose fence has been waited. The draw timestamp brackets the indirect draw, inside the pass that drew the cards. `fx.vram_mb` counts the stage-1 buffers and, when depth is retained, both scene depth images.

`sort` and `lit` are stored and written by the preset. Stage 1 does not dispatch a sort or a froxel light. `half_res` is a deprecated settings alias and is ignored: the draw is the framebuffer resolution. The 1.0 ms draw ceiling below is still specified at half resolution; the draw that runs is full resolution. `max_particles` is clamped to 65535×64, the Vulkan 1.3 minimum compute group count times the workgroup size. The stage-1 settings path ignores `.gfx` files. `--fx-spawn` and `fx.spawn` place this one emitter. `fx.sort_ms` and `fx.overdraw_px` stay 0. `fx.sim_ms` and `fx.draw_ms` are lavapipe timestamps when a frame has run. They are not a score against the GTX 1060 ceilings in section 7.

## 6. Data and settings
`settings.particles`: `max_particles` (Low 64K / Med 256K / High 1M, clamped to 4,194,240), `sort` (Low off → WBOIT, Med/High on), `lit` (Low vertex-only, High per-particle froxel + GI), `depth_collision` (Med+). `half_res` remains a deprecated key and does not change the draw. Emitters `.gfx`: rate, burst, lifetime, shape, forces, curves, atlas frame, blend mode, `seed`.

## 7. Per-frame stats and budget
`fx.sim_ms`, `fx.sort_ms`, `fx.draw_ms`, `fx.alive`, `fx.spawned`, `fx.overdraw_px`, `fx.vram_mb`. Low, GTX 1060 6GB, 1080p: 64K particles, sim ≤ 0.3 ms, draw ≤ 1.0 ms at half-res, ≤ 16 MB buffers. Vulkan 1.3 compute + indirect.

## 8. Verification harness and mutation tests
`crates/render/tests/particles_gpu.rs`, `scripts/fx-sparks.rhai`, existing particle tests kept.
- **CPU oracle**: same seed, CPU reference sim in f64 for N steps; GPU positions within 1e-3 m; alive counts equal.
- **Conservation**: spawned − died = alive each frame; no slot leak over 100 000 frames.
- **Sort oracle**: rendered stack vs CPU-sorted reference ≤ 2/255.
- **Fog/HDR**: particle inside dense fog is attenuated vs fog off (fog-check); emissive particle raises bloom energy proportionally.
- **Not in G-buffer**: existing test stays.
Mutations: skip dead-list push (leak), reverse sort, drop dt, ignore fog transmittance, unclamp alpha, unseeded RNG, no indirect count update (zero draws).

## 9. Agent control and verification
CLI `--fx-spawn <file.gfx> x y z`, `--fx-max`, `--fx-freeze`. MCP `fx.spawn`, `fx.set {emitter,param,value}`, `fx.stats`, `fx.list`, `view overdraw|particle-id`; emitter files hot-reload. Agent edits a `.gfx`, replays a seeded script, reads `fx.*` and grades screenshots.

## 10. Networking

- Replicated state: none. Particles are cosmetic and are never replicated.
- Authority: the client that sees the effect. The server does not own a particle buffer.
- Prediction / rollback: none. A client spawns from a replicated gameplay event (an impact, an ability) and does not rewind the buffer.
- Determinism: the spawn seed is derived from that event. The same seed and the same steps match the CPU mirror. The buffer itself is not a replicated snapshot.
- Headless server: the server runs no particles. A zero count does not dispatch.

## 11. Decisions for Anthony
1. Budget numbers per preset (64K/256K/1M) OK?
2. Exact sort (recommended) vs WBOIT everywhere for simplicity?
3. Emitter format `.gfx` data + Rhai events vs Rhai-only?
