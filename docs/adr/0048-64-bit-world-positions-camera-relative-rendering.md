# 0048: 64-bit world positions and camera-relative rendering

Status: **Proposed** (11 Dec 2026) until this PR merges. **Accepted by Anthony 2026-12-11**: decisions 1 to 4 and 6, including the supersession of [Math](../systems/math.md)'s "positions stay `f32`" and [ADR 0040](0040-vehicle-domains.md) decision 8. Decision 5 (the wire) was rejected as first written (`i32` millimetres) and is rewritten below as Anthony asked: the client holds exactly the server's position. Plan: [world plan](../systems/world/plan.md) phase W1.

## Context

The engine is built around rooms. Every position is `f32` ([Math](../systems/math.md)). The camera's far plane is 200 m (`CAMERA_FAR`, `crates/scene/src/camera.rs`). Only the physics orbit has an `f64` state (`WidePos`, [ADR 0040](0040-vehicle-domains.md)), and `World::shift_origin` rebases the `f32` poses for it.

The target is a 16 km × 16 km world. An `f32` has 24 bits of mantissa. The distance between two adjacent values (one ULP) is:

| Distance from the origin | One `f32` ULP |
|---|---|
| 100 m | 7.6 µm |
| 1 km | 61 µm |
| 4 km | 0.49 mm |
| 8 km (map centre at the origin, at the edge) | 0.98 mm |
| 16 km (origin at a corner, far corner) | 1.95 mm |
| 22.6 km (diagonal) | 1.95 mm |

These errors are too large for three things:

1. **Rendering.** A vertex is `model * local - camera`. Each `f32` term rounds by up to half an ULP. At 16 km, a first-person weapon 0.3 m from the eye jitters by about 1 mm each frame. That is several pixels at 1440p.
2. **Physics.** At 1/60 s, a body that moves at 0.06 m/s moves 1 mm per step. At 16 km that step is half an ULP. Slow motion stops, and sleep and contact thresholds fail.
3. **Lighting keys.** The surface light cache hashes integer world-cell coordinates from a world position. A 6.25 cm cell is 32 ULPs at 16 km. A key near a cell border can change with the rounding of the camera.

The server must also simulate players who are far apart. One process cannot keep one `f32` origin near all of them.

## Decision

