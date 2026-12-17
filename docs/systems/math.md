# Math

The math library stores positions, directions, and rotations. Movement and the physics step use these values. It also holds the participating-medium closed forms that fog calls, the HDR exposure and display curves, and the proposed bloom chain.

## Goal

A game can place a point, aim a direction, and turn that direction. The camera and each placed object store those values.

## Intent

Components are `f32`. World positions are the exception: they become `f64` (`WorldPos`) under [ADR 0048](../adr/0048-64-bit-world-positions-camera-relative-rendering.md), accepted by Anthony 2026-12-11 and not built yet. Y is up. The ground is the XZ plane. Matrices are column-major. `A * B` applies `B` first.

Quaternion slerp takes the short arc when the dot product is negative. A zero vector normalizes to zero. The values are `Copy`. The operations do not allocate.

## Code

The crate is `crates/math`, package `genos-math`.

- `Vec2`, `Vec3`, and `Vec4` are in `src/vec.rs`.
- `Mat3` and `Mat4` are in `src/mat.rs`.
- `Quat` is in `src/quat.rs`.
- Fresnel, Snell, GGX, Beer–Lambert, mirror and portal maps, flat-water transmittance, and the Fresnel mirror-view budget are in `src/optics.rs`. The GLSL mirror is `crates/render/shaders/reflections.glsl`.
- [Water](water.md) uses the same Gerstner sum at a fixed world XZ. `gerstner_motion` returns height, normal and fluid velocity after a bounded horizontal inversion. `gerstner_surface` also returns one minus the determinant of the horizontal displacement map for foam shading. `GerstnerWave::phase_at` supplies the normalized direction, wave number and phase in double precision to both the sampler and the [ocean renderer](renderer.md#water-in-a-perspective-view).
- Participating-medium closed forms are in `src/media.rs`: transmittance, height-fog density, Henyey-Greenstein, the homogeneous in-scatter integral, and height-fog optical depth along a ray. `crates/render/shaders/media.glsl` is the GLSL mirror. `fog_along` and `height_fog_along` call the `f32` wrappers.
- Exposure, the Karis weight, PQ, the nit map, and the per-channel AgX curve are in `src/tonemap.rs`. `crates/render/src/hdr_output.rs` calls those functions. It does not keep a second copy. The full AgX formation (matrices, hue mix) stays in the renderer.
- The proposed bloom chain is in `src/bloom.rs` ([ADR 0028](../adr/0028-bloom.md)). `bloom`, `blur`, `filter_gain`, `compare`, and `pyramid_traffic_bytes` are the entry points. The renderer does not call them. The shipped pyramid stays `bloom_pyramid`.

## Game use

Build a position with `Vec3::new`. Add a scaled direction to move that position. Build a turn with `Quat::from_axis_angle`. Rotate a direction with `Quat::rotate`. `Mat4::from_quat` and `Mat3::from_quat` build that same turn as a matrix.

The camera stores `Camera.position` as a `Vec3`. `look_direction` returns the view direction. `update` adds a scaled ground direction.

Fog calls `transmittance_f32` and `homogeneous_inscatter_f32` from `fog_along`, and `height_optical_depth_f32` from `height_fog_along`. `phase_weight` calls `phase_hg_f32`.

The display pass calls `genos_math::tonemap` for EV100, exposure, the Karis weight, PQ, and the nit map. `agx_rec709` calls `agx_curve` for each channel. No game calls `genos_math::bloom`. That chain is the reference ADR 0028 asks a later GPU pass to match.

## Limits

Directions and rotations stay `f32`. "Positions stay `f32`" is superseded by [ADR 0048](../adr/0048-64-bit-world-positions-camera-relative-rendering.md) (accepted by Anthony 2026-12-11): world positions become `f64`, and the GPU receives camera-relative `f32`. Until world plan phase W1 lands, the code still stores `f32` positions. This crate does not build the Vulkan projection. The camera owns that matrix. Lighting probes and mesh vertices stay raw floats.

The medium closed forms are `f64` so the grade matches the analytic expression. The renderer calls the `f32` wrappers. A horizontal height-fog ray is `|cos θ| < 1e-4` (`HEIGHT_FOG_HORIZONTAL_COS`).

The bloom reference is `f64`. It is not a frame-time measurement. `pyramid_traffic_bytes` is the paper traffic at a resolution. The 4070 ceiling is 0.30 ms at 1440p. The GTX 1060 ceiling is 1.00 ms at 1440p. Both are ceilings over that paper model, not device timestamps.

## Networking

The closed forms are pure. Vectors are pure. The bloom chain is pure. Nothing here is replicated.

- Replicated state: none. Bloom is not on the wire.
- Authority: none. Every caller evaluates the same function. A server does not bloom.
- Prediction / rollback: none.
- Determinism: the value is fixed by the arguments.
- Headless server: the same functions. No grid and no picture.

## Decisions

- [ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md) keeps engine math in this repository.
- [ADR 0027](../adr/0027-hdr-presets-and-headless-curves.md) puts the scalar HDR curves here.
- [ADR 0028](../adr/0028-bloom.md) (proposed) puts the energy-conserving bloom reference here and leaves the renderer on ADR 0015.
- [ADR 0048](../adr/0048-64-bit-world-positions-camera-relative-rendering.md) (accepted by Anthony 2026-12-11, not built) makes world positions `f64`.
