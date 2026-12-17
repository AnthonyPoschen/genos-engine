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
- `start_with` in `src/engine.rs` runs the `genos-audio` thread. It mixes one quantum and writes a `DevicePath`. ALSA, WASAPI, and CoreAudio stay open. The command ring holds 256 commands. A full ring drops the newest and counts `audio_command_drop`. The listener is a latest-wins slot.
- The frame copies `listener_state` from `crates/scene` into that slot. `genos-audio` does not depend on `genos-scene`.
- `cook_ima` in `crates/load/src/adpcm.rs` writes the cooked record. A clip over 2 seconds and over 256 KiB is disk-fed: `genos-audio-io` decodes into a 200 ms ring. An empty ring fades 64 frames and counts `audio_underrun`.
- `apply_reverb` in `src/reverb.rs` adds one Schroeder tail. The listener's smallest containing zone wins. Low, and a listener outside every zone, leave the dry buffer unchanged. The tail wets the World bus. `mix_bus_into` renders Music and UI, and those buses are added after the tail.
- `Renderer::transmission_gains` is in `crates/render/src/gpu.rs`. The shader is `crates/render/shaders/transmit.comp`.

`crates/audio-check` calls `mix`. It does not copy the mixer.

## Game use

Load PCM with `genos-load`. Build a `Listener` and one `Source` per clip. Call `mix` with the barriers, the device rate, and the frame count. A realtime caller keeps the stereo buffer and calls `mix_into`.

Set `positional` to false for music and UI. Set `bus` with `Bus::for_positional`, or set `Bus::Ui` for a click. `Command::SetBusGain` changes one bus. Set `looping` to keep a clip playing. Set `transmission` when `Renderer::transmission_gains` already computed that source.

A running game calls `start_with` and `Stream::push`. After the camera step it copies `listener_state` into `Listener` and calls `Stream::set_listener`. It does not open the device per buffer. Open one `Renderer`. Call `retain_scene` when the solids change and the frame will not draw. A draw also refreshes that same resident scene when the light data changes. Call `transmission_gains` with the listener and the source positions.

## Propagation

For a resident world sound, build an `AcousticScene` on the frame thread.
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

On a Ryzen 7 9800X3D, one release run took 0.53 µs median to trace and 34.13 µs median to mix.
The 95th percentiles were 1.45 and 42.19 µs over 180 buffers of 480 frames, one voice and five paths.
The previous straight mix plays at frame 0. This 5 m path starts at frame 700, then echoes at 4374, 8276, 12188 and 13027.

## Limits

There is no HRTF, no elevation cue, and no surround layout. The ordinary mix still uses broadband direct transmission without delay.
The propagation stage of [ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md) is partial.
Callers supply nearby boxes and material values. There is no physics broadphase query, portal solver, diffraction, air absorption or diffuse send.
The CPU approximation can miss double bounces on faces without a valid single bounce. The GPU pass is unchanged. A reverb zone is one Schroeder tail. Low does not step it.

The loader does not open a device. The cooked clip is IMA ADPCM. Voice chat, MIDI, and synthesis are not in this crate.

The transmission pass reads the resident occluder bounds and absorption. The camera scene does not open a sound device.

WASAPI and CoreAudio are not run from this Linux machine.

A console crate implements `DevicePath` outside this repository. `debug/audio` runs headless. A live panel and MCP controls remain future work. The bus-gain probes are `AudioStats::world_gain`, `music_gain`, and `ui_gain`.

`cargo test -p genos-audio` hashes the mix of `tests/golden/tape.pcm` at 48 kHz. The expected digest is `tests/golden/positional.sha256`. Unity bus gains match that digest. `tests/golden/music_silent.sha256` is the same tape with a music source whose bus gain is 0, so the digest matches the positional hash. A third digest, `tests/golden/paths.sha256`, covers loop wrap, a Doppler cursor that wraps, a non-trivial exp reduction, an `i16` clip, and two voices. Those tests do not open a device.

## Networking

- **Replicated state.** None. The mixed buffer stays in the process that called `mix`.
- **Authority.** That process.
- **Prediction / rollback.** None. `mix` does not rewind.
- **Determinism.** `mix` is a pure function of its arguments at unity bus gains. `mix_buses` is a pure function of its arguments, including the bus gains. The stored-tape hash is the check. Bus gains stay in the process. The echo replay hashes its quantized samples. Timing values are outside the hash.
- **Headless server.** No sound device. The server does not call `submit`. The design's play-command lines replace this section in the commit that sends them.

## Decisions

[ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md) keeps third-party crates off the audio device. [ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md) (accepted) keeps this mix and these device outputs. Loading stays decode-only. See [Loading](loading.md).