1. **World positions are `f64`.** The scene, the ECS root transform, physics body positions, the server, the world cell index, and Rhai (whose float is already `f64`) store a world position as `f64` metres. The new type is `WorldPos` (`DVec3` in `genos-math`). Rotations, scales, velocities, local offsets, mesh vertices, and GPU data stay `f32`.
2. **The GPU sees camera-relative `f32`.** The CPU computes each translation as `(object_world - camera_world)` in `f64`, then narrows it to `f32`. The view matrix has no translation. A GPU-driven instance stores its world cell index (integers) and an `f32` offset inside the cell. The cull shader computes `(cell - camera_cell) * cell_size` exactly in integers and then adds the two small `f32` offsets ([ADR 0050](0050-gpu-driven-rendering.md)).
3. **Lighting keys stay world-anchored.** The renderer uploads the camera's integer world cell and its `f32` offset inside that cell. A shader rebuilds an integer world-cell coordinate from those values and the camera-relative position. The cache key is the same for every camera position. "Stored light does not depend on the camera" ([ADR 0012](0012-gi.md)) stays true.
4. **Physics stores `f64` positions and solves in a local frame.** A body's position is `WorldPos`. The broadphase uses `f32` bounds relative to the body's world cell. The narrowphase and the solver for a pair, or for an island, work in `f32` relative to an anchor (the first body's position). The integrator adds an `f32` displacement to the `f64` position. This is the Jolt double-precision layout. `World::shift_origin` stays for the orbit fixture and becomes a no-op for the world.
5. **The wire is lossless.** A replicated position lies on a fixed-point grid of 2⁻¹⁶ m (15.3 µm). The server snaps each replicated body's `f64` position to that grid at the end of every tick. Every multiple of 2⁻¹⁶ below 2³⁷ m is exact in `f64`, so the grid value and the `f64` value are the same bits. The wire carries the world cell index and the fixed-point offset in that cell, delta-encoded against the snapshot the client acknowledged ([core-networking plan](../systems/core-networking/plan.md), Positions on the wire). The client rebuilds the same `f64` bits. Server and client hold bit-identical positions, so nothing drifts or jitters between them. Rotations and velocities are snapped to their wire grids the same way.
6. **The world origin is the map's south-west corner at sea level.** Positions in the map are positive on X and Z. This keeps the world cell index non-negative.

## Origin rebasing, evaluated

Origin rebasing (also called a floating origin) keeps `f32` everywhere and moves the origin to the camera when the camera goes too far. Unity games and `World::shift_origin` use it.

| Need | `f64` positions + camera-relative render | `f32` + origin rebasing |
|---|---|---|
| Server with players 16 km apart | Works. One frame for all. | Fails. One origin cannot be near all players. It needs one physics scene per player group. |
| GPU resident data (instances, lighting keys, the tracer's instance list) | Never rewritten. | Every rebase rewrites every resident position on the GPU. That is a hitch and a lighting key change. |
| Editor and agent tools | One stable coordinate per object. MCP replies stay valid. | Coordinates change after each rebase. A stored reply goes stale. |
| CPU cost | Positions are 24 bytes, not 12. Scalar `f64` math is as fast as `f32` on x86-64 and ARM64. SIMD width halves for positions only. | No extra bytes. |
| GPU cost | None. The GPU never sees `f64`. | None. |
| Code change | Large: scene, ECS, physics, render upload, scripts. | Medium, and every system must listen for the rebase event. |

The decision is `f64`. Rebasing stays inside physics only for the orbit fixture, where it already works.

## Rejected

- **`f32` everywhere and a 4 km map limit.** The world target is 16 km.
- **Integer fixed-point positions (`i64` micrometres).** These are cross-platform deterministic. But every math path would need a conversion, and the physics plan does not require cross-platform bit identity. The wire is already integer millimetres.
- **`f64` on the GPU.** Many consumer GPUs run `f64` at 1/32 or 1/64 of the `f32` rate. Metal through MoltenVK has no `f64` in shaders.
- **Floating origin for the world.** See the table above.

## Consequences

- `genos-math` adds `DVec3` and the narrowing helpers. [Math](../systems/math.md) says "Positions stay `f32`". This ADR changes that rule for world positions. Directions and local positions stay `f32`.
- **Superseded (accepted by Anthony 2026-12-11).** [ADR 0040](0040-vehicle-domains.md) decision 8 ("A wide position for every body stays out"), [Math](../systems/math.md) ("positions stay `f32`"), and the `CONTEXT.md` **Wide position** clause "Math positions stay `f32`". Each file carries a note that points here. The orbit's `WidePos` becomes a `WorldPos`.
- The physics plan's wire table (millimetres relative to `World::origin`, `i32`) is replaced by the lossless cell-and-offset form of decision 5. The core-networking plan wins on wire names.
- The snap to 2⁻¹⁶ m costs at most 7.6 µm per tick per axis, by round-to-nearest. A body at 0.05 m/s moves 54 grid steps per tick, so slow motion survives.
- The render upload changes from a world matrix per object to a camera-relative matrix per object. `CAMERA_FAR` becomes a setting ([ADR 0050](0050-gpu-driven-rendering.md), world plan W4).
- Save files and scene files write `f64` text. Old `f32` files parse without a change.

## Exit tests

- A unit cube at (16 000, 50, 16 000) seen from 1 m away, with the camera moving 1 mm per frame for 600 frames: the clip-space position of each corner changes monotonically, and the deviation from the `f64` reference is < 1 µm in eye space.
- A box that slides at 0.05 m/s on a plane at (16 000, 0, 16 000) for 10 s ends within 1 µm of the same box at (0, 0, 0).
- A surface at 16 km gives the same 6.25 cm cache key from 1 000 random camera positions within 200 m.
- A snapped pose at (16 000.123, 7.5, 15 999.9) goes to the wire and back with the same `f64` bits, and 10 000 ticks of a moving body on a server and a client that reads only the snapshots end with identical bits.

## Networking

- Replicated state: the snapped `f64` position as a world cell index plus a 2⁻¹⁶ m fixed-point offset, delta-encoded. No origin message for the world.
- Authority: the server's `f64` position.
- Prediction / rollback: the owned body predicts in `f64`, snapped like the server. Replay restores the exact server bits from the snapshot.
- Determinism: same-process `f64` and `f32` math is deterministic. Cross-machine peers hold the server's bits for every replicated position; a predicted owned body is compared bit for bit after the snap.
- Headless server: `f64` positions, no GPU narrowing.

## References

- Unreal Engine 5, "Large World Coordinates" documentation (doubles on the CPU, a tile and an offset on the GPU).
- Jorrit Rouwé, Jolt Physics, "Big Worlds" and `JPH_DOUBLE_PRECISION` documentation (double positions, float solver in a local frame).
- Peter Freese, "Solving Accuracy Problems in Large World Coordinates", Game Programming Gems 4, 2004.
- Chris Thorne, "Using a Floating Origin to Improve Fidelity and Performance of Large, Distributed Virtual Worlds", 2005.
- Godot Engine, "Large world coordinates" documentation (`precision=double` builds).
