# Audio

Audio plays loaded PCM. A positional source changes pitch, stereo image, and level as it moves. Resident world sounds can also travel through walls and return from nearby surfaces.

## Goal

A game can play several clips into one stereo stream. The stream can carry music, UI, and world sources together. World sources keep airborne Doppler, a left-right image, and distance. Solids on the direct path transmit or block the sound.

## Intent

The mix is 16-bit interleaved stereo at the device rate. Linux sends that mix to ALSA. Windows sends it to WASAPI. macOS sends it to CoreAudio. A third-party crate does not own the device.

A non-positional source has no pitch shift, no left-right image, no distance loss, and no wall loss. A one-shot goes silent after its samples. A loop continues.

Doppler uses still air at 343 m/s. Only the velocity component along the line between the source and the listener counts. Motion toward the other raises pitch. The sample amplitude falls with distance and stays finite up close. A source in front is balanced. A source to one side, including behind the listener, favors that side.

Each wall and solid has an absorption in nepers per meter. Zero leaves the level unchanged. The straight path takes the overlap with the resident box as thickness. The transmission is `exp(-absorption * thickness)`. Several solids on one path multiply.

The GPU pass is one compute dispatch on the renderer's Vulkan device. It reads the resident scene buffer that the light pass already keeps. Absorption sits in that occluder record. The dispatch does not present a swapchain image and does not upload a second copy of the occluders. A game can pass those gains back into the mix.

## Code

The crate is `crates/audio`, package `genos-audio`.

- `mix` and `mix_into` are in `src/mix.rs`. `mix_into` sums into a caller-owned buffer and does not allocate. `mix` quantizes that sum into the returned buffer. Both use unity bus gains.
- `Bus`, `BusGain`, and `BusGains` are in `src/bus.rs`. World, Music, and UI are the three sums. Master is their sum and is not a bus. `mix_buses` and `mix_into_buses` scale each source by its bus gain. `Bus::for_positional` sends a positional source to World and any other source to Music. UI is set explicitly. A non-finite or negative gain is silence.
- Sine, cosine, and the barrier exponential are the Cephes `sinf`, `cosf`, and `expf` polynomials in `src/poly.rs`, with range reduction. The mix does not call the platform math library for those and does not use a fused multiply-add.
- Doppler, balance, distance, and transmission are in `src/space.rs`.
- `src/propagation.rs` builds paths. Its `reflection` and `water` modules handle geometry and media. Its `playback` module mixes arrivals.
- `start_with` in `src/engine.rs` runs the `genos-audio` thread. It mixes one quantum and writes a `DevicePath`. ALSA, WASAPI, and CoreAudio stay open. The command ring holds 256 commands. A full ring drops the newest and counts `audio_command_drop`. The listener is a latest-wins slot.
- The frame copies `listener_state` from `crates/scene` into that slot. `genos-audio` does not depend on `genos-scene`.
- `cook_ima` in `crates/load/src/adpcm.rs` writes the cooked record. A clip over 2 seconds and over 256 KiB is disk-fed: `genos-audio-io` decodes into a 200 ms ring. An empty ring fades 64 frames and counts `audio_underrun`.
- `apply_reverb` in `src/reverb.rs` adds one Schroeder tail. The listener's smallest containing zone wins. Low, and a listener outside every zone, leave the dry buffer unchanged. The tail wets the World bus. `mix_bus_into` renders Music and UI, and those buses are added after the tail.
- `Renderer::transmission_gains` is in `crates/render/src/gpu.rs`. The shader is `crates/render/shaders/transmit.comp`.

`crates/audio-check` calls `mix`. It does not copy the mixer.

## Game use

### Game controls

Register the game's buckets once with `start_audio`. Each bucket belongs to a World, Music or UI bus.
Each play needs one registered bucket. Empty lists, blank names and duplicate names fail at startup.
Use `audio.buckets()` to populate a game's mixer and clone an `AudioBucket` for each system that uses it.
Game systems never have to allocate numeric voice ids.

```rust
let mut audio = start_audio(device, clips, &[
    ("vehicles", Bus::World), ("speech", Bus::World), ("menu", Bus::Ui),
])?;
let vehicles = audio.bucket("vehicles").ok_or("missing vehicles")?;
let engine = vehicles.play_loop_at(0, vehicle_position)?;
engine.set_mix(0.6, 1.0)?;
audio.update(SpatialFrame::new(listener, surfaces, vec![]))?;

// On a later simulation tick
engine.set_position(vehicle_position)?;
engine.set_mix(0.85, 1.4)?;
vehicles.volume().set(0.7)?;
audio.master().set(0.8)?;
audio.update(SpatialFrame::new(listener, next_surfaces, vec![]))?;

// When the vehicle shuts down
let stopped = engine.stop();
```

Call `update` once each simulation tick after gameplay has issued its requests. Rendering can run at a different rate.
This captures pending plays and loop positions with the listener and geometry for that tick.
Use `with_water` as described below. The path worker traces the captured state. No game system has to wait for an audio buffer.
Passing raw commands into `GameAudio::update` fails with `RawCommands`.
If submission returns `Busy` or tracing rejects a frame, submit a fresh scene on the next tick. The original play stays queued.
Concurrently edited controls can return `Busy`. Retry the desired value on the next tick.
A request that arrives during capture can wait one tick.

