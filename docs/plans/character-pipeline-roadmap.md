# Character Pipeline Roadmap

Date: 2026-12-07.
Status: Complete. Note (8 Dec 2026): the Phase 5 soldier files (`assets/source/soldier/`, `assets/built/soldier/`, `assets/meshes/soldier.json`) and its weapons were removed. A new soldier is being rebuilt from a clean slate in a separate stream; the pipeline and its tools stay. Engine tests use the fixtures in `assets/test/` (see `docs/engine/assets.md`). The phases below are history.
Document path: `docs/plans/character-pipeline-roadmap.md`.

## Goal

Author AAA-quality game characters with sharp facial anatomy, clean joint deformation, and rich surface micro-detail inside a 40k to 100k triangle game budget. Separate dense sculpting from runtime delivery so both AI agents and human artists edit a high-poly source and build a game-ready low-poly asset automatically.

## Objective

Close the quality gap between raw voxel-sculpted meshes and modern high-to-low game character pipelines:

- Keep high-detail sculpting (1 to 5 million triangles, 10 million faces at most: the `max_faces` setting) in `assets/source/<name>/` for baking only.
- Ship a clean 30k to 100k triangle LOD0 mesh with baked normal, ambient occlusion, curvature, roughness, and albedo maps in `assets/built/<name>/`.
- Replace coarse coordinate-blind face sculpting with clean quad face templates, feature-aware polish, and high face texel density.
- Replace volume-collapsing skinning and air-gap weight leaks with Dual Quaternion Skinning (DQS), Laplacian bone heat, and twist bones.
- Avoid cloning stylus-centric ZBrush tools; implement only the high-leverage algorithms that improve automated and agent-driven authoring.

## Current inventory and gaps

`genos-engine` already provides the core sculpt and retopology building blocks:

- Sculpt and remesh: `crates/meshkernel/src/voxel_remesh.rs`, `crates/meshkernel/src/sculpt_brushes.rs`, `crates/meshkernel/src/mask.rs`, and `crates/meshkernel/src/multires.rs`.
- Retopology and UVs: `crates/meshkernel/src/retopo/`, `crates/meshkernel/src/unwrap.rs`, and `crates/meshkernel/src/pack.rs`.
- Sparse linear solver: `crates/meshkernel/src/sparse.rs` and `crates/meshkernel/src/biharmonic.rs`.
- World renderer atlases: `crates/render/src/world.rs` already defines normal and roughness atlas flags.
- Workflow specification: `docs/systems/mesh-sculpt-retopo.md`, `docs/systems/mesh-skill-gaps.md`, and `skills/humanoid/MESH.md` (was `skills/mesh-editing/CHARACTER-BODY.md`).

Six concrete gaps currently block character quality:

1. **No high-to-low map baker:** `meshkernel` and `genos-bake` have no ray-cast baker for tangent-space normal, ambient occlusion, or curvature maps.
2. **Albedo-only mesh viewer:** Mesh assets and the `genos-editor` GPU Mesh Viewer bind albedo textures only, without normal or roughness maps.
3. **JSON size ceiling:** `assets/meshes/soldier.json` is about 140 MB at 117,405 faces, so 1 to 5 million face masters require binary storage.
4. **Coarse face authoring:** Sculpting a face on a 6.8 mm voxel grid leaves lumpy cheeks, blunt eyelids, and tiny box-projected face UVs.
5. **Linear Blend Skinning and Euclidean weights:** `crates/meshcheck/src/skin.rs` uses plain LBS, and `auto_weights` in `crates/meshkernel/src/skin.rs` uses straight-line distance that leaks across fingers, thighs, and armpits.
6. **Object-space multires offsets:** `crates/meshkernel/src/multires.rs` stores offsets in object space, so sculpted detail does not rotate with posed limbs.

## Phase overview

