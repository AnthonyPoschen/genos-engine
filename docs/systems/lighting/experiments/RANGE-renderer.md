# Keep bounce visible when pulling back from Room

15 December 2026 · RTX 4070 · High · Vulkan

At the reported editor pose, 26.65 m above the floor, the bounce capture was completely black. All five cascades ran. None dropped a probe. The world layer had already faded out at 23 m. A camera still looking down at most of Room lost the indirect light from its surfaces.

![Room from the first editor pose. The same lamp illuminates the corridor directly in both versions. On the right bounce lights the return wall as well.](img/range-editor.png)

## Keep resolution near the room

The [four-level experiment](RANGE-world-layer.md) used 4 m cells by 22 m. The renderer keeps 2 m cells at both reported positions, then increases spacing to limit the number of probes in the distance. Distances use the largest absolute offset along any world axis from the eye. Each face blends at most two adjacent levels.

| Distance | Cell spacing or effect |
|---|---|
| 0–6 m | 1 m |
| 6–10 m | Blend from 1 to 2 m |
| 10–32 m | 2 m |
| 32–40 m | Blend from 2 to 4 m |
| 40–64 m | 4 m |
| 64–80 m | Blend from 4 to 8 m |
| 80–88 m | 8 m |
| 88–120 m | Fade the indirect contribution to zero |

Insert considers cell centres to 128 m. Overlapping bands keep both candidates available when the face and the cell centre are on opposite sides of a blend boundary. The 2 m fallback stays available near the eye. Both passes compute the same update turn from a block of two coarsest cells along each axis. This groups updates in 16 m blocks. The allocation, two world cascades, one-in-eight refresh and four full updates after a lighting change stay the same. This is local lighting within a large world. It does not compute detailed bounce across 16 km.

## Reproduce the views

Use Room at 2526 × 1376, High, lamp 0 at (20.44344, 1.78688, 6), RGB (4.768, 4.768, 4.768). The image above is a crop of the renderer replay with the default exposure. The release editor also reproduced the change at this size.

- The high camera was at (5.65378, 26.64814, 21.18717), yaw −0.40799 and pitch −1.106. At fixed EV100 −1 with bloom, fog and reflections off, mean image luminance in the bounce view rose from zero to 0.00148.
- The second camera was at (2.31932, 22.48058, 12.82735), yaw −0.38401. Change pitch from −1.274 to −1.10, then −0.93, then return to −1.274. At fixed exposure the mean at the first angle rose from 0.00068 to 0.00233. The return measured 0.00236.
- Compare the same rays at the first and third angles using the 60° vertical field of view. Sample every third pixel. Keep lit points above four luma codes in either view, excluding gradients of five codes or more within two pixels in direct or bounce. On the extended build 13,363 matching points differed by 0.50 codes on average, with a maximum of two. The same test before the change had a maximum of three. This check excludes edges and does not cover an orbit that moves the eye.
- On the first four-level build, with only auto exposure reenabled, the exposure scale changed even with pitch held still, from 2.40 to 2.82, then reached 3.09 at the third angle. Matched points changed by up to 13 codes. Exposure adaptation can change apparent brightness independent of probe visibility. The exposure model is unchanged.

## Distance and wall checks

Move lamp 0 inside to (0, 2.5, 3). Look down from (0, y, 0), yaw 0, pitch −1.535, on High at 1280 × 720. Wait 76 frames per stop. [Captured bounce](RANGE-live-distance.csv) covers 18–128 m. The mean includes the shrinking footprint of the room. At 80 m it measured 0.00287, up from zero. At 128 m it was zero again. The closed corner still had a peak channel of zero with the lamp outside at 1357 × 761, 1920 × 1080 and 3840 × 2160.

```sh
cargo test -p genos-render --test cone_stability leaving_the_world_layer_does_not_switch_off_a_wall_at_once -- --exact --nocapture
```

The presented-frame check requires actual bounce at the first editor pose and at 80 m. It also crosses the last floor cell boundary from 123.99 to 124.01 m with the camera zoomed in. Ten pixels changed by more than one code. Disabling the fade with `--features knockout` and `GENOS_KNOCKOUT=cone_world_fade` raised that to 299 and failed the test.

## Dense scenes and high resolutions

![The courtyard from the same camera. The sides of the distant walls pick up indirect light on the right.](img/range-courtyard.png)

Two limits mattered in the [144-wall courtyard](RANGE-world-layer.md).

- The initial wall check stopped caching visibility above 128 analytic shapes. The renderer now saves decisions even for the full scene walk. It reserves 32 KiB for bounds on up to 256 shapes. A larger scene can still be expensive on a cold frame or when geometry changes.
- The signed probe key runs from −128 to 127 cells along each axis. At high resolution the finer spacing in a blend can leave this range. The minimum spacing now includes room for the finer level, neighbouring cells, rounding and the surface offset. Both the current view and previous view use this calculation. This took the 80,973 rejected requests per courtyard snapshot to zero. Many requests refer to the same probe.

[GPU frame times](RANGE-live-gpu.csv) in ms at 1920 × 1080, High, on an RTX 4070. Use fixed EV100 −1, no bloom, fog or reflections. Hold the first editor pose with the reported lamp, then move the lamp from (−1, 1.86, 6) to (7, 1.86, 6) and back in 120 frames. Use the earlier courtyard pose and lamp path for Yard. Sample 120 stationary and 240 moving frames after warmup.

| Version | Room still | Room moving | Yard still | Yard moving |
|---|---:|---:|---:|---:|
| 24 m with the wall checks | 1.844 | 2.336 | 11.727 | 30.258 |
| Extended world layer | 1.889 | 2.491 | 12.604 | 32.315 |
| Plus visibility reuse in dense scenes | 1.857 | 2.380 | 6.974 | 12.404 |
| Plus probe key range check | 1.919 | 2.626 | 7.555 | 13.383 |

Room used two launches per version. Yard used one for each of the first two versions and two each for the others. The desktop was active and the CSV includes competing GPU load. Compared with the short range plus wall checks, the final version cost about 0.29 ms more with a moving lamp in Room and saved 16.88 ms in Yard. The original [courtyard measurements](RANGE-world-layer.md) predate full wall visibility. The moving cost here still exceeds that earlier 7.83 ms result.

### Final release check at the original wall view

One more launch at each size repeated the [WALL timings](WALL-renderer.md#gpu-cost-in-room) after both changes. Mean GPU frame times are in milliseconds. The lamp and camera differ from the high pose in the table above. The desktop was particularly active at 1440p and 4K.

| Size | Still | Moving lamp |
|---|---:|---:|
| 1280 × 720 | 1.560 | 2.153 |
| 1920 × 1080 | 2.514 | 3.213 |
| 2560 × 1440 | 3.861 | 4.623 |
| 3840 × 2160 | 8.077 | 8.602 |