For an independent simulation thread, call `audio.begin_tick(generation, tick)` before issuing sounds, then call `update` with the listener, solids, and water clock from that same step.
Once enabled, the stamp must increase with each successful submission. `StaleTick` rejects duplicate or out-of-order updates.
Increment the generation before issuing plays for a new world. This cancels pending plays, fades old voices and preserves bucket and master settings.
Slots in a fade become available once the device finishes that fade. Use the simulation thread as the tick owner.
A busy queue can delay separate splash events until the next successful tick. Each accepted play has a reserved voice, so two splashes still produce two sounds.
They use the next submitted geometry and can start in the same buffer. This preserves events without reconstructing the missed timing.

`audio.last_tick()` reports the latest available stamp published by the path worker for this generation.
`listener_water` is the shared physics `Water::sample` at that listener position and wave time. It includes immersion, bed depth, surface height, normal and water velocity.
The probe can skip an update during a simultaneous read. Neither playback nor the simulation waits for it.
Run `cargo test -p genos-audio --test game` to check a flowing river, a reset, stale updates and two splashes through a stalled device.

Use `play` for a one-shot and `play_loop` for a repeating clip. These preserve stereo.
For World sounds, `play_at` and `play_loop_at` place a mono source in the scene.
Keep the returned `VoiceHandle` to call `set_volume`, `set_pitch`, `set_mix(volume, pitch)`, `set_position` or `stop`.
Dropping the handle lets playback continue. A stopped or finished handle cannot affect the next occupant of the slot.
`state()` reports Queued, Playing, Stopping or Finished. Playing includes muted sounds and travel time.
`settings()` returns the target volume and pitch. `bucket()`, `clip()`, `looping()` and `is_playing()` identify what is running.

Volume, pitch and stop reach the device even when simulation pauses.
The volume multiplier is voice × bucket × master. Each ranges from 0 to 1 in linear amplitude.
`level()` reads the dial. `mute(true)` preserves its setting and the playhead. `muted()` reads that switch.
The device samples the master once and each active bucket once per buffer.
A pitch ratio of 2 plays the loop twice as fast and one octave higher. The accepted range is 0.125 to 8.
Playback uses linear interpolation. Choose a loop whose end joins its start cleanly.
A new sound uses its initial settings immediately. Later changes and stops ramp for 5 ms.
Volume controls affect the current output. Each echo reads pitch at the emission time.
A voice retains 128 pitch targets including its initial speed. Older arrivals interpolate between known playback positions.

| Failure | Probe |
|---|---|
| Unknown sound or missing bucket | `bucket` returns `None` for unknown names. `UnknownClip` rejects an invalid resident index. |
| Busy or stale voice | `NoFreeVoice` means all 32 slots were unavailable. `Finished` rejects stale edits. `stop` returns false for a repeated stop. |
| Clocks or level changes disturb playback | Run `cargo test -p genos-audio --test game` for cancellation, simultaneous sounds, slot reuse, movement, pitch and volume. |
| A delay spans too many pitch edits | `audio_pitch_history_misses` counts affected voices per buffer. The impulse pair test checks that later edits leave earlier echoes intact. |

Run `cargo run --release -p genos-audio-debug -- --controls loop.wav` with a 16-bit PCM WAV.
Open `genos-debug/audio/controls.wav`. The game starts one loop at 1×, raises pitch and volume from 1.5 to 3.5 s, then drops from 1.8× to 0.9× between 4.5 and 5.5 s.
The bucket turns down at 5.5 s, the master mutes at 6 s and playback resumes at 6.5 s. The handle stops at 7.5 s.
Between 6.75 and 7.25 seconds the listener filter cuts high frequencies.
`Stream::set_muffle` and `GameAudio::set_muffle` take the current filter intensity from zero to one.
`AudioStats::muffle` reports it. The device thread reads this value once per quantum.
A single pole per channel filters the summed samples before quantization. Zero bypasses the filter.
Check `controls.json` for the target values and states, and `controls.png` for silence during mute and after stop.
This probe uses the live threads with a stepped fake device. Pass `--out DIR` to change the output root.

`Stream::set_peak_limit` sets a sample ceiling as a fraction of full scale in (0, 1].
`AudioStats::peak_limit` reports the setting. Zero (the default) and invalid values bypass the limiter.
The callback reads the ceiling once per quantum after muffling. It reduces both channels together
on the first loud frame and restores unity gain linearly over at most 80 ms. It adds no lookahead delay.
Run `cargo test -p genos-audio --test stream stereo_peak_limit` to check the output.

`Stream::push_batch` publishes commands together to the 256-slot ring. If the remaining slots
cannot fit the entire batch, the call returns false and `audio_command_drop` counts every command
in the rejected batch. Use a batch for simultaneous layers that must start in the same period.

