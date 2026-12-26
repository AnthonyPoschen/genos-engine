# Heat haze

World-space heat cones warp the composed HDR scene. Owner: Engine. The pass sits after particles and before bloom and AgX.

## Goal

Hot exhaust and vents shimmer the background behind them. The warp is a screen-space resample of `scene_lin`. It is not a particle colour draw. A surface at the vent stays sharp.

## Intent

- A game writes `World.heat` each frame. `Scene.heat` scales or skips the pass.
- Empty source lists, `enabled=off`, or `strength=0` leave the picture unchanged.
- The pass copies `scene_lin`, then samples the copy. In-place writes would sample already warped neighbours.
- `scene_lin.a` is eye distance in metres. The march stops at that distance.
- A pixel warps only when that hit lies more than 0.35 m behind the cone. The cone far point is the origin, plus the length when the flow points away from the camera.
- Particles keep the shared GPU stream. Heat cones do not take particle slots.
- The legacy byte path skips the warp. Loaded HDR scenes run it.

## Code

- Settings: `crates/scene/src/heat.rs` (`HeatSettings` on `Scene.heat`)
- Sources and CPU coverage: `crates/render/src/heat.rs`
- GPU pass: `crates/render/src/gpu/heat_pass.rs`, `crates/render/shaders/heat.comp`
- MCP: `get_heat_settings`, `set_heat_settings`, `get_heat_stats`, `get_heat_sources`, `set_heat_sources`
- Debug menu: Heat haze, Heat strength, Heat coverage
- Debug binary: `debug/heat`

## Game use

Clear `world.heat` once per frame. Push one `HeatSource` per vent. Origin, direction, radius, and length are world space. Strength 0 drops the source.

Assault Element attaches the Little Bird rear exhaust from local engine state. Combustion starts the haze. Turbine keeps it. Shutdown fades with the turbine.

## Limits

- At most 16 sources per frame.
- Orthographic cameras skip the pass.
- Visible exhaust smoke is a separate effect.
- Scene-file `heat` keys are not in this pass. MCP, the debug menu, and the session restore edit `HeatSettings`.

## Networking

- Replicated state: none. Heat haze is cosmetic.
- Authority: the client builds sources from local engine state.
- Prediction / rollback: none.
- Determinism: the warp uses the frame clock. It does not affect simulation.
- Headless server: no haze pass.

## Checks

```sh
cargo test --locked -p genos-scene heat
cargo test --locked -p genos-render --test heat_gpu
cargo run -p genos-heat -- --screenshot
cargo run -p genos-heat -- --scene near --screenshot
```