| Phase | Focus | Primary crates | Status |
|---|---|---|---|
| Phase 1 | Binary mesh storage, high-to-low map baker, PBR mesh viewer, and build command | `meshkernel`, `meshasset`, `editor`, `render` | `done` |
| Phase 2 | Clean quad head and hand templates, Project All, feature-aware polish, and sculpt fixes | `meshkernel`, `assets/templates/` | `done` |
| Phase 3 | Dual Quaternion Skinning, Laplacian bone heat, twist bones, and corrective shapes | `meshkernel`, `meshcheck`, `render` | `done` |
| Phase 4 | Tangent-space multires and anatomical face texturing | `meshkernel`, `tools/` | `done` |
| Phase 5 | Soldier reference rebuild and live GPU proof gate | `assets/source/soldier/`, `assets/built/soldier/` | `done` |

## Phase 1: Binary storage, high-to-low map baker, and PBR viewer

Deliver the automated high-poly to low-poly asset build path and render baked maps live in `genos-editor`.

- [x] **P1.1 Binary mesh format (`*.gmesh`):** Add a deterministic binary mesh format for 1 to 5 million face masters with fast load, save, and JSON round-trip tests.
- [x] **P1.2 High-to-low ray-cast map baker:** Build a BVH-accelerated baker that casts rays from low-poly UV texels onto the high-poly master to write MikkTSpace `*_normal.png`, hemisphere `*_ao.png`, and `*_curvature.png` with edge padding.
- [x] **P1.3 Weighted UV texel density:** Extend `pack_uvs` in `crates/meshkernel/src/pack.rs` with per-part scale weights so `head` and `hands` receive 3x to 4x higher pixel density than torso and legs.
- [x] **P1.4 PBR maps in mesh assets and GPU viewer:** Bind `normal`, `roughness`, `metallic`, and `ao` maps in `genos-meshasset` and the Vulkan GPU Mesh Viewer, with channel inspection views (`albedo`, `normal`, `ao`, `roughness`).
- [x] **P1.5 Automated build command (`genos-mesh build`):** Add 1 deterministic CLI and MCP command that reads `assets/source/<name>/`, re-projects or builds the low-poly cage, bakes all maps, and writes `assets/built/<name>/`.

**Phase 1 exit gate:** Bake a 500k+ triangle test sculpt onto a 10k triangle low-poly mesh in under 15 s on CPU, inspect the normal-mapped result in `genos-editor`, and verify zero ray-miss artifacts and valid Vulkan validation.

## Phase 2: Clean quad templates, Project All, and feature-aware polish

Replace lumpy coordinate-blind face sculpting with clean anatomical edge loops and stable high-to-low projection.

- [x] **P2.1 Clean quad base head template:** Author a verified quad head mesh with concentric loops for eyelids, nose, nostrils, lips, nasolabial fold, and jaw, plus a single scalp-back LSCM UV seam.
- [x] **P2.2 Clean quad base hand template:** Author a verified 5-finger quad hand mesh with 3 knuckle loops per finger and a clean wrist seam ring for `loop_bridge`.
- [x] **P2.3 `project_all` command:** Implement `Project All` in `crates/meshkernel` to re-project an existing low-poly cage or `multires` mesh onto a modified high-poly sculpt without breaking UVs, seam rings, or skin weights.
- [x] **P2.4 Feature-aware polish (`polish_features`):** Add a smoothing operator that removes surface noise while locking PolyGroup borders and sharp creases (eyelid rims, lip line, jawline, cloth seams).
- [x] **P2.5 Core sculpt and check fixes:** Reject boolean `mirror` in `brush_stroke` with a clear error, fix the `on_surface: true` small-radius BFS stall, and accelerate `layer_check` with a spatial BVH so 100k+ face meshes finish in under 5 s.

**Phase 2 exit gate:** Re-project the quad head template onto a sculpted head variant with 0 folds, 0 non-manifold edges, 0 boundary loops, and crisp eyelid and mouth loops in clay and curvature renders.

## Phase 3: Volume-preserving rigging and deformation

Eliminate joint pinching, cross-limb weight bleeding, and rigid gear stretching during animation playback.

