# Architecture

Genos Engine has two programs. The runtime runs a game on Linux, Windows, and macOS. The editor makes games on Linux. The decisions are in `docs/adr/`. The living record for each system is in [Systems](systems/README.md).

## Native calls

Engine code makes each native call to the operating system or to Vulkan. A third-party crate does not own the window, the input, the renderer, the audio, or the network. The Rust standard library stays. See [ADR 0007](adr/0007-native-calls-go-to-the-system-and-vulkan.md).

The first proof uses the window, the input, Vulkan, Rhai, and the lighting pass. Audio follows the same rule. The agent endpoint uses loopback sockets in this repository. Gameplay networking waits.

## First proof

The first program is `examples/camera`. The execution goal is [MVP scene](goals/mvp-scene.md). See [ADR 0010](adr/0010-first-proof-is-the-lit-scripted-scene.md).

Linux on Wayland is the first machine for this proof. Windows opens a Win32 window (`crates/window/src/win32_shim.c`) and reads XInput. macOS opens a Cocoa window (`crates/window/src/cocoa_shim.m`) and reads GameController. Linux opens an X11 window (`crates/window/src/x11_shim.c`) when the session is X11, and when a `WAYLAND_DISPLAY` connect fails. A named Wayland display does not fall back.

On Wayland, Win32, Cocoa, and X11, the camera moves only while the window has keyboard focus. Those windows clear their keys when focus leaves. X11 reads the X queue, not a global keyboard poll. Linux gamepads stay on `/dev/input/jsN`, the same poll Wayland uses.

## Frame

`examples/camera` owns the frame. When a second program needs the same loop, add a shared runtime crate. `crates/scene-program` is that crate for the authoring programs: `genos-lighting` (`debug/lighting`) and `genos-mesh` (`editor/`) are two binaries on its loop, told apart by a `Program` value. `examples/camera` and `examples/stress` still own their own loops.

When the scene starts, load `scene.rhai` once.

Each frame does these steps:

1. Pump the window.
2. Update the keyboard, the mouse, and the gamepad slots.
3. Lay out the screen UI.
4. Apply each lamp action from that UI.
5. Move the camera from `move` and from look. A press on the UI does not start look capture.
6. Draw the world, then the UI rectangles. The draw rebuilds the radiance field, then rasterizes objects that are in view and not hidden.
7. Present the surface.

## Crates

```text
Cargo.toml
crates/input/       package genos-input
crates/math/        package genos-math
crates/physics/     package genos-physics
crates/foliage/     package genos-foliage
crates/nav/         package genos-nav
crates/fracture/    package genos-fracture
crates/ecs/         package genos-ecs
crates/gizmo/       package genos-gizmo
crates/jobs/        package genos-jobs
crates/net/         package genos-net
crates/scene/       package genos-scene
crates/terrain/     package genos-terrain
crates/mcp/         package genos-mcp
crates/debug/       package genos-debug
debug/scene-lib/    package genos-scene-lib
debug/terrain/      package genos-terrain-view
debug/water/        package genos-water
debug/audio/        package genos-audio-debug
debug/lighting/     package genos-lighting
debug/foliage/      package genos-foliage-view
debug/geometry/     package genos-geometry-view
debug/ecs/          package genos-ecs-debug
debug/jobs/         package genos-jobs-debug
debug/networking/   package genos-net-view
debug/gizmos/       package genos-gizmos-debug
debug/ui/           package genos-ui-debug
crates/window/      package genos-window
crates/ui/          package genos-ui
crates/render/      package genos-render
crates/lighting-ref/ package genos-lighting-ref
crates/restir-ref/  package genos-restir-ref
crates/fill-ref/    package genos-fill-ref
crates/restir-gpu/  package genos-restir-gpu
crates/load/        package genos-load
crates/source/      package genos-source
crates/load-check/  package genos-load-check
crates/audio/       package genos-audio
crates/audio-check/ package genos-audio-check
examples/camera/    package genos-camera
```

