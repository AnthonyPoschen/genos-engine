# 0050: GPU-driven culling, instancing, LOD, and a long view distance

Status: **Proposed** (11 Dec 2026) until this PR merges. **Accepted by Anthony 2026-12-11**: bindless materials (decision 4), and tiered raster paths in place of a ban on mesh shaders and software rasterization (decision 5, rewritten). The rest is proposed. Plan: [world plan](../systems/world/plan.md) phases W3 and W4. Design: [geometry LOD](../systems/geometry-lod.md), [rendering extras plan](../systems/rendering/extras-plan.md) steps 8 and 9.

## Context

The renderer records one draw per object. `in_view` is a CPU frustum test. The LOD pick is on the CPU ([geometry LOD](../systems/geometry-lod.md) stage 1). `MAX_OBJECTS` is 8 192 (`crates/render/src/pack.rs`). The far plane is 200 m. A 16 km world with forests has millions of instances and a horizon kilometres away.

The geometry LOD design and the extras plan already chose the method: compute culling with a two-pass depth pyramid that fills an indirect draw, and a cluster DAG later. Mesh shaders are out. This ADR makes that choice the decision for the world, and adds the parts the world needs: instance capacity, material binning, far stand-ins, and the depth range.

## Decision

1. **A persistent GPU scene.** Instances live in a GPU buffer that the CPU updates by small deltas (add, remove, move). An instance record is 48 bytes: the world cell index (`2 × i32`), the `f32` offset in that cell, a rotation (smallest-three `3 × i16` plus sign), a uniform scale (`f16`), the mesh id, the material id, and flags. Capacity is a setting: 1 M instances on High, 256 k on Low. `MAX_OBJECTS` stops being a scene limit.
2. **Compute culling, two-pass occlusion.** Pass 1 draws the instances that were visible last frame, then builds a depth pyramid (Greene 1993). Pass 2 tests the rest against that pyramid and draws what passes. A camera cut cannot leave a hole. The cull runs only when the camera or the instance set changed ([extras plan](../systems/rendering/extras-plan.md), LOD and culling).
3. **LOD on the GPU.** The cull shader picks the LOD level by projected error (`lod_error_px`), from the levels the cook stores. A switch uses the dither fade of geometry LOD stage 1.
4. **Indirect draws by bin.** Visible instances are compacted into one `vkCmdDrawIndexedIndirectCount` (Vulkan 1.2 core) per pipeline bin (opaque, alpha-tested, skinned, foliage). Materials are bindless: descriptor indexing into texture arrays (Vulkan 1.2 core, supported on the GTX 1060 floor). This replaces the one colour atlas of [ADR 0035](0035-cooked-package-runtime-load.md) for streamed worlds. The CPU records a fixed number of draws, whatever the instance count.
5. **Tiered raster paths, one fallback.** Anthony decided (11 Dec 2026) that a feature that needs a newer GPU is allowed when it has a fallback. At device open, the renderer reads the device's features (`VK_EXT_mesh_shader` with task shaders, `shaderInt64`, subgroup sizes, 64-bit atomics on images or buffers) and the measured tier picks a path. `geometry.raster_path` is `auto`, `indirect`, `mesh`, or `software`; `auto` takes the highest supported tier that the tier table allows.

   | Tier | Needs | Path |
   |---|---|---|
   | 0, the floor (GTX 1060, RX 580) | Vulkan 1.3 core | Compute cull and LOD, `vkCmdDrawIndexedIndirectCount`. Some features off or at lower quality (fewer instances, coarser LOD error, no cluster DAG). **This is the fallback for every tier.** |
   | 1 | Tier 0 | Cluster DAG (Karis 2021, geometry LOD stage 2) with compute cluster cull, still drawn by indirect draws. For terrain, cliffs, and far stand-ins. |
   | 2 | `VK_EXT_mesh_shader` | Task and mesh shaders cull and emit clusters (geometry LOD stage 3). |
   | 3 | 64-bit atomics | A compute software rasterizer for clusters whose triangles are smaller than a few pixels (the Nanite split), beside the hardware raster for large triangles. |

   Every tier draws the same picture within the gate tolerance of tier 0 on the same scene; a tier that fails the gate is not picked by `auto`. A tier is a performance choice, never a look the floor cannot show. Each tier is added in its own change with its own measurement on the owner's PC.