- [x] **P3.1 Dual Quaternion Skinning (DQS):** Replace plain linear matrix blends in `crates/meshcheck/src/skin.rs` (`posed_vertices`) and runtime skinning with DQS (plus optional per-bone DQS-LBS blend factor).
- [x] **P3.2 Laplacian bone-heat weights:** Replace straight-line `1/d^2` `auto_weights` in `crates/meshkernel/src/skin.rs` with sparse Laplacian heat diffusion built on `crates/meshkernel/src/sparse.rs` so weights follow mesh connectivity and never cross air gaps.
- [x] **P3.3 Edge weight smoothing and rigid part locks:** Add `smooth_weights` along mesh edges and `lock_part_bone` so hard-surface gear (pouches, buckles, helmet, rifle) binds rigidly to 1 bone.
- [x] **P3.4 Twist bones and joint-loop checks:** Add clavicle, upper-arm twist, and forearm twist bones to the standard humanoid rig, and check 3-loop joint support in `evaluate`.
- [x] **P3.5 Pose-space corrective blendshapes:** Support sparse per-vertex delta shapes driven by joint rotation angles for extreme shoulder raises and deep crouches.

**Phase 3 exit gate:** Pass deterministic unit tests proving under 5% cross-section volume loss at 90 degree forearm twist and 120 degree elbow bend, plus zero cross-finger or inner-thigh weight bleed.

## Phase 4: Tangent-space multires and anatomical face texturing

Keep fine sculpt detail aligned under pose edits and upgrade facial texture realism.

- [x] **P4.1 Tangent-space `multires` offsets:** Upgrade `crates/meshkernel/src/multires.rs` from object-space offsets to tangent-space displacements so high-level detail rotates cleanly with low-level edits.
- [x] **P4.2 Anatomical skin and gear texture recipe:** Drive skin warmth (cheeks, nose, ears), socket shadow, feathered eyebrows, sclera-iris-lashline contrast, lip color, and gear edge wear from baked AO and curvature maps.
- [x] **P4.3 Front and side reference projection:** Add an optional portrait projection helper that maps orthographic reference views onto the clean head UV island as an albedo starting point.

**Phase 4 exit gate:** Render a close-up face with baked normal, AO, roughness, and anatomical albedo maps showing smooth planes, crisp eyelid margins, natural skin zones, and zero box-UV seams.

## Phase 5: Soldier reference rebuild and proof gate

Prove the full automated pipeline end to end on the USMC soldier asset.

- [x] **P5.1 Rebuild soldier master:** Move the high-poly soldier source into `assets/source/soldier/`, replacing the head and hands with Phase 2 quad templates sculpted at high detail.
- [x] **P5.2 Build game-ready soldier:** Run `genos-mesh build soldier` to generate a 50k to 80k triangle LOD0 mesh plus 2048x2048 albedo, normal, AO, and roughness maps in `assets/built/soldier/`.
- [x] **P5.3 Live GPU visual and rig proof:** Inspect bare body, close-up face, dressed kit, and `aim_idle`, `run`, and `crouch_walk` clips on real Vulkan hardware, confirming all bare-body, topology, UV, and deformation gates pass.

**Phase 5 exit gate:** The rebuilt soldier passes every automated gate and beats both our previous rebuild and the reference benchmark on face realism, silhouette polish, and animation volume retention.

## Non-goals (skipped ZBrush features)

Do not spend engineering effort cloning stylus-driven ZBrush features that give low return for agent and automated workflows:

- Do not build 50+ stylus brush variants, custom alpha stamp libraries, or pressure-curve UI.
- Do not build ZSpheres UI, interactive FiberMesh grooming, or manual Polypaint stylus strokes.
- Do not add automatic destructive retopology inside every sculpt step; re-project a stable cage instead.

## Observability and debug probes

Every phase exposes deterministic metrics and visual inspection probes through `genos-editor` and MCP:

- **Baker probes (Phase 1):** Ray-miss count, max projection distance, bake time in milliseconds, and a ray-miss heatmap image.
- **UV probes (Phase 1):** Per-part texel-density report (pixels per meter) and a UV density checkerboard view.
- **Projection and polish probes (Phase 2):** Mean and p95 surface distance before and after `project_all`, plus fold and boundary-loop counts.
- **Rigging probes (Phase 3):** Per-joint volume retention ratio (DQS vs rest), max edge stretch ratio, cross-component weight bleed check, and a per-bone weight heatmap overlay.
- **Viewer probes (Phase 1 and 4):** Toggleable `solid`, `albedo`, `normal`, `ao`, `roughness`, and `wire` modes in `genos-editor`.

