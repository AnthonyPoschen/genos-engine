# Genos Engine

Genos Engine is a Rust game runtime and a Linux editor. The runtime runs on Linux, Windows, and macOS. The editor runs on Linux. Omarchy is the first desktop the editor must fit. Engine code makes each native call to the operating system or to Vulkan.

The hosting product stays in the `genos` repository.

## Run

`make run` opens the lit scene as a normal window. The window shows the frame rate and the stage times. Click it, then use `WASD` or `IJKL` to walk and the mouse to look. `Escape` releases the pointer. Close the window to quit. Press `P` to pause that graph. Drag across the graph to inspect a time interval. Press `R` to follow live frames again. Pass `--profile detailed` to record GPU time. Pass `--profile off` to hide the profiler.

`make stress` opens the lighting stress building: a 25 m section with windows, skylights, wide doorways, still and moving lamps, a sun on a two-minute day, and sliding, spinning boxes. The panel switches the lamp count, the moving share, the scale and the sun live. `make stress-big` opens 16 sections with 100 lamps. `make stress-bench` sweeps lamp count × moving share × scale and prints tables. `genos-stress --help` lists every option. See `examples/stress/README.md`.

Checks use `genos-camera --proof`. That window stays floating and does not take focus. `--size WxH` sets the window size (1280x720 by default).

## macOS

The build compiles shaders with `glslc` and `glslangValidator`. The renderer needs the Khronos Vulkan loader in front of MoltenVK: MoltenVK alone does not offer `VK_KHR_portability_enumeration`, and instance creation then fails with `-7`.

```sh
brew install shaderc glslang molten-vk vulkan-loader
```

`vulkaninfo --summary` (from `brew install vulkan-tools`) shows the GPU with the driver `MoltenVK` when the setup is right.

## Plan

- `CONTEXT.md` holds the vocabulary.
- `docs/architecture.md` holds the crate map and the first proof.
- `docs/goals/mvp-scene.md` is the execution goal for that proof.
- `docs/adr/` holds the decisions.
- `AGENTS.md` tells an agent which of those files to open.
- `docs/engine/settings-principles.md` is the rule for an engine feature's settings. Lighting is the reference.
- `docs/engine/quality-settings.md` is how quality knobs and graphics presets work.
- `docs/references/breaking-point.md` names the old engine to read for math and camera ideas.

The input behavior comes from [`input-zig`](https://github.com/AnthonyPoschen/input-zig). This repository will port that library to Rust.
