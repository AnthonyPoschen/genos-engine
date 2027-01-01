# Lamp shadows on the Sponza pillars and bounce through the Room corner

December 14, 2026. The reference is `b67ede01`. Both visibility checks use the current frame. Direct light and shadows still update every frame. The lamp map keeps 21 initial rays per cell and a budget of 1,024 tiles. The changes add no history or reconstruction.

## A small shadow changed sides each frame

![Five consecutive views of the ledge. The upper row shows the original flashes. The lower row shows the short mesh check.](img/steady-pillar.png)

The lamp moves across the atrium. The sun stays fixed. The small patch below the ledge alternates between direct light and shadow. The earlier [RAYS](RAYS-lamp-work.md) builds showed the same pulse at steps 14–18.

| Patch or measure | Reference | With both fixes |
|---|---|---|
| Right ledge, 6 × 6 pixels at (1472, 520) | 101, 48, 94, 47, 96 | 49, 48, 48, 47, 47 |
| Same stone, 45 pixels lower | 142, 141, 140, 137, 135 | 142, 141, 140, 137, 135 |
| Right strip, reversals ≥8 / ≥24 codes | 264 / 95 | 44 / 0 |
| Left strip, reversals ≥8 / ≥24 codes | 408 / 180 | 4 / 0 |

The direct view pulsed. The bounce view changed smoothly. Bypassing just this lamp's shadow removed the pulse. At (1475, 523), the finest contributing map level stayed at 4. The cell fit changed between a plane and an edge. Its visibility in quarters went 4, 0, 3, 0, 4. A change of map level cannot explain those samples.

[Resolve and fill](../../../../crates/render/shaders/cone_lamp_on.glsl) now check the mesh distance field from a lit front face toward the mapped lamp. They skip a dark pixel, a back face and a scene without mesh fields. The ray starts beyond the surface skin and stops at 1 m or just before the lamp. The extra shadow fades over the last 35% of that segment. This preserves the lamp map's back-face test and its soft shadows farther away.

The short check can only remove light. It cannot restore a shadowed pixel that the map missed in the other direction. The edge of the close shadow still has visible steps at high magnification. More mesh instances or more visible lamps can raise the cost. The 1 m limit bounds distance. The tracer still checks instance bounds.

### Other trials

- Blending 4 map cells reduced the pulses but softened the ledge. One short replay gave 76, 49, 75, 51, 73.
- Storing only 4 corner depths in finer mesh tiles cut the lamp trace to 0.98 ms in one crossing. Reversals of 8 codes or more across the frame rose from 16,627 to 24,608 in the short replay.
- A full ray for each pixel steadied the ledge. Replacing the map also lit the back of the curtain in that trial. Keeping the map and testing 38 cm left flashes lower on the pillar. A 1 m check matched the 2 m check on both strips in the short replay.

## The floor lit the wrong side of the wall

![Room with the exterior lamp. The left picture shows the leak. The right picture shows the local visibility test.](img/steady-corner.png)