## Networking contract

This pipeline is an offline asset authoring and runtime mesh presentation system. Gameplay networking stays outside its scope, with these 5 contract lines:

- **Replicated state:** None for authoring; at runtime, gameplay replicates only asset ID, slot selection, and animation state (clip ID, normalized time, and blend weights).
- **Authority:** The editing client owns source edits and local bakes; the authoritative server selects runtime animation states and active gear slots.
- **Prediction / rollback:** None for authoring; runtime animation state rolls back and re-samples deterministically from replicated clip time.
- **Determinism:** Binary serialization, BVH ray-casting, UV packing, bone-heat solves, and DQS pose evaluation use deterministic ordering with zero random numbers.
- **Headless server:** The headless server loads collision and skeleton bounds only and skips high-poly sources, map baking, and GPU texture uploads.

## Progress log

| Date | Task ID | Summary | Commit |
|---|---|---|---|
| 2026-12-07 | Roadmap | Created initial character pipeline roadmap from soldier rebuild retro and benchmark review. | `9cb547bb` |
| 2026-12-07 | P3.1–P3.5 | Implemented Dual Quaternion Skinning, sparse Laplacian bone heat, weight smoothing, rigid locks, twist bones, and corrective shapes. | `b592e08c` |
| 2026-12-07 | P1.1, P1.2, P1.5 | Implemented `.gmesh` binary format, BVH high-to-low ray-cast map baker, and `genos-mesh-build` CLI. | `09ee1e89` |
| 2026-12-07 | P1.3, P1.4 | Implemented weighted UV texel density, `head_back` seam preset, PBR asset maps, and GPU viewer inspection channels. | `f6bfe06d` |
| 2026-12-07 | P2.3–P2.5 | Implemented shared `TriBvh`, `project_all`, `polish_features`, brush mirror validation, BFS fix, and BVH `layer_check`. | `d34a7f00` |
| 2026-12-07 | P2.1, P2.2, P4.1–P4.3 | Implemented tangent-space `multires`, quad `base_head` and `base_hand` templates, and AO/curvature skin texture and portrait projector tool. | `4fc13645` |
| 2026-12-07 | P3.2 fix | Fixed multi-layer bone heat using per-component BVH 3-axis enclosure and front-face occlusion so solidified clothing never suffers inner-body occlusion. | `ef4ff53a` |
| 2026-12-07 | P3.1 GPU | Added hardware GPU Dual Quaternion Skinning (`DrawKind::SkinnedMesh`, `World::skins`, `skin_dqs.glsl`) and unified the editor viewer onto the real game render path (~760 FPS on RTX 4070, clean Vulkan validation). | `c6f352de` |
| 2026-12-07 | P5.1–P5.3 | Rebuilt USMC soldier with quad head/hands, 72.9% hero-weighted UV atlas, match-by-part 2048x2048 PBR maps, clean bone-heat rig, and live RTX 4070 visual proof. | Phase 5 |
| 2026-12-08 | Mirrored sculpt undo | A stroke under a group lock, a mirrored group, a live mirror or `within`, and `select`, `select_mode`, `selection_save`, `selection_load`, keep delta undo steps; the live mirror keeps its image ids and clips strokes at the plane; `multires_add` runs under a live mirror. `genos-mesh-scale` at 4.9M faces: 200 mirrored strokes mean 0.088 s, max 0.49 s, 50 exact undos, peak 6.62 GiB (before: the first mirrored stroke passed the 16 GiB cap); select 3.2 s, 6.48 GiB (before 10.9 s, 9.80 GiB). | this PR |
| 2026-12-08 | Sculpt scale | High-detail master: `max_faces` setting (10M default), stroke undo keeps only the moved vertices, a trusted brush index, and a streamed `.gmesh` save. `genos-mesh-scale` at 5.0M faces: 200 strokes mean 0.065 s, max 0.45 s (before: 4 to 8 s each and an OOM at the third stroke under a 16 GiB cap), 50 exact undos, save 1.5 s, peak 6.48 GiB. Numbers in `docs/systems/mesh-kernel.md`. | this PR |