6. **Far stand-ins.** The far stand-in quadtree of [ADR 0049](0049-world-cells-and-shared-ref-counted-residency.md) is a set of ordinary instances. A tree beyond `impostor_distance_m` draws as an octahedral impostor (Brucks 2018). A node switches from its cells to its stand-in with the dither fade.
7. **Reversed-Z and an infinite far plane.** The depth buffer is `D32_SFLOAT`, cleared to 0, compare `GREATER_OR_EQUAL`, with an infinite far plane. Float depth with reversed-Z keeps a near-constant relative precision (about 2⁻²³) to any distance. `CAMERA_FAR` becomes `ViewSettings.view_distance_m` (the cull distance, default 20 km). The near plane stays 0.05 m.
8. **View distance and lighting reach are two values.** The view distance says what is drawn. The lighting reach says how far the near lighting tier (the surface light cache and the mesh SDF tracer) serves a pixel. Past it, the far tier serves (world plan phase W6). Today both are tied to 200 m.

## Rejected

- **Mesh shaders or a software rasterizer as the only path.** The floor hardware has neither fast. They are tiers 2 and 3 above the indirect-draw fallback instead.
- **CPU culling with more threads.** The draw count still grows with the scene. The CPU must also upload each visible instance each frame.
- **Logarithmic depth in the shader.** It writes `gl_FragDepth`, which disables early depth tests. Reversed float depth gives enough precision without it.
- **Camera-centred LOD rings for meshes.** LOD is a draw choice from cooked levels. It does not change stored light ([ADR 0012](0012-gi.md)).

## Consequences

- The tracer's instance list (mesh SDFs) becomes a filtered view of the same GPU scene: instances inside the lighting reach with `affects_light`. A culled instance stays in the tracer when it affects light, as it does today.
- **Conflict, named.** [Geometry LOD](../systems/geometry-lod.md) §5 says stage 3 (mesh shaders) contradicts ADR 0012's non-goals and needs Anthony's ruling. Anthony's tier decision of 11 Dec 2026 is that ruling: tiers 2 and 3 are allowed behind the tier-0 fallback.
- Every depth test in the renderer changes direction. The depth prepass `EQUAL` test, the G-buffer, the reflections pass, and fog read depth. Each is tested in the change that flips the depth.
- Picking in the editor reads the instance id from a visibility attachment or from the cull output. The editor pick stays a CPU ray against bounds until then.

## Exit tests

- 100 000 instances of 50 meshes in view: the CPU records ≤ 16 draw calls, and the CPU draw submission is ≤ 0.3 ms.
- Cull completeness: the GPU visible set contains every instance that a CPU brute-force test finds visible, over a 600-frame camera path with cuts (0 false negatives).
- Cull and pyramid ≤ 0.4 ms on the GTX 1060 at 1080p (owner's PC), ≤ 0.2 ms on the RTX 4070 at 1440p.
- Each tier above 0 that a device supports renders the `instances_100k`, `terrain_16km`, and `horizon` scenes within the tier-0 gate tolerance, and `auto` never picks a tier that fails it.
- Two planes 5 cm apart at 16 km resolve with no depth fighting in the `zfight` scene.
- A far stand-in switch: luminance change ≤ 4/255 at the switch (the pop test of geometry LOD §9).

## Networking

- Replicated state: none. The GPU scene, the pyramid, and LOD choices are local.
- Authority: the client that draws.
- Prediction / rollback: none. A rollback moves an instance by the normal delta.
- Determinism: the picture is local. The cull is not compared across peers.
- Headless server: no GPU scene, no pyramid, no draw.

## References

- Ulrich Haar and Sebastian Aaltonen, "GPU-Driven Rendering Pipelines", SIGGRAPH 2015 Advances.
- Graham Wihlidal, "Optimizing the Graphics Pipeline with Compute", GDC 2016.
- Ned Greene, Michael Kass, and Gavin Miller, "Hierarchical Z-Buffer Visibility", SIGGRAPH 1993.
- Brian Karis, "A Deep Dive into Nanite Virtualized Geometry", SIGGRAPH 2021 Advances.
- Ryan Brucks, "Octahedral Impostors", 2018.
- Nathan Reed, "Depth Precision Visualized", 2015.
- Emil Persson, "Creating Vast Game Worlds: Experiences from Avalanche Studios", SIGGRAPH 2012 (reversed depth and large-world rendering in Just Cause 2).
