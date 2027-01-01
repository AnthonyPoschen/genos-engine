# Nearby lamp blockers

Hill Drive contains 252 residential point lamps. Many rays from the lamps to outdoor surfaces hit the building that contains the lamp. The shade and fill passes both pay for the landscape search.

## How the shortcut works

[The lamp setup pass](../../../../crates/render/shaders/cone_lamp_starts.comp) samples a 16 × 16 octahedral map of directions per indexed lamp. Each ray searches the first 8 m of the structural tree. A cell records the instance and triangle it hit, or zero for a miss. The same dispatch still builds the eight tree starts per lamp.

[The visibility shader](../../../../crates/render/shaders/landscape_sun.glsl) looks up one candidate for the actual direction. It transforms the ray into the instance and tests the exact triangle between the bulb and the receiver. A hit ends the search. A miss takes the original path, including its trim fade and moving blocker checks. A wall beyond 8 m still casts a shadow. A different direction through a doorway can miss the suggested triangle.

Every frame replaces every active entry before shading. No previous visibility, brightness or blocker position enters the decision. Lighting updates and probe history keep their existing schedules.

For scenes with more than 16 lights, the [work buffer](../../../../crates/render/src/cone_gpu.rs) reserves 4 MiB for the new entries. Lights beyond the first 2,048 keep the original full search. Setup time appears under `insert`. The extra work can cost more than it saves when few rays encounter nearby walls.

## Correctness checks

Run the crowded landscape test from the engine root.

```sh
cargo test --locked --release -p genos-render --test gate_presented a_near_lamp_survives_a_crowded_landscape_and_still_casts_shadows -- --exact
```

The test warms the field once. It checks the first frame after the lamp moves, returns, switches off and switches on. It also moves and hides a panel and tests paths inside and beyond the octant lookup distance. The restored shadow must match the original centre row within one luma code.

A temporary diagnostic traced the full reference path for every early hit. It flagged a mismatch if the original ray reached the receiver or hit trim with nonzero transmission. Across three 41-frame sequences it checked 92,587,318 hits with zero mismatches. The views covered the street, a stairwell and the exterior windows. The last two used a dim sun. Each sequence included camera translation, rotation and a return to the starting view. The diagnostic ran separately from the timings.

## Hill Drive timings

Use the release Assault Element editor with Veyra and all 355 scene lights on an RTX 4070 at 1262 × 1376. The camera eye was (−80886.766, 52.018, 74359.59), yaw 0.6809112, pitch −0.018032 radians. Both temporary profiling builds wrote the renderer's completed GPU timestamps after the last frame. The timing builds had no ray validation counters.

The run order was original, changed, changed, original, original, changed. Each launch rendered 483 frames. Match `GPU_MS` and `CONE_MS` rows by collection index and slot, using indices 180 through 479. Compute combined passes on each frame before taking the median. For presented FPS use the 240-frame interval from progress sequence 240 to 480.

| Metric | Original | With nearby blockers |
| --- | ---: | ---: |
| Presented FPS by run | 54.29, 53.73, 52.48 | 64.52, 68.18, 67.53 |
| Median GPU frame | 18.16 ms | 14.66 ms |
| 95th percentile GPU frame | 21.87 ms | 18.32 ms |
| Median lighting interval | 14.76 ms | 11.41 ms |
| Median shade and fill combined | 9.40 ms | 5.45 ms |
| Median insert | 0.28 ms | 0.50 ms |

The additional setup cost is included in the frame times. These timings describe the stationary daylight view. The camera sweeps checked correctness only.