Run `cargo run --release -p genos-audio-debug -- --scene peaks` to record the same two layers with the
limiter off and then at half scale. The first 10 ms should be silent. The ring had only one slot
left and rejected both commands. In `genos-debug/audio/peaks.json`, check for two command drops,
zero rejected peak, and a limited peak of 16,384 with the left channel at half the right.
The quieter tone should recover to 8,000 by 100 ms. Compare the two bursts in `peaks.png` and `peaks.wav`.

### Low-level mixing

Load PCM with `genos-load`. Build a `Listener` and one `Source` per clip. Call `mix` with the barriers, the device rate, and the frame count. A realtime caller keeps the stereo buffer and calls `mix_into`.

Set `positional` to false for music and UI. Set `bus` with `Bus::for_positional`, or set `Bus::Ui` for a click. `Command::SetBusGain` changes one bus. Set `looping` to keep a clip playing. Set `transmission` when `Renderer::transmission_gains` already computed that source.

The lower-level API uses `start_with` and `Stream::push`. After the camera step it copies `listener_state` into `Listener` and calls `Stream::set_listener`. It does not open the device per buffer. Open one `Renderer`. Call `retain_scene` when the solids change and the frame will not draw. A draw also refreshes that same resident scene when the light data changes. Call `transmission_gains` with the listener and the source positions.

## Propagation

### Low-level spatial playback

Call `start_spatial(device, clips)` once for resident clips. The game supplies a `SpatialFrame` after the camera and physics step.
Use `SpatialFrame::new(listener, surfaces, commands)` and share unchanged surfaces through `Arc<[Surface]>`.
For water, chain `.with_water(Arc::clone(&water), world.origin, f32_from_f64(world.water_seconds))`.
Share the water regions until they change. Poses, the origin and the wave clock must describe the same instant.

`SpatialStream::try_submit` returns without waiting for tracing or playback. Only one frame can wait behind the active calculation.
On `TrySendError::Full(frame)`, retain its events in order for retry with the latest pose. On disconnection, reopen the stream.
Send up to 32 commands per frame. A positional World `Play` starts propagation.
The worker tracks loops across frames, including frames with no commands. Use `SetPose` to move a loop and `Stop` to release it.
One-shots keep their initial paths. Explicit `SetPaths` or `PlayPropagated` transfers path updates back to the caller.
Music and UI pass through. `stop` joins both threads at shutdown.

In this mode `genos-audio-paths` takes the frame thread's role as the sole producer of the device ring in ADR 0041.
It traces, validates and publishes the batch in one operation. The mixer snapshots the available commands at the start of each buffer.
While the game or path worker stalls, `genos-audio` keeps playing with the last complete paths. New events wait for publication.
The OS schedules the two threads. Neither reserves a CPU core.

Run `cargo run --release -p genos-audio-debug -- --threads` for a headless check with 32 loops.
It prints three thread ids, 100 timings and the number of 10 ms device buffers completed during a 120 ms frame stall.
The fake output starts halfway through one period. `periods_at_resume` counts completed writes when the frame wakes.
`silent_periods` checks all 12 captured buffers. This measures thread separation and excludes a physical sound device.
Three release runs on the Ryzen 7 9800X3D each completed 12 buffers during the pause, with zero silent buffers and drops.
This probe uses the game API and changes pitch on all 32 handles before each submission.
The 32 control updates took 0.41 µs at the median. Submission with shared geometry took 0.95–1.03 µs.
Worker preparation took 17.22–17.32 µs. The median time from releasing the fake device to observing its completed 10 ms buffer was 1.17 ms.
The first 100 buffers run unpaced for these measurements. The real-time pause follows them.

| Failure | Probe |
|---|---|
| Input outruns tracing or playback | `SpatialStats::busy` counts immediate returns. `published` counts complete batches. `last_trace_ns` times the last successful calculation. |
| Invalid clip, voice, geometry, pose, clock or batch size | `rejected` counts whole batches discarded by the worker. The previous loops survive. |
| Playback stops when game updates pause | Run `cargo test -p genos-audio --test spatial` for the delayed underwater impulse, inverted echo, loop movement and event retry. Check `SpatialStats::audio` for device failures and drops. |

### Manual and offline paths

For synchronous control, build an `AcousticScene` on the calling thread.
Give it up to 32 nearby `Surface` boxes. Reuse the direct `Barrier` bounds and absorption.
Assign a stable id to each box, including moving solids.
Set the pressure multiplier `reflection` between 0 and 1.
Use `cutoff_hz` for transmission and `reflection_hz` for a bounce. Zero bypasses the filter.
The mixer uses a minimum nonzero cutoff of 10 Hz.

Call `scene.trace(source_position, &listener)`. Pass its result in `Command::PlayPropagated { voice, clip, looping, gain, paths }`.
After motion, trace again and send `Command::SetPaths { voice, paths }`. The snapshot includes listener orientation.
Use `SetPose` and `SetTransmission` for ordinary voices only.
A propagated voice uses the World bus. Requesting a disk clip increments `audio_voice_drop`.
The 256-slot command ring drops and counts a full-ring write. The callback consumes at most 256 commands per quantum.
It reads the ordinary listener slot once. If a pose update overlaps that read, the mixer keeps the last complete pose.
`AudioStats::audio_listener_reuse` counts those buffers. The next buffer can take the new pose.
Run `cargo test -p genos-audio --lib a_paused_pose_writer` to check that a stalled update cannot block device output.

