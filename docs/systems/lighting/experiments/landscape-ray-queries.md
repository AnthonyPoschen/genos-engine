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
  approximates the ray origin with the eye. The later [glass and metal update](../../reflections-design.md)
  checks nearby surfaces before falling back to the environment.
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

A placement change retires the old instance structure after the last
frame fence. The renderer holds one set of bottom-level structures when
the geometry revision matches. The worker reuses the mesh directory,
and the GPU builds only the new top level. The current software trees
answer rays in the meantime. A changed mesh revision discards the set.
Check `reused_meshes` and `vertex_bytes` in `SHADOW_RAYS` after moving,
hiding or restoring an instance. When all meshes carry over, the vertex
upload should be zero.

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

## Shared surface lighting

Glass and metal reflections check the current transform ID as well as
depth and orientation when filtering finished diffuse pixels. A hardware
reflection that misses screen colour can use a completed near-grid
surface. The hit must agree with one front-facing plane, its clipping
edges and the instance owner. The point’s next link uses the low 16 bits.
The high half holds the same object slot plus one as the TLAS instance.
This identity lasts for the geometry revision. Slot 65,535 and above,
terrain and plants use owner zero and skip this lookup.

The direct surface value already includes diffuse reflectance. Multiply
the indirect irradiance by albedo divided by π once. The lookup stays
off while the solve is incomplete, during a relight, on a geometry or
lamp mismatch, and while beams are active. The existing cone trace
covers misses. No previous screen colour or beam illumination survives.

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

## Which shadow rays reach a surface?

[Epic's 2025 MegaLights presentation](https://advances.realtimerendering.com/s2025/content/MegaLights_Stochastic_Direct_Lighting_2025.pdf)
spends a bounded number of visibility rays on selected lights per pixel.
Genos already ranks four lights for landscape receivers. Before trying a
stochastic selection and denoiser, I checked which probes could use
those rays.

On returning to a dense Veyra street, 42,925 of 50,968 probes in one
capture had no matching voxel face. The lamp request dispatch took
7.46 ms. Tracing the requested map tiles took about 0.003 ms. In ranked
mode the surface gathers its own lamp visibility, and the voxel pass
rejects probes without a matching face. Skip the unmapped rays and
irradiance for those probes. Keep requests for shadow map tiles and
clear the probe's lamp IDs so the next frame cannot inherit invalid
visibility if the probe finds a face. Unranked scenes keep their
original path. The change adds no history of moving light or shadows.

I also shifted the 8 × 8 resolve groups by half the gather spacing.
The four samples around each receiver and the extra neighbours for
filtering stay the same. At a two-pixel pitch the shared tile needs
5 × 5 centres instead of 6 × 6. At four pixels it needs 3 × 3 instead
of 4 × 4. The dispatch covers the last partial group. Threads outside
the picture still participate in the shared-memory barriers.

### Veyra measurements on 1 January 2027

I compared release builds of the game editor against Genos `659b981c`
with High lighting and an RTX 4070. I used the same route at 1920 × 1080
twice and reversed the run order the second time. The updated build
also includes the [latitude correction](E07-hex-probe-grid.md#renderer-trials-on-veyra).
Each value is median total lighting time in ms over 85 frames.

| View | First baseline | First updated | Repeat baseline | Repeat updated |
|---|---:|---:|---:|---:|
| Street | 13.60 | 13.57 | 13.66 | 13.55 |
| Walk | 12.95 | 12.78 | 12.85 | 12.72 |
| Flight | 12.53 | 12.11 | 12.33 | 12.28 |
| Return flight | 12.74 | 12.05 | 12.26 | 12.21 |
| Lounge | 11.96 | 11.48 | 12.02 | 11.99 |
| Terminal | 13.04 | 12.16 | 12.81 | 11.72 |
| Verge | 12.05 | 11.95 | 11.82 | 11.83 |
| Street after visiting the terminal and verge | 21.20 | 12.31 | 20.35 | 13.37 |

The last row measures the street about 183 frames after arriving. The
lamp pass fell from 7.47 to 0.96 ms on the repeat. After another 180
frames the total was 19.76 ms before and 13.86 ms after. During motion
the gains were small. The return flight's 95th percentile went from
15.17 to 22.16 ms in one run and 22.63 to 21.89 ms in the other.

At 2420 × 1376 the street after the visits went from 14.90 to 15.47 ms.
That baseline had no lamp spike. The updated resolve alone took
3.21–4.69 ms across the route. The 8 ms ceiling remains out of reach.
Check `gate_presented` for moving spotlights and removal of direct and
bounced lamp light on the first frame, including with TAA enabled.
