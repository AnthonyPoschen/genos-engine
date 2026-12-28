# CPU weather

Use `genos_scene::weather::WeatherGrid` from the simulation tick. A column holds five layers up to 3,000 m above its ground height.
Grid coordinates use the minimum XZ corner in map meters. Rows advance along positive Z.
Sample absolute altitude with `weather_at`. At a graded site use `air_above_ground` with height above the actual surface.
The grid rejects queries outside its bounds or at a different tick. Keep snapshots for earlier ticks.

`step_local` takes a forcing for each column. It transports air across shared faces before each vertical exchange.
The grid uses 1 s steps at spacing up to 256 m and 10 s otherwise. A caller can supply a boundary column.
Monitor external precipitation, transport fluxes, runoff and total water in mm. Separate grids do not exchange fluxes automatically.

`optics_between` clips a line at column and layer boundaries. Each segment reports its contribution from aerosols, liquid and ice.
Visible transmission is exp(−optical depth). The droplet radii and the saturation approximation in `column.rs`
are provisional. The wavelength parameter scales aerosol extinction and does not model a complete thermal sensor.

## Networking

- Replicate the grid snapshot, its version and tick plus game-specific forcing events.
- The game server owns the grid.
- Restore a snapshot and replay subsequent forcings for rollback.
- Compare state digests on the same build. Cross-platform bit equality remains unverified.
- A headless server needs no renderer or camera.

Run `cargo test -p genos-scene weather` for closed water balance, saturation, fog, transport, optical depth and replay.