The CPU uses image sources and finite faces. It considers up to 8 faces with a valid single reflection, ranked by unoccluded amplitude.
It checks ordered pairs of those faces on distinct boxes. Each leg uses the same thickness test as the direct path.
All crossings attenuate. The 4 lowest cutoffs on a path filter its samples in series.
The direct sound and up to 4 strongest echoes arrive from the direction of their last segment.
Each delay rounds to the nearest device frame. The callback reads the resident clip at that offset.
It never casts rays or allocates delay buffers.

A loop tracks changes in path length. Its variable delay supplies the pitch shift.
Gain and filter changes ease over samples. Up to 4 extra taps can fade out.
After emission a one-shot keeps its routes and arrival times. Updates can still change its gain, direction and filters.
For an offline mix, create one `Propagation::new(&paths)` per voice.
Call `update` after motion. Add each voice to a cleared stereo buffer with `mix_into`. Call `quantize_into` once on the sum.

### Listen and measure

Run `cargo run --release -p genos-audio-debug -- --compare recording.wav` with a 16-bit PCM mono or stereo clip up to 10 seconds long.
Open `genos-debug/audio/comparison.wav`. The four passes play the same centered source dry, with side wall echoes, through a 30 cm wall, and across the waterline to a submerged listener.
Each pass uses the same mono sum and 48 kHz resampling. The time slot rounds the input up to the next half second and adds half a second for tails and separation.
The comparison matches stereo RMS across equal slots and scales the loudest peak to 28,000. This exposes changes in tone and timing while compensating for the real drop in level.

Read `passes` in `comparison.json` for the start times and gain corrections. `snapshots` records the original path gains and filters.
A separate clear 12 m path checks the source against the dry mix. `direct_delay_frames` should be 1679.
After correcting distance and time, `direct_residual_pcm` measures the maximum sample difference before quantization.
A value below 1 means the difference is smaller than one 16-bit PCM step. Use `--out DIR` to keep several comparisons.
The short synthetic bursts below are timing probes.

```sh
cargo run --release -p genos-audio-debug -- --scene echo
cargo test -p genos-audio --test propagation
```

Open `genos-debug/audio/echo.wav`. Three 12 ms bursts pass through a short screen between two walls.
Listen for separate right and left echoes. The last pair returns after two bounces.
The PNG plots left above right with a shared peak scale. The JSON includes the PCM hash and timings in microseconds.
`--scene echo` is the default. `--out DIR` replaces the root `./genos-debug`. Each run replaces the same three files.
Use `-h` or `--help` to list the arguments. No device or display is necessary.

| Failure | Probe |
|---|---|
| Sound arrives early or on the wrong side | Compare `first_frame` and the PNG to each path's `meters`, `ms`, `frame`, `route` and `direction`. |
| A wall blocks the wrong frequencies | Check `crossings`, `cutoffs_hz`, `gain` and the pressure gains at 125, 1000 and 8000 Hz. `Arrival::gain_at` accepts any band. |
| A reflection sounds like transmission | The 41 m panel in `a_reflection_only_touches_the_surface` must add zero crossings. An endpoint on the face has no thickness. |
| A wall closes during flight | `a_wall_closed_during_flight` checks that a 500 Hz wall filters the first arrival at frame 4800. |
| Motion repeats a shot or loses an echo | `a_pose_update_cannot_replay_an_impulse_while_an_echo_is_in_flight` checks for just two hits at frames 140 and 2939. |
| Missing echoes or overload | Check `omitted_faces`, `omitted_echoes`, `clipped`, `trace_us`, `mix_us` and stream drop counters. |

On a Ryzen 7 9800X3D, one release run took 0.57 µs median to trace and 40.86 µs median to mix.
The 95th percentiles were 1.21 and 46.05 µs over 180 buffers of 480 frames, one voice and five paths.
The previous straight mix plays at frame 0. This 5 m path starts at frame 700, then echoes at 4374, 8276, 12188 and 13027.

### Water and moving sources

```sh
cargo run --release -p genos-audio-debug -- --scene river --view dip
cargo run --release -p genos-audio-debug -- --scene ocean --view under
cargo test -p genos-audio --test water
cargo test -p genos-audio-debug
```