The [earlier isolation tests](RAYS-lamp-work.md#the-remaining-room-corner) traced the light to exterior floor faces in the first 0.5 m level. The filter can reach across a wall even when the cone axis misses it.

At that level, the cone checks the segment from the probe to the sampled face. Both endpoints sit slightly above their surfaces. The check uses the existing lists of analytic shapes in the two endpoint cells. It skips a duplicate list. A solid must enter and leave the segment strictly between its ends. This avoids treating a coarse point inside its own shape as a crossing. A blocked face keeps its coverage and sends no light. A read that only selects a finer step skips the light check.

| Room pose | Reference | With local checks |
|---|---:|---:|
| Original, pixels above 200 | 959 | 1 |
| Original, mean / peak | 145.72 / 238 | 80.99 / 207 |
| All geometry, camera and lamp 0.5 m east, pixels above 200 | 856 | 2 |
| All geometry, camera and lamp 0.5 m west, pixels above 200 | 1,265 | 6 |

The shift tests used the same wall shader before pipeline specialization. The western crop still averaged 162.32 and peaked at 239. This is a local correction. It misses a blocker wholly in an intermediate cell, mesh-only walls and other coarse levels. The result does not establish that every corner is dark.

A single plane from the cone axis left 81 bright pixels in the original pose. The grid walk for each sampled face cost about 0.36 ms extra in the settled corner. Checking only the cell at the probe left 31 bright pixels after the eastward shift. Both endpoint lists cost about 0.18 ms extra in that view.

![Left and right compare the original and updated exterior at a lower exposure, then the hallway in the bounce view.](img/steady-lit.png)

- The lit exterior uses eye (9, 1.8, 4), yaw −1.57, pitch −0.58 and EV100 3. The initial exposure clipped the floor. The mean went from 188.68 to 187.88. No pixel changed by more than 3 codes.
- The `lighting-stress` hall checkpoint in bounce view went from 158.59 to 158.77. The runs froze time after startup. Dynamic objects and lamp phases can differ slightly. This checks for broad loss of bounce.
- In the [Room edge test](MOTION-lighting.md), the 10–90% width stayed at 10.43 pixels during motion (step 65) and 18.65 after the stop (97). The standard deviation of the 10% crossing stayed at 0.54 and 0.55 pixels.

## GPU cost on the RTX 4070

The [timing windows](STEADY.csv) use 1920 × 1080 High on Vulkan and a private Weston GL display. Each row below pools 3 windows of 120 frames per version. P95 is frame 342 after sorting by duration. FPS is 1,000 divided by mean GPU time. Capture and CPU time are outside these windows.

| Path | Mean ms before → after | P95 ms before → after | GPU FPS before → after |
|---|---:|---:|---:|
| Sponza crossing | 10.90 → 10.95 | 12.54 → 12.47 | 91.7 → 91.3 |
| Sponza far loop | 11.69 → 11.65 | 13.33 → 13.35 | 85.6 → 85.8 |
| Sponza parked at B | 6.48 → 6.64 | 7.07 → 7.26 | 154.4 → 150.7 |
| Room crossing | 3.29 → 3.57 | 3.59 → 3.90 | 303.9 → 280.4 |
| Room far loop | 3.23 → 3.52 | 3.51 → 3.85 | 309.9 → 284.4 |
| Room parked at B | 2.44 → 2.60 | 2.73 → 2.90 | 409.2 → 384.1 |

The first pair ran reference then update. Two more pairs ran update then reference, then reference then update. The desktop remained in use. Sponza crossing means with the update ranged from 10.66 to 11.52 ms. The small change in the crossing average falls within that variation. Only 264 of 360 crossings met 11.11 ms. The far loop still misses 90 FPS on average.

The main costs appeared in different passes.

- **Lamp** — Sponza resolve rose from 0.73 to 1.00 ms on the crossing. The 5 cascade traces together went from 1.65 to 1.53 ms. At B, resolve rose from 0.71 to 0.92 ms.
- **Wall** — The Room traces rose from 0.31 to 0.58 ms on the crossing. A moving solid took 2.84 → 3.00 ms per frame. The camera dolly took 2.36 → 2.50 ms. These last 2 comparisons have 1 window each.
- **Empty grid** — With a branch in a shared pipeline, the Sponza crossing spent 2.29 ms in the traces. Vulkan now specializes the same shader twice when the renderer creates the pipelines. The frame selects the lighter pipeline when the scene has no analytic occluders. A frame still dispatches 1 trace per active cascade.

The lab used temporary GPU timestamps and shader substitution. `base` is the reference. `stable` sets specialization constant 0 to false for Sponza. `spec` keeps the default true for Room. The production release build selected the pipelines itself. It measured 10.75 ms for the Sponza crossing and 3.48 ms for Room in separate runs. The 3-lamp Sponza scene does not establish performance with many mesh instances or more lamps per pixel.

The matched motion frames changed by 0.27 codes on average in Sponza. About 0.48% of pixels changed by more than 8 codes. Across the full frame, 6 × 6 block reversals of at least 24 codes fell from 3,742 to 1,710. The two pillar strips account for only part of the picture. Other surfaces can still flicker.

## Repeat the picture checks

Use [FRAME](FRAME-cost.md) for both cameras and lamp paths. Run High at 1920 × 1080 with fixed EV100 −1, bloom, fog and reflections off. Keep time active. Use the light view with the UI hidden.

For Sponza, let the fine field settle. Run all 4 timing paths before the capture, including the far loop and the last stop. Return the lamp to A for 104 frames. Send the 7 points from FRAME over 72 frames. Record 102 frames with `capture.flicker` in full mode.

For Room, use the [corner pose](MOTION-lighting.md#remaining-room-corner). Wait 150 frames. Capture 3 frames.

Run the measurements from the repository root. These directories contain the PNGs from the 2 captures.

```sh
cargo run -q -p genos-lighting-tools --bin edge_metrics -- --self-test
cargo run -q -p genos-lighting-tools --bin edge_metrics -- sponza genos-debug/sponza/shots/movie --first-step 1
cargo run -q -p genos-lighting-tools --bin edge_metrics -- room genos-debug/room/shots/corner/frame-0002.png
```

The script reads the original 1920 × 1080 PNGs. It writes the measurements to stdout. The optional `--first-step` gives the lamp step in frame 0. It defaults to 1. The commands to move the lamp and start a capture can land several frames apart. Align the steps before you compare two runs. The timing harness recorded each frame number and lamp step alongside the raw RGB readback. The production PNG check used the offset with the smallest mean luma difference over 8 frames.

The script reports display luma in 8-bit codes. It measures 6 × 6 blocks over steps 12–72. A reversal means that the mean rises then falls, or falls then rises. Both changes must reach the stated threshold. The count includes repeated turns in the same block. A real shadow can also reverse. Inspect the frame sequence, the control patch and the edge width together.

### Why the first comparison missed the flicker

- **Claim** — Two matching versions gave a steady shadow.
- **Check** — Compare the same pixels across versions at the same step.
- **Fault** — Both versions made the same error.
- **First seen** — The stone under the right ledge flashed during the [RAYS](RAYS-lamp-work.md) replay.
- **Correction** — Count reversals within each run. A shorter warm-up also changed the control patch with identical shaders. Use the full sequence for comparisons.
