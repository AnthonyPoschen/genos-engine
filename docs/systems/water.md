# Water

## Goal

A game can place water, float a rigid body and query the surface under a bridge.
Weight, current, waves and contact determine the body's pose.

## Intent

Use the same region data and simulation time for physics and the picture.
A water column exists independently of the terrain, road deck and camera.
A game decides who can swim and how to steer a boat.

## Code

- `genos_physics::water::Water` owns the regions. `genos_math::optics::gerstner_motion` recovers wave motion at fixed world XZ.
- `crates/physics/src/buoyancy.rs` applies forces before integration. `contact.rs` checks loads that rest on floating bodies.
- `debug/physics/src/scenes.rs` builds the example hull with `add_boat`.

## River motion

Add [`water motion`](scene.md#water-regions) to a river or call
`Water::enable_river_motion(region, &piers)`. An empty pier list works.
Three small waves add up to 2.5 cm on a flowing reach. Each pier creates
a local disturbance that depends on the current and passing waves.
Sampling gives the displaced height, normal, vertical velocity and foam.
Depth changes by the same amount as height, keeping the bed in place.

Each wet body emits from the stern at 8 Hz when its speed through the
water is 1.5–100 m/s and the current is at most 25 m/s. The first
displacement box sets the beam and length. Waves drift with the current
at emission, spread to both sides at 2.35 m/s and die out over eight
seconds. Foam lasts four seconds. The solver keeps the newest 512
emissions across all rivers. A spatial index limits work near each query.
Combined displacement stays below 22 cm and 33% of local depth.
Added vertical speed stays within 1 m/s.

Keep interacting hulls in one physics world. For a separate display
scene, clone its water into the physics world once. After stepping,
call `scene.water.sync_wakes(&physics.water)` and copy the physics clock
to `scene.water_seconds`. If the display keeps running on its own after
the simulation stops, call `scene.water.age_wakes(scene.water_seconds)`.
Camera position and drawing settings have no part in the forces.

Run `cargo test -p genos-physics --test river_motion`. Removing a powered
hull must leave a delayed, smaller wave at 9 m than at 3 m. Eleven hulls
must stay stable and leave no stored waves after they disappear.
Use [`scene.water_sample`](editor/agent-inspection.md#water-at-a-point)
to check the same point at successive times.

## Live simulation thread

Ordinary game draws start one dedicated `genos-water` CPU thread per renderer on the first scene with water. No game setting or startup call is required. Dry-only renderers start no worker. The thread parks between requests and joins at shutdown. The [renderer](renderer.md#water-in-a-perspective-view) submits the water geometry before packing the rest of the scene and uses only an exact match at upload.

Use the same regions for physics and drawing. `Camera::attach_scene` does this automatically. For a separate physics world, assigning `physics.water = scene.water.clone()` shares the columns. Each step submits the final hull poses for the next set of water queries. The worker samples at the new simulation time. The next step checks the poses, displacement boxes, time, origin and water source before using the result. When the worker is busy or a game changes a pose, the caller computes the exact missing result inline. Physics and drawing never wait on the water worker.

A game calling `step` retains its own clock. It integrates forces and resolves contacts immediately, including any impulses applied since the previous step. A game that stops calling `step` also stops advancing those bodies. Headless physics and replay with independent regions remain serial.

Run `cargo run --release -p genos-water -- --game-check` under a compositor. The test uses only ordinary physics steps and renderer draws for two hulls with thrust on the first one in each scene. A second world runs the same steps without a renderer. Every body and load must match after every tick. After five warmup frames it reports 60 draws, how many used worker geometry, how many computed it inline, how many hull query batches the solver used and the median frame time including presentation. Use a hardware GPU to measure timing.

### When the simulation owns the clock

A client can also start `genos_physics::water::WaterThread` with a callback that owns the world. That callback applies the held inputs, steps the bodies exactly `WaterBatch.steps` times at 1/60 s, and returns a complete snapshot. The thread uses elapsed time to schedule ticks. Only the ordinary physics step advances `water_seconds`. The first snapshot has zero steps. Slow work carries its time debt forward in batches of at most four ticks, checking input and shutdown between batches. Pausing suspends the clock. A changed view can still produce a snapshot at the paused tick.

The frame loop calls `refresh(&request, &mut current)` with the latest `WaterRequest`. A busy mailbox or a worker still computing returns `false` immediately. Keep presenting `current` in that case. Before the first snapshot, keep pumping the window. Call `submit` if the UI changes controls after refresh. Repeat those controls on the next refresh in case the mailbox was busy. Held controls can coalesce. Latch discrete commands until the simulation acknowledges them.

Each update reports its tick, generation, elapsed compute time and count of unconsumed snapshots replaced. A reset increments the generation so late results cannot revive the previous scene. The mailbox has one slot each for the latest controls, a completed frame and a previously displayed frame. The worker frees old frames outside the lock on its next publication. `poll` is a simpler alternative for small results that the caller can free itself. Shutdown joins the worker outside the frame loop and releases any remaining frames.

Run `cargo test -p genos-physics --test water_thread`. The tests block the worker while polling, reset into a paused generation, leave the renderer idle for eight ticks, check which thread frees displayed frames and check that a failed capture reaches the client. Keep servers and replays on direct serial steps as in [ADR 0031](../adr/0031-job-system.md). No water thread calls Vulkan.

The boat example uses this path in `--play`. The worker owns the whole interacting physics world, including both boats and their cargo. After a batch it updates the camera and visible bodies, then calls [`WaterFrame::prepare`](renderer.md#water-in-a-perspective-view) for the same tick. The window thread draws the latest frame with the current controls. A slow worker can leave the last picture on screen for several draws. A slow renderer can miss pictures while physics keeps running with the last accepted inputs. There is no interpolation between ticks.

The example copies a small world into each snapshot. Budget for the size of those snapshots when integrating a larger scene. Drawing that complete snapshot bypasses the automatic path so the renderer never starts a second worker for the same work.

### Check a stalled frame

Run `cargo run --release -p genos-water -- --thread-check`. This headless check stops reading pictures for 250 ms on each scene with two boats, steering, cargo and a camera at the waterline. The old play loop advanced physics only when it drew and capped elapsed time at 100 ms. The worker should advance about 15 ticks during the pause. It may replace unconsumed pictures. Every received pose, contact state, water clock and camera position must match a serial run at the same tick through tick 36.

Each JSON line reports `ticks_during_stall`, `replaced`, the number of updates received, median successful refresh time (`handoff_median_ns`) and median time inside the worker callback (`worker_median_ns`). These measure CPU work. They exclude GPU upload, draw and presentation. Run `cargo test -p genos-water live::` to also check a paused scene switch, wake toggle, colour, camera and resize.

## Run the boat example

Run from the repository root. The first three commands need no display. The others use the engine window.

```sh
cargo run -p genos-water -- --check
cargo run --release -p genos-water -- --thread-check
cargo run -p genos-water -- --scene ocean --steps 480 --replay
cargo run --release -p genos-water -- --scene river --river-motion --thrust 6000 --second 5 --steps 340 --replay
cargo run --release -p genos-water -- --game-check
cargo run -p genos-water -- --scene river --play
cargo run -p genos-water -- --scene lake --second 0.6 --cargo 0 --play
cargo run -p genos-water -- --scene lake --second 0.6 --cargo 0 --thrust 6500 --steps 167 --screenshot
cargo run -p genos-water -- --scene ocean --steps 195 --view under --screenshot
cargo run -p genos-water -- --scene ocean --steps 195 --view dive --screenshot
cargo run -p genos-water -- --scene ocean --play --view surface --eye-height 0
cargo run -p genos-water -- --scene ocean --steps 195 --view bed --clarity 3 --water-color 0.12 0.54 0.60 --screenshot
cargo run --release -p genos-water -- --scene ocean --play --crest-foam
cargo run --release -p genos-water -- --scene ocean --wind 19 90 6500 --play --crest-foam
```

The 4 × 2 × 1 m hull starts facing +X. It weighs 2,000 kg. The orange crate rests loose on deck. The cabin and rails are visual details. Only the box hull and crate collide. The same [scene files](../../debug/scenes/water.scene) place water for the boat and the editor. The example adds the dynamic bodies when it launches.

| Option | What to check |
|---|---|
| `--scene river` (default) | Let the boat drift. The channel drops 0.48 m over 160 m and widens from 16 to 24 m. The 2 m/s current carries the boat under the road. Try steering into a pier. |
| `--river-motion` | Enable river ripples, pier disturbances and physical wakes. Inspect `water.displacement_m`, `water.foam` and `water.wake_packets` in the JSON. |
| `--scene lake` | Check the steady draft against the flat surface at Y = 3 m. |
| `--scene ocean` | Two wave trains lift and pitch the hull. Watch the waterline move against the posts. |
| `--wind MPS DEG FETCH` | Replace the ocean waves at launch. Set wind speed at 10 m above the sea (0–40 m/s), travel direction (0–360° from +X toward +Z) and distance over open water (1–1,000,000 m). Omit the flag to use the scene waves. |
| `--cargo KG` and `--offset M` | Choose 0 to 10,000 kg and −0.75 to +0.75 m across the deck. Defaults are 400 kg and +0.55 m. Zero removes the crate. Try reversing the offset. |
| `--second Z` | Add an empty hull 8 m ahead at Z between −5 and 5 m. A glancing hit transfers momentum and turns it. |
| `--thrust N` and `--turn N` | Apply forward force up to ±10,000 N and a lateral force up to ±2,000 N at the stern while wet. Both default to zero. Positive turn steers toward +Z at launch. |
| `--steps N`, `--replay` | Run 360 ticks by default at 60 Hz. Replay compares two copies after each tick and fails at the first unequal hash. It requires fixed inputs. |
| `--play` | Drive with W/S and steer with A/D. Escape exits. Runs until exit or the requested tick count. |
| `--view follow\|open\|deck\|under\|dive\|bed\|surface` | Follow the boat by default. The fixed views show the bridge, the channel from the road, a close view under the hull, a wider submerged view across the channel and the sunlit bed. |
| `--eye-height M` | In **Surface**, move the eye from 1.5 m below to 1.5 m above the local wave. Zero, the default, puts the lens at the waterline. |
| `--screenshot`, `--out DIR` | Write the last frame and JSON to `DIR/water/<scene>-<view>.{png,json}`. The default root is `./genos-debug`. Each run replaces the pair for that view. |
| `--no-water-reflections` | Hide reflections of visible geometry. In play, use **Reflect** to compare the hull and posts against the same water. |
| `--caustics off\|image` | Toggle moving sunlight patterns on submerged surfaces. Defaults to `image`. In play, press **Caustics** to compare at a fixed tick while paused. |
| `--water-color R G B` | Override the scene's linear RGB scattering colour. Each channel ranges from 0 to 1. |
| `--clarity X` | Scale visibility distance from 0.05 to 20 times the default. At 2 the same light loss takes twice the distance. |
| `--crest-foam` | Brighten compressed wave crests on the ocean. Off by default. The **Foam** button toggles it during play without restarting the trial. |
| `--no-wake` | Hide the [visual wake](renderer.md#water-in-a-perspective-view) on the original surfaces. This leaves physical river waves and their foam intact. |
| `--check` | Run six fixed trials. Each line contains inputs, heave over the final four seconds, a verdict and the final state. A failed check exits nonzero. |
| `--game-check` | Test the default water thread with ordinary draws in a Vulkan window. Compare every tick with serial physics and print worker counts and median frame time. |
| `--thread-check` | [Pause the frame consumer](#check-a-stalled-frame) on the river, lake and ocean. Compare each received state with serial physics and report worker and handoff times. |
| `-h`, `--help` | List options. |

A normal run prints one JSON object. It includes position, velocity, heel, pitch, contact count, displaced volume, lift and the number of wet columns. The forces describe the last integration step. The water sample describes the final hull center. Its signed immersion can be negative while the keel is wet.

### Boat sound

Run `--play` from a project with `assets/audio.json` or select a bank with
`--audio-bank FILE`. Without a bank the trial stays silent.
The physics worker submits the listener, current, waves, hull and
motor position after every tick. The audio threads play the [outboard, propeller
and water](audio.md#vehicle-and-environment-playback) independently of drawing.
Change view to hear the bridge return and the waterline. The optional second
hull reflects and blocks sound but has no motor. The wall defaults estimate
material from dimensions and respect a positive authored absorption value.
The visual wake, tint and clarity have no effect on audio.

Pause mutes the mix. Restart or change scenes to cancel sounds from the old
generation. `--screenshot` and headless runs keep the device closed. Use
`genos-audio-debug --scene boat --solo water` to capture the water layer.

### Live controls

In `--play`, use 1, 2 or 3 to relaunch on the river, lake or ocean. Press R to restart, P to pause, V to cycle cameras and F1 to hide or show the panel. With no step limit, **Loop** repeats an eight-second run with the current controls. **Wake** changes only the picture.

The panel shows horizontal speed over ground in m/s, volume displaced in m³ and heel in degrees. The thrust slider sets a steady force. W/S and A/D add drive and steering up to the same force limits as the command line. Changing the load or offset relaunches the hull. To check balance, pick the lake, let the crate settle and reverse its offset. The heel should change sign. Compare with an empty deck.

Run `cargo test -p genos-water controls` to check steering, pause, view and scene keys, a pointer press on Lake and a load change through the slider. The test steps the new hull and checks its displacement. For the overlay and draw together, run `genos-water --play --scene lake --second 0.6 --cargo 0 --thrust 6500 --steps 110 --screenshot`. The JSON should match the same fixed run with `--replay` in place of `--play` and no keyboard input.

### Ocean geometry

The [renderer](renderer.md#water-in-a-perspective-view) evaluates up to eight ocean waves on the GPU when local overrides lie outside the view square. Boats, wakes and the camera still query water on the CPU at the same simulation time. Run `cargo test -p genos-render --lib water_mesh` to check that zero and eight waves upload six vertices and a ninth wave keeps the full sampled surface.

### Tides and surf

Add `water tide 0.75 44712 0` after the ocean row to start at mean sea level on a rising tide.
For matched views, set the last number to `11178` for high water or `33534` for low water.
The water clock advances the tide and the waves together. Without a tide row the mean level stays fixed.
The amplitude must stay below the ocean depth. The minimum period is 1 second.

Use `Water::set_tide` for the same change at runtime. Sample the ocean outside a river or lake.
At high water the surface and depth both rise by the amplitude, plus local wave motion.
The bed stays fixed. The sample includes the vertical speed of the tide.
Run `cargo test -p genos-scene-lib --lib tide_moves` to check both extremes and the lake override.

Terrain scenes supply a 256 m square of seabed heights at 4 m intervals.
The patch moves in 32 m steps and updates when resident terrain changes.
Within it, the wave phase follows depth contours. The slope turns the wave toward the beach.
The effect fades into the authored swell between 1 and 4 m of depth and near the patch edge.
This is a local approximation. It does not solve wave transport around headlands.
Gameplay queries outside the patch use the original swell. Independent cameras can therefore sample different transitions.
Networked hull simulation needs a common patch or authoritative samples.

The GPU uses a shared cross section along each crest. It varies the depth where the crest tips over.
It interpolates foam strength between vertices and adds fine detail only inside the wash.
The folded lip and foam are visual. Buoyancy uses the underlying single-valued height.
The model follows the wavefront approach in [Malan, SIGGRAPH 2022](https://advances.realtimerendering.com/s2022/SIGGRAPH2022-Advances-Water-Malan.pdf#page=12).
Genos computes the shape analytically. It does not use a baked fluid simulation.

### Sandy shores

After the ocean, add `water beach x0 z0 x1 z1 height r g b` to enable sand
on gentle terrain in that rectangle. Use increasing X and Z bounds, metres
above mean water for the nominal upper edge and linear RGB for dry sand.
The material blends with the underlying terrain on steeper slopes and at
the strand and shelf. Keep the rectangle edges offshore. Low inland flats
inside the rectangle can also receive sand.

Both terrain shading paths read three vectors from the scene header.
They estimate the last crest from the shallow wave phase and the current
tide. Exposed sand lightens and loses gloss over several seconds before
the next crest. The estimate assumes a regular breaking wave. It does
not track individual splashes, wakes or flow behind rocks. Removing the
beach row leaves the original terrain and the same ocean for comparison.

### Wind at sea

Select **Ocean** and choose **Calm**, **Chop** or **Rough**. The first has no waves. Chop uses 9 m/s over 2,500 m and Rough uses 19 m/s over 6,500 m. **Scene** returns to the authored waves. Changing wind or load restarts the trial. Wind controls apply only to the ocean. Adjust **Heading** to compare head seas (180° at launch), waves from the side (90°) and following seas (0°). Adjust **Fetch** to change how far the wind has travelled over open water.

To measure the effect on the hull, run `cargo test -p genos-water switching_seas -- --nocapture`. This reports peak pitch and roll on the empty boat over eight seconds after two seconds of settling. A wave that only moves the surface image fails this check. With an explicit wind, the trial JSON includes speed, heading, fetch and the number of wave components. Use `--replay` to check identical inputs tick by tick.

[`WindSea::waves`](../../crates/physics/src/water/wind.rs) generates up to six Gerstner components at load time. The [JONSWAP equations](https://geo.libretexts.org/Bookshelves/Oceanography/Introduction_to_Physical_Oceanography_(Stewart)/16%3A_Ocean_Waves/16.4%3A_Ocean-Wave_Spectra) give the peak frequency, variance and relative energy in each band. The fully developed sea limits the variance and peak period. The six directions and frequency bands are fixed approximations. Genos solves the [finite-depth dispersion relation](https://web.mit.edu/13.012/www/handouts/2003/waves.pdf#page=7) for each wave. Both the renderer and the hull receive the resulting list.

The trial discards wavelengths below 2 m to keep four near-field grid cells per wave. Light winds can produce a flat surface. It limits the summed height to the shore cap and the summed horizontal compression to 0.65. The generated sea has a single depth and wind direction. There is no changing weather, wind force on the hull or local wave shelter behind obstacles. Use explicit wave components to specify swell independently of the wind.

### Surface and dive

Choose **Surface** with **V**. The camera holds its horizontal position and follows the local wave height. Drag **Eye** through zero to surface or dive. Pause on the lake to compare −0.01 m, zero and +0.01 m. At zero the hull crosses the [waterline](renderer.md#water-in-a-perspective-view). The visible part above it keeps its colour and the submerged part fades with distance. Try the same view in beam seas and watch the line tilt.

Run `cargo test -p genos-water the_surface_camera` to check the measured eye depth and identical physics reports against the follow view. The disabled camera capsule used to start at a different position for each view, which changed the replay hash even when the boats matched. All views now start the physics world from the same checkpoint.

### Water colour

Set the [appearance of each region](scene.md#water-regions) in the scene file. The river example has a murkier green tint. The lake has clearer water. The ocean keeps the original defaults. In **Play**, drag **Red**, **Green**, **Blue** or **Clarity** to preview the change without resetting the boat. **Restore** restores the scene or command-line values. Each of the three trial scenes remembers its own changes for this session.

Press **V** to cycle through **Under**, **Dive** and **Bed**. On the bed, look for moving lines of concentrated sunlight. Turn up clarity to see them at greater distances. Look for a brighter patch of sky overhead and a dimmer, bluer view through deeper water. The same [water lighting](renderer.md#water-colour) applies to the ocean, river and lake. Light changes leave the surface positions, clock, currents and hull forces alone.

## Place and inspect water

Edit the [region rows](scene.md#water-regions) in `debug/scenes/water.scene` and reopen with `cargo run -p genos-editor --bin genos-editor -- --scene water`. The editor displays water over the static bridge fixture. Use [`scene.water_sample`](editor/agent-inspection.md#water-at-a-point) with `{"x":0,"y":9.6,"z":0}` to check the road. At that XZ the surface is at 3 m. The deck is 6.6 m above water. Change Y to 2 and the reported immersion is 1 m. Placement currently uses the scene file. The editor has no water handles.

## Game use

Create regions with `add_ocean`, `add_lake` or `add_river`. Pass full widths in meters and speeds in m/s.
The last local region at XZ wins. The ocean fills the remaining area.
For rivers the nearest segment within its width supplies the surface and current. A tie uses the first segment.

Call `water.sample(WidePos::new(x, y, z), seconds)`. Outside every region it returns `None`.
Inside a region, `immersion` is surface height minus Y, even on a bridge.
A point under water has positive immersion no greater than `depth`. The sample includes the normal, velocity and region index.

```rust
use genos_math::Vec3;
use genos_physics::{Body, FloatBox, GRAVITY, World, step};

let mut world = World::new(GRAVITY);
world.water.add_ocean(0.0, 10.0, vec![])?;
let half = Vec3::new(2.0, 0.5, 1.0);
let mut hull = Body::cuboid(Vec3::Y * 0.25, 2_000.0, half);
hull.friction = 0.65;
let id = world.insert(hull);
world.set_buoyancy(id, vec![FloatBox::new(Vec3::ZERO, half)])?;
step(&mut world, 1.0 / 60.0);
let load = world.water_load(id);
```

Give each pontoon its own box in body coordinates. Keep the boxes disjoint.
Use an empty list to detach them. Call `Body::apply_impulse` at a local attachment rotated into world axes to drive the boat.
A floating body stays awake. A dry body follows the normal sleep rules.
The water clock advances once per physics step. `World::origin` offsets the local pose for each query.

## Probes

| Failure or input | Check |
|---|---|
| Bank, bed, slope, width, depth or signed clearance | `cargo test -p genos-physics --test water` checks the channel under a deck at 24 km. |
| Steep waves sample the wrong horizontal position | The `a_steep_wave` test catches the 61 mm error from 8 fixed-point iterations. The new check requires less than 0.01 mm error on this wave. |
| Wrong draft, density, velocity, drag area, damping, attitude or contact | `cargo test -p genos-physics --test buoyancy` checks the ADR reference, recovery, unloading, current against a pier, dry limits and motion after sleep. |
| Loose cargo freezes or slips | `cargo run -p genos-physics-debug -- --scene boat_load` reports pose height, displaced volume, force, heel, contacts and step time. At 480 ticks the 400 kg crate raised displacement from 2.0 to 2.400 m³. Heel settled at 7.97°. |
| Wrong box placement or torque | `World::float_boxes(id)` gives the local centers, sizes, drag areas and damping. `physics_body` and `World::water_load(id)` give the last wet count, lift, drag and torque. |
| Two boats meet | `cargo test -p genos-physics --test buoyancy two_afloat -- --nocapture` checks contact, momentum transfer, yaw and recovery after an offset hit. |
| Divergent replay | Repeat the debug command with `--replay` and `--checkpoint 240`. Both paths compare the pose, velocities and water time each tick. |

## Limits

River sections are straight with round ends. The direction can change abruptly at a bend.
Lakes use an even-odd polygon. Authored depth sets the water column. Local terrain steers the surf and clips its visible edge.
The sampler searches resident regions and river segments in order. One box uses 16 queries per tick.
The force model ignores variation across the width of a column and along its tilted axis.
The current and ambient waves remain prescribed. River wakes follow the
emission velocity through bends. Pier effects approximate local interference.
The solver does not trace reflections or propagate around solid obstacles.

## Networking

- Replicated state includes river pier locations in content and live wake history alongside body poses, velocities and the simulation tick.
- The server steps the hulls, cargo and wakes from game inputs.
- For prediction and rollback, restore the water snapshot and clock with the bodies and contacts. Interpolate remote bodies.
- Determinism: use identical content, box order, input and 60 Hz ticks in one process. Cross-platform bit equality remains untested.
- Headless server: the same physics crate samples water and steps bodies without a window or Vulkan. The wire codec remains future work.

## Decisions

[ADR 0053](../adr/0053-water-displacement.md) proposes this trial.
[ADR 0019](../adr/0019-reflections.md) defines wave shading and the shore cap.
[W10](world/plan.md#w10-water-roads-and-weather-hooks) reserves world data.
