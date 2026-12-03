# genos-gizmos

Headless debug binary for editor gizmos. It does not open a window.

```
cargo run -p genos-gizmos-debug --bin genos-gizmos -- --check
cargo run -p genos-gizmos-debug --bin genos-gizmos -- --scene vision --out genos-debug/gizmos
```

`--check` writes `metrics.json`, `overlay.svg`, and `review.txt` under `./genos-debug/gizmos/`. `--out` changes that directory. `GENOS_GIZMOS_OUT` applies only when `--out` was omitted.

Scenes live in `debug/scenes/gizmos/`. `--scene translate` loads the shipped file of that name. `--loop N` runs that file from the start, N times. `--mutate axis_free` plants an axis drag that leaves the axis. `--check` then fails.

The scene picker is `--scene`. There is no window hotkey. The same session is on the MCP commands `editor_gizmo_list`, `editor_gizmo_select`, `editor_gizmo_mode`, `editor_gizmo_drive`, `editor_gizmo_undo`, `editor_gizmo_redo`, and `editor_gizmo_settings`.
