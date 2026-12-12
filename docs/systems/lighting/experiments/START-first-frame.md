# START · Light the first presented frame

On 13 December 2026 we followed up the [black wall frames in BRICK](BRICK-lookup.md#separate-startup-from-wall-motion). With cone lighting on, the renderer disabled the ordinary direct and ambient passes before the first cone field was ready. The cone pass returned early. Only emission survived on surfaces. In two wall scenes every RGB byte of the first scene draw was zero. The earlier swapchain clear during window creation is separate and unchanged.

Until the first upload completes, the full and direct views now shade from scene geometry and the current lamp list. The shader uses the existing material, lamp, metal and shadow ray functions. It casts a ray to the centre of each contributing light up to 32 per pixel. Above that it samples by RGB contribution with a fixed midpoint, following the systematic sampler in `lamps_light_only`. Dense lists still cost two walks. The fixed midpoint keeps a still view stable without storing frames.

The first usable field takes over the whole frame. Subsequent builds already have a resident field to draw from. This change adds no history, frame alternation or extra dispatch after the handoff. `lighting.cone_stats.pass_ms.startup_direct` times the temporary pass on devices with GPU timestamps. Probe data stays empty until probes have run.

## Two wall scenes

![Wall views at five stages](img/start-wall.png)

The top row starts the camera spin. The bottom row starts the small step. From left to right, the columns show the original first frame, a trial with the ordinary direct pass, the new first frame, the first frame with the coarse field and the held view 300 ms after the fine field arrived. The camera stayed fixed across the five columns.

RTX 4070, release build, 1280 × 720. Each number below is the GPU time for one first frame with readback, in milliseconds. These samples say nothing about sustained FPS.

| Pose | Original black frame | Ordinary direct trial | Direct light at startup |
|---|---:|---:|---:|
| Spin | 0.620 | 1.239 | 0.788 |
| Step | 0.519 | 0.943 | 0.619 |

Checking the worker again after pipeline setup still left two black frames for the spin and one for the step. Enabling the ordinary direct pipeline cost 1,090 ms to compile on the first trial. It also changed the light at handoff by a mean absolute 10.48 and 4.71 luma levels respectively. We dropped both trials.

The dedicated pipeline took 0.27 and 0.22 ms to create with warm caches. With a fresh application cache and the driver cache disabled its first compilation took 131 ms in the pipeline batch. The first draw took 1,752 ms on the host including all setup. Compilation and GPU draw times are separate costs.

## What still changes

Between the last startup frame and the first coarse frame the spin image had zero luma difference. In the step image 0.01% of pixels changed by more than eight levels, with a maximum of 82. The warm and cold runs agreed. The next few frames still brighten as bounce light fills in. Mean luma in the spin view rose from 48.24 to 74.74. Look at the top right of the wall sheet.

The original spin test measured a worst change of 10.9 levels in one channel, above its limit of four. After holding until the fine field had been present for 300 ms, the same turn measured 0.52 with warm caches and 1.12 after a cold start. The step measured 0.44 summed over the channels in both runs. The hold is a diagnostic. The original tests still start moving immediately.

The unmodified `cargo test --release -p genos-render --test gpu_frame -- --test-threads=1` run failed 8 of 19 cases on the 4070. The earlier [paged build](BRICK-lookup.md#separate-startup-from-wall-motion) failed 13–14. Failures remain in spin, floor tint, shadow, bounce and fire checks. The small step passed.

One previously passing case, `a_far_miss_and_a_world_solid_tint_the_floor`, failed. To check it, read the same 5 × 5 floor sample with and without `GENOS_KNOCKOUT=cone_first_frame` in a knockout build. Repeat with a 500 ms hold on each world.

| Floor sample | First draw, guard off | First draw, guard on | After 500 ms, both |
|---|---|---|---|
| Plain | 0, 0, 0 | 135, 135.12, 135.2 | 135, 135.12, 135.2 |
| With red wall | 135, 135.12, 135.2 | 135, 135.12, 135.2 | 140.2, 135.12, 135.2 |

The assertion checks for an increase in red. The move from black to grey passed it without any tint. The new first draw exposes the missing immediate bounce. The red contribution of 5.2 levels arrived in both held runs. Keep the two measurements separate when investigating how quickly GI reacts to geometry changes.

## Crowded lamp lists

![Comparison of startup shadows at 64 and 256 lamps](img/start-dense.png)

The rows show 64 and 256 lamps. Compare the shadow beside the blue cylinder across the columns. From left to right they show a ray for every contributing lamp, a four-ray trial and the 32-ray limit. Four rays moved a visible shadow despite a low frame average. The 32-ray limit preserves more of its shape. Local errors remain where occlusion changes sharply. At 256 lamps the worst pixel still differed by 190 luma levels.

| Lamps | Every lamp, GPU ms | Four rays, GPU ms | 32 rays, GPU ms | Pixels off by more than 8 levels with 32 rays |
|---:|---:|---:|---:|---:|
| 1 | 0.571–0.608 | 0.609–0.618 | 0.601–0.605 | 0% |
| 8 | 0.858–0.896 | 0.813–0.843 | 0.898–0.950 | 0% |
| 64 | 3.018–3.044 | 1.549–1.809 | 2.889–2.983 | 0.243% |
| 256 | 10.470–11.583 | 4.180–4.182 | 5.453–5.861 | 0.334% |

Each range spans two first draws with readback, ascending and then descending in lamp count. With 256 lamps the 32-ray pass itself took 4.66–5.25 ms. The reference here is the uncapped centre-ray trial. This comparison covers the short wait for the first field only. Shadows may change when the normal lamp maps take over.

## Repeat the check

Run the first command on a Wayland display or headless Weston. The second command should fail on the wall assertion. The fixture has one lamp, a black floor, no sky and fixed exposure. It requires over a tenth of the presented pixels to exceed 16 luma levels on the very first draw. Both the RTX 4070 and lavapipe lit 13,074 of 57,600 pixels. Disabling the guard on lavapipe lit zero.

```sh
test_name=the_lamp_lights_the_wall_on_the_first_presented_frame
cargo test -p genos-render --test cone_stability "$test_name" -- --exact --nocapture
GENOS_KNOCKOUT=cone_first_frame cargo test -p genos-render --features knockout --test cone_stability "$test_name" -- --exact --nocapture
```

For the measurements we used a local diagnostic in `crates/render/tests/gpu_frame.rs`. Take the initial poses of `a_camera_spin_does_not_recolor_the_wall` and `a_small_step_does_not_flash_a_wall` with a fresh renderer each. Call `draw_profiled` with readback enabled and wireframe off. Record the BGRA image and GPU time. Use `cone_pass_ms()` to identify the first normal pass and `cone_field_fine()` to start the 300 ms hold. Then replay the original camera motion. Compute luma on the presented bytes with RGB weights 0.2126, 0.7152 and 0.0722.

For the dense check use `shipped_scene()`, `Camera::opening()` and a fresh renderer for each count. Replace the lights with point lamps of colour (1, 0.95, 0.92). Place lamp `i` starting at zero at `(0.12 × (i % 8) − 0.48, 2, 0.04 × floor(i / 8) − 0.6)`. Compare the first frame with the same shader compiled with `STARTUP_SHADOW_RAYS` set to 256.
