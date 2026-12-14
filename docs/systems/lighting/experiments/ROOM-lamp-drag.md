# Room lighting during a lamp drag and a camera pullback

12 December 2026, Room, cone-traced cascades. The recording at 3.6–4.2 s and 8–10 s shows shadows breaking into patches during a drag. At 16–20 s the unlit side of the corner glows when the camera is close. These have separate causes. The replay uses the lamp and camera from the editor in a private instance of `debug/lighting`.

## First frame of a drag

After an idle frame, a lamp move could restart the 150 ms fade on every freshly traced edge tile. Even a complete High map then showed the 32 × 32 fallback at the edge. Continuous movement missed this failure in the existing sweep. Use the current version immediately during motion. Newly requested refinements of a parked lamp still fade in. The ordinary tile budget and the moving ray count still apply.

The paused-drag test parks the lamp, moves it 60 cm and compares the first presented frame with the settled image at the same position. Mean absolute error in the shadow edge band fell from **9.78 to 0.62 display codes** on lavapipe. The RTX 4070 also measured 0.62. This isolates direct shadows with bounce disabled. It does not guarantee full resolution when requests exceed the budget.

## Leaving the world layer

The floor's 2 m cells are centred at y = −1. At y = 23 the eye crosses their 24 m coverage boundary. A whole row could disappear in one frame. The light pass now uses the previous probe eye and the largest absolute axis distance to the surface. The existing 4 m blend width gives full weight up to 19 m, then a smooth fall to zero by 23 m. The half-cell margin accounts for residency being tested at cell centres. Only the far probe contribution fades. Direct illumination still has its own visibility.

At x = −4, z = −17, yaw 2.944 and pitch −0.97528, step from y = 22.99 to 23.01. At 320 × 180 with fixed exposure, 153 pixels used to change by more than one code. Now 30 change on lavapipe and 28 on the 4070. At 720 × 540 with EV100 −1 the mean displayed luma in the 4070 captures went from 9.00 to 4.99 before the change and from 3.34 to 3.34 after it. The tradeoff is visible dimming earlier in the pullback, especially in the shadowed room. This test measures continuity at one boundary.

Run the picture tests on a Wayland display with Vulkan. Both use the presented image. The knockout script repeats each with the named guard disabled and requires its own assertion to fail.

```sh
cargo test -p genos-render --test cone_moving_shadow a_lamp_drag_after_a_pause -- --nocapture
cargo test -p genos-render --test cone_stability leaving_the_world_layer -- --nocapture
bash scripts/ci-gate-knockout.sh
```

## Cost with GI enabled

Radeon 610M integrated graphics, Room at 960 × 540, Low, Vulkan GPU timestamps in a headless Weston session. Values are medians of twelve 20-frame GPU windows per cell across two launches per build. CPU tests and the editor were running on the machine. These are GPU times for this scene, with no claim about presented FPS, other cards or full world performance.

| Motion | Original frame (ms) | Updated frame (ms) | Reduction |
|---|---:|---:|---:|
| Still | 17.47 | 14.77 | 15.5% |
| Lamp | 28.90 | 25.02 | 13.4% |
| Solid | 20.90 | 17.84 | 14.6% |

- Low gathers probe lighting once per 4 × 4 block. Medium and High keep 2 × 2. The resolve still uses position and normal checks, fills unmatched surfaces and evaluates direct shadows per pixel. In a separate 2 → 4 → 2 run the stationary gather cost 3.76 → 1.23 → 3.56 ms. Changing just the gather in two matched views cost 0.08 and 0.03 codes on average per RGB channel. Individual channels changed by up to 53 codes near edges. Check thin surfaces and [distant cloth](../cone-traced-cascades-plan.md) before extending this setting to other presets.
- Each 8 × 8 lamp tile shares 81 distinct corner rays. That saves 175 initial rays per tile at every quality level. The world pass dispatches only 512 interior voxels per brick and skips the 488 apron invocations. In isolation these two savings made little difference to overall frame time.
- A position change rearms four full world updates and disables cone reuse in `cone_gpu.rs`. At the more distant camera, the median number of cones kept went from 19,336 stationary to zero during lamp movement. The trace passes rose from 1.57 to 3.52 ms. The next experiment should limit invalidation to the affected region and check both the old and new lamp position for stale light. Keep the existing lamp-follow test.

Start the debug binary with `--headless --menu hidden --scene room --size 960x540 --preset low --gpu-times 20`. Set fixed EV100 −1, turn off bloom, fog and reflections, and place the eye at (−2.045, 11.899, −8.563) with the angles above. Hold the lamp at (7, 7, 6), then loop to (−3, 7, 6) and back over 120 frames. Park it again and loop solid 0 between offsets (−2, 0, 0) and (2, 0, 0) and back over 120 frames. Discard at least 60 frames after each switch. Read `GPU_MS frame`, `cone_stats.pass_ms`, `map_tiles_traced` and `cones_kept`.

For an interactive comparison **omit** `--preset` and its environment mirror, apply the preset through MCP, then edit `cone_cascades.shade_scale` or `cone_cascades.bounce`. Verify `lighting.get_settings` after another draw. The write response reports the scene value. A launch preset replaces that value every draw. The first scale trial read back 2 after requesting 4 and was discarded.

## Open issues

**Wall glow.** See the [14 December follow-up](MOTION-lighting.md) for changes since this recording. On High use the same angles at (−1.738, 10.114, −7.279), lamp (7.345, 1.391, 6). With bounce on the floor and wall glow inside the corner. With bounce off the interior goes dark. A CPU reference also shows far less light there. The paused-drag fix leaves this fault visible. Trial changes to probe visibility, cone range at the first hit and plane rejection failed to remove it and were reverted. A useful next check is to trace which lit floor faces feed the corner across the wall before changing any visibility thresholds.

**16 km world.** The 200 m cone reach limits a march. Only the finest levels of the voxel field are clipped around the eye. Coarser bricks still build from the scene. The current world layer supplies local bounce only. For [W6](../../world/plan.md#w6-large-scale-lighting), bound the resident coarse data by streamed cells, preserve sky occlusion and the moving sun at distance, and blend overlapping distance bands into that result. Measure a camera traverse, a cell crossing and a turn back with fixed exposure, recording frame time and resident bytes as well as the picture. A room pullback cannot validate those budgets.
