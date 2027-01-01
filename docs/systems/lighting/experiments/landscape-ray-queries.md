# Landscape ray queries and reflected sky

Veyra spent more time on the view through a window than on some outdoor
views. The frame profile put the pane in `glass`, outside `lighting`. Count
the whole path with [`GPU_MS lighting_total`](../../renderer.md#measure-total-lighting-cost).
Compare timestamps from the same frame. Sum first, then take the median.
The extra sky work for glass appears in `weather_sky`.

## Which work can be shared?

The [2022 Lumen presentation](https://advances.realtimerendering.com/s2022/SIGGRAPH2022-Advances-Lumen-Wright%20et%20al.pdf)
describes reusing world radiance for different shading passes and
interpolating screen samples on compatible surfaces. Genos already
gathers cone probes on a grid, rejects incompatible normals and planes,
and evaluates missed surfaces in the fill pass. Keep that gather and
its existing real-time bounce. A moving beam needs the receiver's current
position and the current path to the source.

* Share visibility geometry. Reuse each local mesh across placements
  and across rays, including sun rays from the voxel field. A light
  can move or go out without rebuilding the meshes. Each query still
  traces the current path. Analytic and moving blockers keep their own
  tests. Spotlights still contribute direct light only.
* Share regional sky lighting with nearby [glass](../../weather.md).
  Interpolate smooth sky directions. Keep the direct trace at sharp
  cloud boundaries, around the discs and on distant panes. Preserve
  per-fragment transmission, Fresnel and absorption. The sky grid
  approximates the ray origin with the eye. Glass still has no local
  scene reflection from a Lumen-style surface cache.
* Avoid new light history. The existing cone cache and antialiasing
  retain their own history. Removing a point lamp must clear the
  direct and bounced contributions on the next frame with the updated
  scene. The presented image can retain a small antialiasing residual.

[Epic's performance targets](https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-performance-guide-for-unreal-engine)
cover GI, reflections and volumetric fog at 1080p internal resolution.
The Genos comparison also charges direct lighting and shadows. A 100 FPS
frame has 10 ms for the entire pipeline, including geometry and CPU work.

## Lifetime and fallback

The renderer checks Vulkan 1.2, device addresses, acceleration structures
and ray queries. The optional shaders compile when a landscape is present.
A cold driver cache can add seconds. The software path remains available
during construction and on missing features, optional pipeline errors or
allocation failure. It rechecks the candidate triangle on every ray.

After three stable updates a worker unpacks shared triangles from the
resident software trees. The render thread records one bottom-level
acceleration structure per mesh and a top-level structure for placements.
The build runs on the frame queue. It can cause a hitch on large edits.
The previous submission retains its buffers until its fence signals.
The build inputs and scratch space also retire behind a fence.

A geometry or placement revision change invalidates the structure before
the next draw. So does moving more than 2,048 m along any axis from
its anchor. Subtract the anchor before applying the receiver offset to
keep the shadow lift at large world coordinates. Structural instances
have mask 1 and trim has mask 2. In the 50–100 m fade band, a wall
behind trim must still fully block a lamp. Mapped lamps keep both.

With `--performance-profile`, look for `SHADOW_RAYS path=hardware` and
the instance, triangle and byte counts. Veyra on an RTX 4070 used
2,769 meshes, 1,192,563 triangles and 204,493 instances. The allocations
totalled about 143 MiB resident and 271 MiB during construction,
including staging. These figures exclude the existing software trees,
lighting field, driver allocations and worker memory.

## Regression checks

Run on a ray-query device and check the software path as well.

```sh
cargo test --locked -p genos-render --lib cached_landscape_keys_follow_live_edits_and_visibility
cargo test --locked -p genos-render --test gate_presented -- landscape passing_cloud on_the_first_frame --test-threads=1
cargo test --locked -p genos-render --test cone_stability --test cone_moving_shadow -- --test-threads=1
```

The checks cover live edits, rotated shadows, moving a beam, deleting a
point lamp while another stays lit, and hiding and restoring glass as the
sky changes. For a game comparison, use the release editor with the same
Veyra camera route and quality settings. Include a stationary street,
a walk, flight in both directions, the lounge, terminal and verge, and a
return to the original street after streaming.

## Veyra measurements

The first full route with accelerated startup used the RTX 4070 at
2420 × 1376 with temporal antialiasing. Each entry gives a median of
85 frames in milliseconds. The baseline was Genos 3ee83c9f. The update
includes the glass change, accelerated shadows and restored HDR compose
flags. A CPU build overlapped part of the route. These numbers describe
the combination on one device.

| View | Combined before | Combined after | Resolve after |
|---|---:|---:|---:|
| Street | 23.55 | 15.24 | 3.34 |
| Walk | 24.12 | 14.93 | 4.26 |
| Flight | 25.57 | 14.49 | 3.25 |
| Lounge | 27.08 | 13.10 | 3.86 |
| Terminal | 19.53 | 15.91 | 4.94 |

The lounge glass draw fell from 11.12 to 0.17 ms. While the first GI
field loaded, startup direct lighting took about 166 ms per frame on
the software path and 21–25 ms on several frames after the hardware
build. The first frames still pay for software traversal. The 4–8 ms
target remains open. In the terminal, even the GPU work outside lighting
exceeded the entire 10 ms frame budget.

Three trials did not justify retaining more shader code. Sharing a list
of potential sun blockers per 8 × 8 tile improved the street but slowed
motion. A shorter lamp-ranking loop gave inconsistent results. Deferring
the union of lamp lists until after surface matching left walk resolve
at 4.26 ms and moved flight resolve from 3.25 to 3.26 ms.