`genos-source` reads and writes an agent-editable asset directory (`asset.gsrc` plus sidecars). `genos-cook --source DIR` cooks that directory ([ADR 0044](adr/0044-agent-source-assets.md)). The crate does not open a window or upload textures. `genos-source check DIR` prints a one-line summary. `genos-source rewrite DIR` writes the canonical files back. `genos-source import FILE DIR` writes a glTF, GLB, or OBJ file into the directory. There is no environment variable.

`genos-net` is the core-networking layer: the 60 Hz tick, `NetId`, `InputFrame`, lossless `NetPos`, the snapshot delta codec, the datagram with acks and notices, the seeded lossy link, the UDP edge (`std::net::UdpSocket`, [ADR 0007](adr/0007-native-calls-go-to-the-system-and-vulkan.md)), owned-body prediction, and interpolation. `genos-net-view` (`debug/networking`) runs one server and N clients in one process. See [Networking](systems/networking.md).

`genos-audio` mixes loaded PCM and submits that stereo buffer to the operating system. Direct-path transmission is one compute pass in `genos-render`. The camera scene does not open a sound device. The plan keeps that mix as the only DSP and keeps each device output as a write of the finished buffer ([ADR 0041](adr/0041-one-audio-mix-device-outputs-only.md), [audio design](systems/audio-design.md)).

`genos-debug` runs the debug commands, scripts, captures and the path-traced ground truth over the MCP command queue. Each engine system adds a binary under `debug/<system>/` on that scaffolding, with scenes in `debug/scenes/`. `genos-scene-lib` parses those scene files and does not link the renderer. `genos-lighting` is the lighting debug binary: it builds the scenes and writes screenshots, dumps, and logs under `./genos-debug/`. See [Debugging](systems/debugging.md).

`genos-terrain` packs and reads heightfield cells. `genos-terrain-view` inspects them without a GPU. `genos-scene-program` streams them near the camera. See [Terrain](systems/terrain.md).

`genos-fill-ref` is the CPU checker for screen-tile fill (stage F1). It does not open a window or a Vulkan device. The binary is `fill-ref`. `--tile-fill` defaults off. A run writes `./genos-debug/fill-ref/metrics.json`. `--out` overrides that directory. `GENOS_FILL_REF_OUT` applies only when `--out` was omitted. `GENOS_FILL_TILE` mirrors `--tile-fill` and applies only when the argument was omitted. The live cache does not read the flag.

`genos-restir-ref` is the CPU checker for ReSTIR direct (ADR 0022 stage C). It does not open a window or a Vulkan device. The binary is `restir-ref`. A run writes `./genos-debug/restir/metrics.json` and `reference.json`. `--out` overrides that directory. `GENOS_RESTIR_OUT` applies only when `--out` was omitted. `genos-restir-gpu` (`restir-gpu`) is stage C1: initial candidates on lavapipe, off unless `--initial` is set. `GENOS_RESTIR_INITIAL` mirrors that flag. It writes `candidate.json` in the same schema. The GPU stages are [the ReSTIR DI plan](systems/lighting/restir-di-plan.md).

`genos-ecs` stores placed objects in archetype tables. A scene handle is an index plus a generation. A parent-link component cannot be stored in a cycle, and it cannot be retargeted through a mutable borrow. Each component cell stores the tick of its last write and can encode itself to bytes, so a replication pass can send one component. The crate does not open a window or a socket. The headless check is the `genos-ecs` binary in `genos-ecs-debug`: `--check` writes `./genos-debug/ecs/metrics.json`. `--out` changes that directory.

`genos-jobs` runs a frame of jobs on a work-stealing deque. Serial mode is the server tick and the replay. The headless check is the `genos-jobs` binary in `genos-jobs-debug`: `--check` writes `./genos-debug/jobs/metrics.json`. `--out` changes that directory. `--jobs-workers`, `--jobs-order`, and `--jobs-budget-ms` are mirrored by `GENOS_JOBS_WORKERS`, `GENOS_JOBS_ORDER`, and `GENOS_JOBS_BUDGET_MS` when the argument was omitted.

