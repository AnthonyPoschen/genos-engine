# genos-particles

Stage-1 particle debug binary. A plain run steps the CPU mirror and prints one `fx.*` line. `--list`, `--scene`, `--replay`, and `--checkpoint` match the physics debug binary. `--screenshot` opens a window and writes `./genos-debug/particles/<scene>.png` (`--out` changes the root). `--mcp` serves the particle commands on port 8768.

```text
cargo run -p genos-particles -- --frames 8 --scene burst
cargo run -p genos-particles -- --list
cargo run -p genos-particles -- --scene capped --replay --checkpoint 3
```

`fx.sim_ms`, `fx.sort_ms`, and `fx.draw_ms` are 0 in the CPU run. `fx.sort_ms` and `fx.overdraw_px` stay 0 in stage 1. The GPU agreement test is `cargo test -p genos-render --test particles_gpu` on lavapipe. Those timestamps are lavapipe, not a desktop-GPU score.

MCP on this binary: `particle_scenes`, `particle_load`, `particle_reset`, `particle_step`, `particle_stats`, `particle_replay`, `particle_checkpoint`, `fx_stats`, `fx_list`, `particle_quit`. The lighting catalogue also has `fx.stats`, `fx.set`, `fx.list`, `fx.spawn` and the Rhai names `fx_stats`, `fx_set`, `fx_list`, `fx_spawn`.

Launch flags are `--fx-preset`, `--fx-max`, `--fx-count`, `--fx-freeze`, and `--fx-spawn`. The matching `GENOS_FX_*` variables apply only when that flag was omitted. `--fx-spawn` has no mirror. A spawn that leaves the live cap at 0 sets it to 64.

Scenes: `burst` (default), `capped`, `frozen`, `idle`.

## World-space effects

Save this example as `puff.gfx`. The [particle record](../../docs/systems/particles.md#world-space-effects) lists the fields and units.

```text
shape billow
spin 0.6
origin 0 0.1 0
velocity 0 1.4 0
spread 0.7 0.3 0.7
drag 3
life 2
radius 0.08 0.4 0.6
opacity 0.8 0.3 0
color 0.75 0.62 0.44
density 1.6
```

Run either command from the engine root.

```sh
cargo run -p genos-particles -- --gfx puff.gfx --burst 48 --frames 18 --wind 2,0,0 --gust 0.4 --turbulence 0.5 --seed 9
cargo run -p genos-particles -- --gfx puff.gfx --rate 60 --frames 90 --fx-count 128 --screenshot
```

The first command releases 48 particles at once. The second emits 60 particles per second and saves `genos-debug/particles/effect.png`.
Use both flags to combine a burst with a continuous source. Without either flag the burst has 64 particles.
The default scene caps the live count at 64. Use `--fx-count` for a larger effect.
Use `--particle-quality low|medium|high|ultra` to set lighting for `--gfx`. The default is `low`.
The command prints the selected grade as `fx.particle_quality`. The separate `--fx-preset` sets the particle budget.
The ground plane is at y = 0. The camera faces the emission site from 3 m away.

The `--gfx` path uses an offscreen Vulkan renderer even without a screenshot. It reads back the final GPU frame.
The output includes live and visible counts, rejected births, bounds of live centers and wind parameters.
The debug readout includes `fx.shape`, `fx.density` and `fx.spin`. Compare `shape smooth`, `shape billow` and `shape shard` with the same seed and steps. The MCP server, checkpoint and replay commands cover the stage-1 mirror only.
