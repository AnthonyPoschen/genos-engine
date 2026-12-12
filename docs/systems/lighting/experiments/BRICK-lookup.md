# Brick lookup across a sparse 16 km square

12 December 2026 · `lighting/sparse-lookup` · control `e6ee0672`

**Status.** The original storage result is measured. The prototype build, regression tests, GPU timings and visual checks are pending. The shared desktop runner deferred the first test below its 10 GiB start threshold. The sizes in the checks below are acceptance criteria.

## Two different failures

In the [FRAME test](FRAME-cost.md#field-size-and-world-extent), adding four one-metre solids to Room increased the four GPU field buffers from 33 to 211 MiB. The camera stayed near the origin. The larger field had 484 coarse bricks, 125 fine bricks and 6,414 fine records. Their data, origins and headers account for 51,319,932 bytes. That leaves about 162–163 MiB for the brick table alone. The range comes from rounding the total down to whole MiB. The original table reserved a word for every brick inside each level’s bounding box.

Moving the camera to a corner tests a separate issue. A 6.25 cm cell at 8 km has index 128,000. Building the fine clip volume clamped that index to 32,767, placing the sampling bounds near 2,048 m. Even if geometry was sampled, packing its planes and seats used the same clamp. The 12.5 cm grid reached roughly 4,096 m. Use the full signed index for clip bounds, local plane coordinates, seats and the face count. The two halves of the index each convert exactly to a float. This retains the current world position precision. [ADR 0048](../../../adr/0048-64-bit-world-positions-camera-relative-rendering.md) covers camera-relative drawing and precision separately.

## Prototype

The brick table maps a brick coordinate to a storage slot. It never stores light. Small levels keep one direct lookup. On a level with more than 65,536 entries, compare the dense size to the directory plus 512 entries per populated brick. That deliberately overestimates the cost of paging because neighbouring bricks share a page. Only page a level when even that upper bound is smaller. Use wide arithmetic for the comparison.

Each directory word covers 8 × 8 × 8 brick positions. An occupied page contains 512 words. The directory stores its absolute word offset within the table. An absent page and a hole in an occupied page both return the existing empty marker. The spare fourth dimension word in the GPU header holds the directory width, zero for a direct level. Clipping, brick ordering, borders, cone directions, per-frame lighting updates and shadow samples stay the same. An occupied page costs a dependent GPU read. The extra branch also reaches small scenes, so measure both.

## Reproduce

Run the following renderer library checks separately or run the whole library suite.

```sh
cargo test -p genos-render --lib fine_field_blocks_a_ray_at_the_corners_of_a_16km_map
cargo test -p genos-render --lib brick_lookup_preserves_slots_and_holes_across_page_boundaries
cargo test -p genos-render --lib field_fits_in_one_upload
```

The first check puts a small floor under the eye at the origin, at the two opposite signed corners and at (16,000 m, 16,000 m) for the south-west origin. A ray must hit the floor in each fine level, and its field seat must be local. The second checks brick addresses with a negative origin, a partly filled last page, missing bricks, missing pages and adjacent bricks on each side of a page boundary. The upload checks cover both Room and the four distant solids. The sparse case requires all 484 coarse bricks, a table buffer below 2 MiB including metadata and a complete field within one 64 MiB upload budget.

For GPU comparison use the [FRAME replay](FRAME-cost.md#replay-and-checks) in Room and its 16 km variant. Generate the second fixture locally from Room in a clean worktree. Run each binary with the same files.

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