Choose `--scene river`, `lake` or `ocean` for the [boat trial](water.md).
The fixture loads the shared bridge, launches a buoyant hull and steps 6 seconds at 60 Hz.
This example generates separate engine and propeller tones at a motor target of 2.5 m/s. Use [the boat replay](#compare-the-recordings) to test a project bank with bow wash and waves.
The default `--view dip` crosses the surface at 1.5 and 4.5 seconds.
The fixed listener views are `open`, `deck`, `under` and `dive`.
Open `genos-debug/audio/river-dip.wav` or the matching file for your scene and view.
The waveform starts on the left, shifts toward the underwater propeller and ends on the right.

The command prints a summary. Open the JSON at `report` for the snapshots.
Each snapshot gives the tick, simulation seconds, listener immersion, engine X and both sets of paths.
Check `source_medium` and `listener_medium` separately.
The engine can reach a diver through both the hull and the waterline.
At tick 168 on the river, the engine passes X = 0 under the deck.
The return from surface 9, side 2, comes from the underside of the road.
Surface 10 is the moving hull. Surfaces 1 and 5 are the banks.
Sides 0 to 5 mean −X, +X, −Y, +Y, −Z and +Z.
The wall and hull materials are illustrative. Optical tint, clarity and reflectance have no effect.

Use `AcousticScene::new(&surfaces)?.with_world(&world)` after the physics step.
Pass local source and listener positions to `trace`.
For a scene without physics, use `with_water(&water, origin, seconds)` with the scene clock.
Both use [`Water::sample`](water.md#game-use) with a wide world position.
`water_sample` exposes the column, normal and velocity to a caller that generates contact, bubble or wake sounds.
`medium_at` treats a bridge and a point below the bed as dry.
A game decides which sounds to start. Update the paths of a continuous sound across a wave without replaying the clip.

The model uses [20 °C reference speeds](https://dbauer.physics.ucla.edu/5b/20-sound-waves/) of 343 m/s in air and 1480 m/s in water.
Each leg adds its air and water travel times. A 3.43 m air segment and 14.8 m water segment take 20 ms together.
The wet length probe is `water_meters`.
`interface_crossings` is an effective count. An endpoint within 12 cm of the surface blends between media.
Each complete crossing multiplies the amplitude by 0.034. A separate 950 Hz pole muffles the path.
A surface return uses 0.94 amplitude and a 6500 Hz pole. Underwater it reverses polarity.
These are fixed approximations for playback. They do not model salinity, temperature changes, refraction or the angular response of the interface.

Each leg uses 8 intervals. The solver clips against the local top and bed and bisects a bank transition 8 times.
A water reflection uses two local tangent estimates. The solver rejects it when another sampled interface interrupts a leg.
Narrow features between samples can escape detection. The water query cost also depends on resident regions and wave count.
A hull uses its current axis-aligned bounds. Sound travels through that box at the surrounding medium speed.
A separate wall absorption and cutoff describe material loss.

| Failure | Probe |
|---|---|
| A wave muffles a dry path | `a_dry_path_just_above_wave_crests` checks 8 m above 4 crests with 1 cm clearance. Only actual interior crossings count. |
| An override leaves an impossible echo | `a_dry_local_override` checks a 4 m air gap across a submerged path and rejects the surface return. |
| A dip clicks or repeats a sound | `a_wave_crosses_the_listener` bounds adjacent sample changes on a steady tone. The passage test checks stereo motion, clipping and replay. |
| Waterline or wall response is wrong | `an_interface_adds_both_flight_times` measures the impulse at 125, 1000 and 8000 Hz in both directions. |

One ocean dip on the same CPU took 40.13 µs median to build the two path sets and 122.09 µs to mix 800 frames.
The 95th percentiles were 106.02 and 174.88 µs over 360 ticks.
Path time includes the moving bounds. Mix time includes path updates. Both exclude physics, file output and reporting.

### Measure the 32-voice mix

Run `cargo run --release -p genos-audio-debug -- --bench` on an idle CPU.
This mode prints JSON without writing files. It uses the echo scene and a 480-frame loop.
The benchmark warms up for 40 buffers and measures 100 more at 48 kHz.
Each iteration mixes the ordinary voices, traces 32 sources and mixes their 160 paths.
Both mixes include quantization. The propagation mix also includes voice updates.
The command rejects silent results and a missing path. It excludes the command ring and device write.

Five release runs on the Ryzen 7 9800X3D gave these CPU times in microseconds.
Each column summarizes the five runs. The last column is the slowest individual measurement.

| Operation | Median of medians | Median of 95th percentiles | Maximum |
|---|---:|---:|---:|
| Ordinary mix | 98.49 | 102.06 | 159.73 |
| Synchronous path calculation | 16.83 | 17.31 | 25.28 |
| Mix with four echoes per voice | 934.05 | 948.74 | 1124.33 |

The propagated mix took about 0.84 ms more per 10 ms buffer at the median.
This is a steady room with three boxes. Moving water, other hardware and concurrent workloads can change that cost.

## Limits

There is no HRTF, no elevation cue, and no surround layout. The ordinary mix still uses broadband direct transmission without delay.
The propagation stage of [ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md) is partial.
Callers supply nearby boxes and material values. There is no physics broadphase query, portal solver, diffraction, air absorption or diffuse send.
The CPU approximation can miss double bounces on faces without a valid single bounce. The GPU pass is unchanged. A reverb zone is one Schroeder tail. Low does not step it.

The loader does not open a device. The cooked clip is IMA ADPCM. Voice chat, MIDI, and synthesis are not in this crate.

The transmission pass reads the resident occluder bounds and absorption. The camera scene does not open a sound device.

WASAPI and CoreAudio are not run from this Linux machine.

A console crate implements `DevicePath` outside this repository. `debug/audio` runs headless. Projects can register a local replay panel and live controls as described under [Studio](#studio). The bus-gain probes are `AudioStats::world_gain`, `music_gain`, and `ui_gain`.

`cargo test -p genos-audio` hashes the mix of `tests/golden/tape.pcm` at 48 kHz. The expected digest is `tests/golden/positional.sha256`. Unity bus gains match that digest. `tests/golden/music_silent.sha256` is the same tape with a music source whose bus gain is 0, so the digest matches the positional hash. A third digest, `tests/golden/paths.sha256`, covers loop wrap, a Doppler cursor that wraps, a non-trivial exp reduction, an `i16` clip, and two voices. Those tests do not open a device.

## Networking

- **Replicated state.** None. The mixed buffer stays in the process that called `mix`.
- **Authority.** That process.
- **Prediction / rollback.** None. `mix` does not rewind.
- **Determinism.** `mix` is a pure function of its arguments at unity bus gains. `mix_buses` is a pure function of its arguments, including the bus gains. The stored-tape hash is the check. Bus gains stay in the process. The echo replay hashes its quantized samples. Boat replay checks repeatability in one process. Cross-platform wave replay remains unverified. Timing values are outside the hash.
- **Headless server.** No sound device. The server does not call `submit`. The design's play-command lines replace this section in the commit that sends them.

## Decisions

[ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md) keeps third-party crates off the audio device. [ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md) (accepted) keeps this mix and these device outputs. Loading stays decode-only. See [Loading](loading.md).

## Project audio banks

The game supplies its own 16-bit PCM WAV files and a JSON bank. The editor and interactive water trial look for `assets/audio.json` in the working directory. Without that file they skip sound sampling and leave the audio device closed. Pass `--audio-bank FILE` to either program or to a field scene in `genos-audio-debug` to select a different bank.

Paths in `clips` are relative to the bank's directory. Absolute paths, parent components, duplicate roles and unknown roles fail the load. Put new roles in a separate `optional_clips` object when older builds must still play the bank. The loader skips unknown optional roles. It checks recognized roles and their WAV paths in both objects.

A project can supply a subset of the roles. For example, a river scene can use just this file.

```json
{"clips":{"waves":"audio/lapping.wav","river":"audio/current.wav"}}
```

The following roles feed the seven mixer buckets. A running engine needs all three loops, their increasing reference speeds in `rpm` and two adjacent loop correlations in `correlation`. For example, add `"rpm":[800,1500,3000]` and `"correlation":[0.0,0.0]` alongside `clips` for three unrelated loops at those speeds. Use correlation 0 for independent loops and 1 for identical signals at matching pitch. Align loop boundaries to complete cycles. Use the same crank phase for all three starts.

| Bucket | Clip roles |
| --- | --- |
| engine | run, fan, start, crank, release, idle, rev, load, stop |
| cab | cab |
| wind | glass |
| trees | leaves, creak |
| water | waves, river, wash |
| outboard | outboard, power |
| propeller | prop |

### Vehicle and environment playback

Use `genos_audio::environment::Soundscape::open(device, bank_path)` to run this library on a device or a stepped capture. `update(generation, dt, frame, environment)` takes seconds and local positions in metres. Supply an empty command list. A new generation cancels old sounds. The same generation keeps each active loop on one handle as pitch, gain and position change. Read `levels()` for source values and `audio().stats()` for worker timing, rejection and drop counters. All seven World buckets follow `audio().master()`. A game can still supply its own clips and bucket names through `start_audio`.

`LiveAudio::update_with_gain` takes a linear amplitude from 0 to 1 and
sets the master level before submitting the current sources. The level
takes effect on the first frame after the bank loads. `LiveAudio::update`
uses unity gain. Muting preserves the level. Run `cargo test -p genos-audio
--lib environment_level_applies_on_load` to check this with a null device.

The editor and water trial use `LiveAudio`. Project previews can supply [boat sources](editor/README.md#preview-project-controls). The mixer samples the current physical wake field, including the update that clears the last wake. Its first audible input starts a loader thread for the resident bank and device. The simulation polls for completion without waiting. It starts from the latest state, so brief events during loading can be missed. A device or decode failure reports once and leaves simulation running. The path worker traces poses and the device thread mixes them. A stalled caller holds the last controls until its next update. Supply the missing or invalid file named in the diagnostic and restart the session. Changing a bank requires no engine build.

| Bucket | What drives it |
| --- | --- |
| `engine` | Enter at rest to hear RUN, a low fan, START, cranking, release, a brief flare and idle. Exit to cut the engine. Changing view keeps it running. Joining a moving vehicle or supplying RPM skips ignition. |
| `cab` | Dirt-road rattle rises with road speed inside the cab. It assumes a rough road on every terrain material. |
| `wind` | In the cab the gain rises with the square of incoming front airspeed above 6 m/s and reaches its maximum at 31 m/s. A headwind brings the onset forward. |
| `trees` | Leaves respond to a gust above 4 m/s. Strong wind and crown deflection can trigger a branch creak with a cooldown. |
| `water` | Local vertical velocity drives wave level. Horizontal current adds river lapping. Bow wash follows speed relative to the water and downward bow motion while wet. |
| `outboard` | Absolute thrust blends idle and loaded loops above the hull. Reverse also raises revs. |
| `propeller` | A separate filtered motor recording follows the stern below the waterline. Hull, waterline and wall losses depend on the listener. A dry hull loses wash and propeller. |

### Running engine

The road preview estimates shaft speed from road speed and pedal position. Games can supply `Drive::rpm` for a gearbox, including a downshift at constant road speed. The mixer keeps three handles turning together through each crossfade. It transposes the upper loop above its reference speed. The preheat delay controls playback timing only.

The replay `--scene revs` uses the bank's three reference speeds without starter, road or wind. Compare idle at 0–3 seconds, light revs at 4–6, load at 7.5–9.5 and the return to idle by 12. Check that the engine stays audible above 200 Hz. An earlier test missed a 9.3 dB loss there because most power went into bass. Inspect the RPM curve in `revs.json` and compare the levels in the mixed WAV. The game sets the expected timbre and loudness.

### Compare the recordings

Build `genos-audio-debug` in the engine checkout. Run the examples below from a project with a complete bank and the binary on your path. The field scenes drive the same game controls and audio threads as live playback. A stepped output device records stereo PCM at 48 kHz without using speakers. Set `--out DIR` to replace the default `./genos-debug` root. Each command writes a WAV, waveform PNG and JSON report in its `audio` directory.

```sh
genos-audio-debug --scene revs
genos-audio-debug --scene start
genos-audio-debug --scene cold
genos-audio-debug --scene drive
genos-audio-debug --scene drive --solo engine
genos-audio-debug --scene drive --solo cab
genos-audio-debug --scene drive --solo wind
genos-audio-debug --scene grove
genos-audio-debug --scene boat
genos-audio-debug --scene boat --solo water
genos-audio-debug --scene boat --view dip --solo propeller
```

In `start.wav`, listen for the switch, cranking at 0.6 s, idle at 2–4 s, a loaded climb at 5–7 s, coasting, then shutdown at 11 s. In `cold.wav` the longer wait shifts cranking to 7.7 s. In `drive.wav` the car reaches 32 m/s at 7 s and slows from 10 s. The input wind varies during the run. In `grove.wav` the gust rises from 3 to 15 m/s and subsides. The nearby crown sits to the left.

The boat starts on the river. It powers up from 1.25 to 3.4 s and cuts throttle between 6.2 and 7.8 s. The default `--view aboard` follows the hull. Use `dip`, `open`, `deck`, `under` or `dive` for the same camera paths as the six-second passage probe. The engine moves past the bridge while the water stays local to the listener.

Use `--solo` with a bucket from the table to mute all others. Compare `drive-engine.wav` with `drive.wav` at the same timestamp and volume. Each file preserves the original mix gain and has a 20 ms end fade. Find the original loop and one-shot WAVs in the project bank. Run `--compare` on a short recording to isolate the effect of the acoustic paths.

Check `full_scale` for saturated samples and compare `sha256` on repeat runs. Check `snapshots` every 250 ms for speed, RPM, starts, front airspeed, gain targets and creak count. The CLI reports submission and path tracing time in microseconds. It fails on rejected updates, dropped voices, dropped commands or missing pitch history. These offline timings exclude device latency.


## Studio

Use the 48 kHz resident stream for interactive mixing. The project maps names to
group IDs 0–15. Master is 16. Call `Stream::set_mix` with a `dsp::Mix` from
the single command producer. It validates the complete graph and sends all strips
in topological order as one batch. Invalid curves, unknown sends, cycles and a
full ring leave the running graph intact. Use `Group::default()` to bypass a strip.
A neutral EQ must preserve accumulation order even with a nonzero centre frequency.
The regression test is `cargo test -p genos-audio --test dsp flat_eq`.

1. Use `allocation::allocate` to plan free slots and whole events to replace.
   The caller supplies reservations and scores. Commit the plan only after
   `push_batch` succeeds. Release is in milliseconds, 0–100. Each slot has
   room for one fading predecessor.
2. In one batch, follow each Play with Route (event, layer, group, pitch and
   source effects), optional Spatial and optional Reverb commands. Spatial
   schedules an absolute frame, with zero meaning immediate playback.
   Use `frame()` for the next writable block. Late events begin at the first
   available frame. Inspect `last_start(voice)` and `late_commands()`.
   A unit direction keeps distance loss with the caller. The analytic ear
   model adds directional delay and spectral cues. Use ordinary panning on
   speakers. The optional transmission filter uses authored material and
   thickness coefficients. The caller tests visibility for each proposed
   bend and supplies updated geometry on later events.
3. Each strip supports filters, peaking EQ, transient shaping, compression
   with an optional sidechain, saturation, width and one pre/post send.
   Set the linear true-peak ceiling above zero to enable four-phase
   interpolation and 16 frames of lookahead. It protects only this stream.
   Monitor solo and mute preserve allocation, sidechains and the full mix's
   limiter gain. Use `meter` for peak, RMS, gain reduction, clips and active
   voices, `stats` for ring and device failures and `max_callback_us` for
   the maximum render time before device write.
4. Pass up to eight stereo late responses to `start_with_impulses`, each at
   most 96,000 frames. Prepare and trim them offline. The shared mono send
   uses 256-frame partitions and adds 256 frames of latency. Keep traced
   early paths out of the response. Monitor history is separate. The
   existing algorithmic reverb is cheaper for long tails.

Run `cargo run --release -p genos-audio-debug -- --scene studio` to capture
a routed burst, compare a one-second convolution with algorithmic reverb
and inspect latency, sidechain, limiter and CPU readings. Use `--scene spatial`
for six speaker cues and six headphone cues. Record directions before opening
the answer key. WAV, PNG and JSON go under `genos-debug/audio` or `--out DIR`
followed by `audio`. Use `--scene peaks` for the intentional ring rejection
and legacy stereo limiter check. These probes use held device periods and
exclude output hardware latency.

The project editor registers a frame-thread handler with
`genos_editor::preview::audio_controls::register`. Read `audio.get_settings`
and submit an object under `settings` to `audio.set_settings`. The project
owns the schema, validation, names and persistence. With no preview handler,
commands report that no controls are registered. For repeatable audition,
`genos_editor::audio_workstation::serve` serves a project panel and bounded
JSON commands on loopback. Registration and audition are local to the editor.
No replay or DSP settings are sent to servers, replicated, predicted or rolled
back. Server simulation and AI use their own acoustic rules.

### Distance and environment audition

Open `/listen` on the workstation to render an isolated recording. Projects
provide two JSON commands on the same loopback `POST /cmd` endpoint.

- `{"op":"sources"}` returns `sources` and `environments` arrays of display names.
- `{"op":"audition","source":"Example","scene":"Dry","metres":10,"reflections":1,"tail_db":0}`
  selects a project clip and optional stereo impulse. Call
  `genos_editor::audio_workstation::audition` with that data. Return one JSON
  line giving `delay` in seconds, `cutoff` in Hz, linear `gain` and `send`,
  then signed 16-bit little-endian stereo frames at 48 kHz.

The held device runs the Genos mixer. The source must be mono 48 kHz and
at most ten seconds. The audition uses the existing air filter, a compressed
inverse-square-root amplitude curve with unity gain inside one metre and
a relative reflection send that increases with distance. These are listening
presets. They do not trace geometry. Tail trim preserves the first 25 ms and
ramps to the selected gain by 200 ms across the whole recording.

The browser schedules optional travel time at 343 m/s and can compensate
the distance gain up to available peak headroom. The URL fragment records
temporary controls. These controls never write engine settings. Run
`cargo test -p genos-editor --lib audio_workstation` to check the captured
attack, distant filtering, delayed room return and invalid distance handling.

## Shared desktop output

Call `genos_audio::output::share_environment()` before opening a project
preview. Pass `output::SharedOutput::default()` to each other
`start_with` or `start_with_impulses` stream that should share its device.
The first connection opens the desktop device and the last closes it.
Direct device paths and offline renders remain independent.

Up to eight 48 kHz stereo producers each queue at most two 480-frame periods
(20 ms). The output thread sums available periods in floating point. An empty
queue contributes silence. One linked stereo limiter checks four phases and
delays the sum by 16 frames (0.33 ms) before quantization. Device buffering
and any source effects add latency. This stage cannot repair clipping inside a
producer or control audio from other applications.

Read `output::stats()` outside the audio thread. It reports hardware periods,
empty periods per started producer, device write errors and periods with gain
reduction, including recovery. Run the silent three-stream device check with
`cargo test -p genos-audio --lib shared_desktop_silence -- --ignored --nocapture`.
For repeatable overload tests put three stereo 48 kHz signed little-endian
16-bit captures of at least ten seconds in `genos-debug/audio/overlap/` as
`1.raw`, `2.raw` and `3.raw`. Run
`cargo test -p genos-audio --lib replay_shared_output -- --ignored --nocapture`
and measure `protected.raw` in that directory. This path replaces the hardware
clock with a held device so each stream starts at frame zero.

## Push-to-talk voice

Use one `genos_audio::voice::VoiceChat` per client session. On Linux,
`set_transmitting(true)` opens the default ALSA input on a worker.
Drain `capture()` each tick for normalized mono frames of 320 samples at
16 kHz. Releasing the button must call `set_transmitting(false)` to discard
pending samples immediately and signal the worker to close the microphone.
Read `error()` for worker failures. A fresh press retries capture. Other
platforms report an unsupported input and can still play received speech.

The game chooses recipients and transports the frames. Keep the server
headless. Live speech follows arrival time and stays outside simulation
rollback. Feed decoded frames in order to `play(speaker, frame)` for centered
playback. Use `play_stereo(speaker, frame, [left, right])` to place a speaker
in either ear or adjust their balance. Gains are linear from zero to one.
Both ears share one queue per speaker. Fully muted frames are discarded.
Up to 32 speakers share one stereo output lane. Each speaker starts with 20 ms
of buffering and retains at most five frames. An empty queue goes silent.
Device failures throttle playback retries to once per second.

Run `cargo run -p genos-audio-debug -- --scene voice` for two synthetic
talkers with staggered starts and stops. The JSON reports left and right
peaks for each 20 ms interval. Listen for 400 Hz in the left ear and
800 Hz in the right. The tones overlap for 200 ms and end in silence.
The probe opens no microphone or speakers.
