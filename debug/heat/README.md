# genos-heat

Heat-haze debug binary. A plain run draws the striped-wall scene and prints `heat.sources` and `heat.dispatches`. `--screenshot` writes `./genos-debug/heat/<scene>.png` (`--out` changes the root).

```text
cargo run -p genos-heat -- --list
cargo run -p genos-heat -- --scene vent --frames 8
cargo run -p genos-heat -- --scene vent --screenshot
cargo run -p genos-heat -- --scene cold --screenshot
```

Scenes: `vent` (default), `cold`, `off`, `near`.

`near` puts the striped wall inside the cone. Those stripes stay straight. `vent` keeps the far wall, and those stripes bend.

MCP on the editor uses `get_heat_settings`, `set_heat_settings`, `get_heat_stats`, `get_heat_sources`, and `set_heat_sources`. The GPU picture check is `cargo test --locked -p genos-render --test heat_gpu`.