`genos-gizmo` is the editor gizmo session. It is not a runtime crate: `genos-scene` does not depend on it. A component registers a source. The session picks and drags handles and writes the local transform (`move_object`, `set_rotation`, `set_scale`). The headless check is the `genos-gizmos` binary: `--check` writes `./genos-debug/gizmos/metrics.json`, `overlay.svg`, and `review.txt`, and it reads a non-unit scale back from the scene. `--out` changes that directory. `GENOS_GIZMOS_OUT` applies only when `--out` was omitted. See [editor gizmos](systems/editor/gizmos.md).

`genos-lighting-ref` is the CPU checker for lighting pictures. It holds the metrics, the verdicts, and the audit report, and it does not open a window or a Vulkan device. `reflections-check` is a binary in that crate: analytic gates for specular reflections, mirrors, portals, and water. It writes `./genos-debug/reflections/metrics.json`. The optics it grades live are `genos-math` `optics`, and the GLSL mirror is compiled with the renderer. The reflection passes are not in this crate. See [the reflections design](systems/reflections-design.md). `genos-stress lighting-ref` is the driver: it owns the scenes, calls the path tracer, and on a machine with Vulkan captures live frames. `make lighting-ref-check` runs it. `MODE=lavapipe-small` is the small wiring check. Pictures and reports are written under `./genos-debug/` in the current directory. The metric core is its own crate so the defect self-test can run without the renderer. `gi-check` remains the scripted picture gate inside the stress runner.

`genos-math` stores positions, directions, and rotations, the headless exposure curves (`tonemap`), and the proposed bloom chain (`bloom`, ADR 0028). The renderer does not call `bloom`. `genos-physics` steps gravity, a move wish, contact, and springs, and hot-swaps a broken fracture asset. `genos-fracture` cooks that asset offline. The camera capsule calls the physics step. The cook does not run inside `step`.

`genos-nav` bakes navigation tiles from axis-aligned solids and searches them with A* and a funnel ([ADR 0043](adr/0043-navigation-planners.md) stages N1 and N2). Vertices are integer millimetres. Border portals link a floor that continues into the next tile. The crate does not call Vulkan, and it does not own `step`. Dirty rebuild, off-mesh links, and `debug/navigation` are later stages.

`genos-ui` lays out a tree and reports pointer hits. The UI crate does not open a window. The UI crate does not call Vulkan. The editor dock, the curve editor, and the node wires are `DockShell` ([ADR 0045](adr/0045-editor-shell-stays-on-genos-ui.md)). The headless check is `genos-ui-debug` in `debug/ui`: `--check` writes `./genos-debug/ui/metrics.json`. `--out` changes that directory. `GENOS_UI_OUT` applies only when `--out` was omitted.

`genos-input` does not depend on the window or the renderer. Each pump records resize, focus, unfocus, cursor lock, and fullscreen changes. `Window::on` delivers those facts to widgets. `lock_cursor` hides and confines the pointer, and `unlock_cursor` frees it. `set_mode` asks for fullscreen or a normal window. The compositor confirms the mode on a later pump. On Wayland, input maps seat events to input codes. On Win32, Cocoa, and X11, the window pumps the platform queue and writes those devices. It does not poll the keyboard outside the window. The renderer takes a surface from the window. The renderer does not open a window.

A later `crates/editor` package can depend on these crates. These crates do not depend on the editor. See [ADR 0002](adr/0002-runtime-and-editor-share-one-repository.md).

## Input port

`../input-zig` is the behavior source. `genos-input` is the component that owns that behavior. Keep one keyboard, one mouse, stable gamepad slots, input codes, action maps, and JSON bindings. The camera reads an action map. It does not keep its own key bits. See [ADR 0001](adr/0001-rust-port-of-input-zig.md).

Copy the platform calls from these files:

