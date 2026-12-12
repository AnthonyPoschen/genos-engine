# Brick lookup across a sparse 16 km square

12 December 2026 · `lighting/sparse-lookup` · control `e6ee0672`

**Measured prototype.** Keep the sparse table for its memory saving. It reduced the field from 211 to 50 MiB and retained all 484 coarse bricks. The corner fix restored missing fine records. The GPU timing results are mixed. See [measurements](#gpu-measurements) and [remaining image differences](#image-checks).

## Two different failures

In the [FRAME test](FRAME-cost.md#field-size-and-world-extent), adding four one-metre solids to Room increased the four GPU field buffers from 33 to 211 MiB. The camera stayed near the origin. The larger field had 484 coarse bricks, 125 fine bricks and 6,414 fine records. Their data, origins and headers account for 51,319,932 bytes. That leaves about 162–163 MiB for the brick table alone. The range comes from rounding the total down to whole MiB. The original table reserved a word for every brick inside each level’s bounding box.

Moving the camera to a corner tests a separate issue. A 6.25 cm cell at 8 km has index 128,000. Building the fine clip volume clamped that index to 32,767, placing the sampling bounds near 2,048 m. Even if geometry was sampled, packing its planes and seats used the same clamp. The 12.5 cm grid reached roughly 4,096 m. Use the full signed index for clip bounds, local plane coordinates, seats and the face count. The two halves of the index each convert exactly to a float. This retains the current world position precision. [ADR 0048](../../../adr/0048-64-bit-world-positions-camera-relative-rendering.md) covers camera-relative drawing and precision separately.

## Prototype

The brick table maps a brick coordinate to a storage slot. It never stores light. Small levels keep one direct lookup. On a level with more than 65,536 entries, compare the dense size to the directory plus 512 entries per populated brick. That deliberately overestimates the cost of paging because neighbouring bricks share a page. Only page a level when even that upper bound is smaller. Use wide arithmetic for the comparison.

Each directory word covers 8 × 8 × 8 brick positions. An occupied page contains 512 words. The directory stores its absolute word offset within the table. An absent page and a hole in an occupied page both return the existing empty marker. The spare fourth dimension word in the GPU header holds the directory width, zero for a direct level. Clipping, brick ordering, borders, cone directions, per-frame lighting updates and shadow samples stay the same. An occupied page costs a dependent GPU read. The extra branch also reaches small scenes, so measure both.

## GPU measurements

On an RTX 4070 at 1920 × 1080 High, the four buffers took **50 MiB** in the sparse scene, down from **211 MiB** with the direct table. Five levels used pages and the table itself took 1,405,480 bytes. Both builds held 214,766 points, 14,873 voxels, 484 coarse bricks, 125 fine bricks and 6,414 fine records. Room stayed at 33 MiB with 324 coarse bricks and zero paged levels. At the end of each window the probe and lamp drop counters were zero. The buffer sums exclude other allocations, staging and overlapping replacement fields.

Each entry below gives mean / p95 whole GPU frame time in ms across two 120-frame runs. [Individual timings and stages](BRICK-lookup.csv) include the first still window separately. Compare the parked window for settled work. The sparse sequence ran dense, paged, paged, dense. Room ran base, dense, paged, then in reverse. Base is `02ec25d1` before [FRAME](FRAME-cost.md), dense is `e6ee0672` and paged is `70f7f189`. All three used the same private timestamp and capture instrumentation, fixed exposure and five cascades. Capture runs are separate from timing.

| Scene and build | Crossing | Distant | Parked |
|---|---:|---:|---:|
| Room, base | 4.94 / 5.90 | 4.87 / 5.87 | 3.09 / 3.56 |
| Room, dense | 4.37 / 5.13 | 4.30 / 5.05 | 3.05 / 3.65 |
| Room, paged binary on direct levels | 4.34 / 5.01 | 4.23 / 5.04 | 3.08 / 3.82 |
| 16 km, dense | 4.41 / 5.13 | 4.25 / 4.95 | 3.07 / 3.63 |
| 16 km, paged | 4.47 / 5.22 | 4.32 / 5.15 | 3.09 / 3.65 |

Keep paging for its space saving. The sparse crossing spent 0.57 → 0.51 ms tracing cones, 0.115 ms lighting the field in both builds and 1.10 → 1.17 ms tracing shadow tiles. The whole frame took 0.05 ms longer on average. The distance result varied between runs. The earlier 0.30 ms parked Room increase did not repeat in the mean, though the parked p95 was higher. The main Room savings during motion came from FRAME. Shadow tiles went from 1.51 to 1.13 ms and cones from 0.68 to 0.54 ms before paging. These are desktop GPU times. The small differences need more runs to separate them from desktop activity.

## Corner replay

Move every Room object, wall, floor, lamp and camera by (+8,000, 0, −8,000) m. Keep the other three corner markers and put the fourth marker at the origin. The eye is now at (8,000, 6, −8,010). At this corner the dense build reported **zero** fine bricks and records. The new build restored 125 fine bricks and all 6,414 fine records, with 484 coarse bricks and a 1,397,288 byte table. The corner counts and the ray test establish coverage. A similar-looking beauty pass alone would miss this error.

## Image checks

The [frame comparisons](BRICK-images.csv) use the FRAME path and 8-bit luma. Each pass captured 102 consecutive frames. Align steps 9–101 by the lamp’s path. Check individual 16 × 16 blocks as well as the frame average. Steps 13–72 cover motion and 93–101 cover the end of the hold.

- `span` and `corner` compare dense and paged builds at the same location. During motion the mean absolute differences were 0.008 and 0.013 luma levels respectively. The percentage of pixels differing by more than eight levels rounded to 0.0000% in every moving frame. The red cube’s long shadow and the blue cylinder’s rounded shadow match at step 65.
- The largest change after stopping in `span` covered 0.155% of the frame at step 86, on the left wall. A repeat of the same paged binary (`repeat`) reached 0.176% at step 85. These peaks coincide with stationary tiles fading in on a wall clock. Both builds show mottling near the back wall and a jagged shadow across the floor.
- `translation` compares the paged camera at the origin with the translated scene. At step 65 the blue cylinder’s contact edge differs. At step 97 the floor near the back wall changes brightness and the sawtooth edge shifts. Over steps 93–101, 1.248% of pixels differed by more than eight levels. The same comparison before the change (`old_translation`) measured 1.250%. Restoring fine records does not resolve this variation with world position. The two layouts have different distant markers, and this check cannot isolate precision, sampling or shadow fitting as the cause.

## Rejected shadow shortcut

The `gap` trial kept all 21 rays and the same plane fit. It deferred sorting depths until the farthest minus nearest depth exceeded `cone_map_apart(near)`. A smaller range cannot contain a qualifying gap because the threshold increases with depth. It used the existing farthest depth when writing the far surface.

Use the second paged controls (c and d) for this comparison. Run control, trial, trial, control on the sparse scene, then reverse the order in Room. The crossing shadow stage cost 1.154 → 1.104 ms in the sparse scene but 1.090 → 1.162 ms in Room. Whole-frame means changed 4.523 → 4.364 and 4.344 → 4.429 ms respectively. The moving image difference from paged was 0.004 luma levels. The saving did not repeat across scenes, so the shader still sorts every cell.

## Moving geometry and camera

On the 16 km layout, keep the lamp at (0, 3, −5). Move solid 0 from x = −2 to +2 and back over 120 frames. Take 240 GPU samples per run in dense, paged, paged, dense order. The object windows averaged 3.79 → 3.92 ms, with p95 at 4.72 → 5.08 ms. Shadow tile time was 0.616 → 0.625 ms. The lighting field excludes the moving solid and both builds reported 14,703 voxels. There is no demonstrated speedup for moving objects.

The subsequent `camera` rows are diagnostic only. After resetting solid 0, its last sampled position differed across runs. The eye moved between z = −6 and −16 at y = 6 and the resident field also differed. Do not use those rows as a performance comparison.

Repeat with a fresh scene, no object edits, and a camera path from z = −10 to −16, −6, −16, −6 and back to −10 in 600 frames. Both builds returned to 6,414 fine records and 484 coarse bricks. Samples in motion differed. The renderer predicts a clip centre up to two metres ahead based on measured build time. Near z = −16 the eye is outside the floor, whose nearest edge is z = −7.96. A 16 m clip centred on that eye misses the floor. Zero fine records there have a different interpretation from zero records at the matching corner view.

To check the geometry independently of prediction, start a fresh replay at z = −10 and jump to each stop below with no solid edits. Keep the lamp fixed at the starting position. Wait 240 frames and another 0.7 seconds, capture four frames and compare the fourth. Dense and paged matched all counts. The maximum difference at any pixel was one 8-bit luma level. These checks cover the stops. They do not establish identical lighting between stops.

| Eye z (m) | Fine records | Coarse bricks | Dense → paged MiB | Mean absolute luma error |
|---|---:|---:|---:|---:|
| −6 | 13,020 | 535 | 217 → 56 | 0.00088 |
| −16 | 0 | 414 | 203 → 42 | 0.00004 |
| −10 | 6,414 | 484 | 211 → 50 | 0.00009 |

![Three settled camera stops with the dense and paged tables and a difference view](img/brick-camera.png)

## Separate startup from wall motion

On the RTX 4070, three release runs of `cargo test --release -p genos-render --test gpu_frame -- --test-threads=1` failed 15, 16 and 16 of 19 checks with the original renderer and 14, 14 and 13 with the paged build. Twelve cases failed in all six runs. The original renderer passed the camera spin on all three runs while the paged renderer failed it on all three. The small step passed all three times on the original and failed twice with paging. More passes alone do not identify better lighting. A black sample compared with another black sample can satisfy a stability check.

To investigate, take the first pose from `a_camera_spin_does_not_recolor_the_wall` and `a_small_step_does_not_flash_a_wall` in `gpu_frame.rs`. In a local diagnostic, draw it using `PresentedFrame::from_draw` and save the first frame, the first frame with `renderer.cone_field_fine()`, and the frame after another 300 ms of drawing. Then run the original movement and assertions. No shipping test or threshold changed.

Both first frames were black. At 1280 × 720, fine data became resident at frame 44 for the spin and 29 for the step in this run. With the hold, the spin changed by at most 1.12 codes per channel (limit 4) and the step by 0.44 summed codes (limit 12). These results isolate a startup effect in two tests. They do not excuse a black first frame, establish how the editor presents loading, or explain the other failures. Keep first-frame visibility and motion after loading as separate checks.

![Wall spin and step before the field arrives, on arrival and after the hold](img/brick-readiness.png)

## Rejected shadow tile change

Run `cargo test --release -p genos-render --test cone_moving_shadow -- --ignored --nocapture` on the RTX 4070. The sweep moves a lamp 5 cm per frame over 12 steps. It compares the presented direct shadow with the lamp settled at each position, with bounce and sun off. The temporary change in `cone_map_parent_wants_refine` skipped an ancestor when its lamp version differed and its last trace was more than one frame old. The idea was to prevent an old flat tile from hiding a newly visible edge.

At 21 rays, 8 m near distance and a 1,024 tile budget, the mean absolute near-edge error stayed at 0.30 luma levels. The frame-to-frame change in that error was 0.54 for both. The count of tiles listed over the move went from 2,790 to 3,013 (+8%). The extra work gave no measurable improvement here. The trial was removed.

![Parked reference, production motion and the rejected trial at steps 3 and 11](img/brick-parent.png)

## Reproduce

The workspace build passed. All 208 renderer library tests and 53 debug library tests passed, with one debug test ignored. The debug library ran in release mode. The RTX 4070 run of `cone_moving_shadow`, `cone_stability`, `cone_specular`, `shader_defines` and `shader_loops` passed 13 checks with one measurement ignored.

Run the following renderer library checks separately or run the whole library suite.

```sh
cargo test -p genos-render --lib fine_field_blocks_a_ray_at_the_corners_of_a_16km_map
cargo test -p genos-render --lib brick_lookup_preserves_slots_and_holes_across_page_boundaries
cargo test -p genos-render --lib field_fits_in_one_upload
```

The first check puts a small floor under the eye at the origin, at the two opposite signed corners and at (16,000 m, 16,000 m) for the south-west origin. A ray must hit the floor in each fine level, and its field seat must be local. The second checks brick addresses with a negative origin, a partly filled last page, missing bricks, missing pages and adjacent bricks on each side of a page boundary. The upload checks cover both Room and the four distant solids. The sparse case requires all 484 coarse bricks, a table buffer below 2 MiB including metadata and a complete field within one 64 MiB upload budget.

For GPU comparison use the [FRAME replay](FRAME-cost.md#replay-and-checks) in Room and its 16 km variant. Generate the second fixture locally from Room in a clean worktree. Use the same files in each build’s worktree. A binary can resolve the catalog from its build checkout even when launched in another directory.

```sh
mkdir -p genos-debug/cost
cp examples/stress/scenes/room.rhai genos-debug/cost/span.rhai
for x in -8000 8000; do
    for z in -8000 8000; do
        printf '\nsolid("square", %s.0, %s.0, 1.0, 0.4, 0.4, 0.4, 0.8, 1.0);\n' "$x" "$z" >> genos-debug/cost/span.rhai
    done
done
sed -e 's/^name room$/name span/' -e 's|^rhai .*|rhai genos-debug/cost/span.rhai|' debug/scenes/room.scene > debug/scenes/span.scene
target/release/genos-lighting --headless --menu hidden --scene span --size 1920x1080 --preset high --gpu-times 1 --out genos-debug/cost/span
```

Wait for the fine levels and read `lighting.cone_stats.field`. Match the record counts, view, preset and motion before comparing GPU timestamps and images. Check the red cube’s moving shadow, the wall and the floor after the lamp stops. Remove the temporary `debug/scenes/span.scene` after the replay.

## Limits

The directory still grows with the level bounds. The scene contains no continuous terrain connecting the distant solids. Every occupied coarse brick still costs 104,000 bytes, and the builder still samples the surfaces of the loaded scene. A single 16 km ground plane would be unsafe to build this way. Streaming, bounded surface residency and far illumination remain part of the [world plan](../../world/plan.md#w6-large-scale-lighting). The experiment does not change the GI distance or introduce temporal reconstruction.