- `src/platform/linux.zig` for X11 and `/dev/input/jsN`.
- `src/debug_input_wayland.zig` for the Wayland seat.
- `src/platform/windows.zig` for virtual keys and XInput.
- `src/platform/macos.zig` and `src/platform/macos_shim.m` for CoreGraphics, the event tap, GameController, and IOKit.

The Wayland keyboard path in `linux.zig` is empty. The working path is the debug window. The engine window takes that role. See [ADR 0004](adr/0004-window-owns-focus-and-the-frame-pulls-state.md).

On Wayland, the window locks and hides the pointer when capture starts, and it destroys that lock when capture ends. Look then uses relative pointer motion. Opening the window does not lock the pointer.

## Coordinates

The ground is the XZ plane. Y is up. Yaw 0 looks along -Z, and positive yaw turns toward +X. The viewport origin is the top-left `(0, 0)`. The bottom-right is `(1, 1)`.

## Renderer

`genos-render` uses Vulkan on every platform. On macOS, the build links MoltenVK. The window creates a Metal layer for `VK_EXT_metal_surface`. See [ADR 0003](adr/0003-one-vulkan-renderer-moltenvk-on-macos.md).

A world holds fixed parts, meshes with a pose, particles, and shader draws. A shader draw is mesh-space or screen-space. A mesh-space shader can build its grid from a height map. Each draw asks the lighting engine for shaded triangles, then rasterizes objects that are inside the view and not hidden. The engine rebuilds the field only when the lights or the occluders change. Hidden objects and objects outside the view stay in the field when they affect light. The done picture is the lit scene in [MVP scene](goals/mvp-scene.md).

## Lighting

Lighting is a renderer pass: a G-buffer, direct light with traced shadows over mesh SDFs, a world-anchored surface cache and screen probes, composed per pixel. Its data stays on the GPU between frames; the CPU uploads small deltas. See [Lighting](systems/lighting/README.md) and [ADR 0012](adr/0012-gi.md). (The radiance cascades of ADR 0008 were removed on 2026-10-12.)

## Reference

Breaking Point is an old engine. Read it for math and camera ideas. The note is [Breaking Point](references/breaking-point.md). Leave its OpenGL and Win32 code behind.

## Scripting

Games and mods use Rhai. A script calls registered engine functions. The first script is `examples/camera/scene.rhai`. See [ADR 0009](adr/0009-rhai-is-the-scripting-language.md).

## Loading

`genos-load` decodes images, textures, texture maps, meshes, materials, animations, PCM samples, and fonts. The crate depends on `genos-math` for quaternion sampling. The crate does not depend on `genos-window` or `genos-render`.

A file path and a memory block share the decoders. `genos-load-check` calls the public load API from a second package. That package does not open a window or a Vulkan device. See [Loading](systems/loading.md).

## Out of this proof

The editor, more scenes, and audio playback wait. Gameplay networking waits. The camera serves a loopback agent endpoint for the live scene. Fit for Omarchy belongs to the editor. See [ADR 0006](adr/0006-editor-is-linux-first.md).

## Repository tools

The `genos-tools` package in `scripts/rust-tools` runs inventory queries and
repository checks. Run a command with `cargo run -q -p genos-tools --bin NAME -- --help`.
The CI classifier and baseline checks in `scripts/ci-tools` compile directly
with rustc so they can report a broken workspace manifest. See
[affected packages](ci/affected.md) and [lint rules](LINT_RULES.md).

The `genos-lighting-tools` binaries in `tools/lighting` measure captures, run
lighting gates and check Vulkan validation logs. See the [lighting debug
standard](systems/lighting/debug-standard.md). The `genos-verdict` CLI in
`scripts/verdict` compares runs and handles benchmark fixtures. See
[verification](VERIFY.md).

The offline `genos-character` package in `tools/character` shares document
queries, clothing measurements and bounded pose fitting. It uses double
precision for the authoring calculations. Runtime joints use
`genos-math`. See [mesh checks](systems/mesh-kernel.md#check-a-saved-character)
and [character fit](systems/character-fit.md).
