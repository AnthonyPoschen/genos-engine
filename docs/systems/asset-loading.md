# Asset loading (design)

Status: design. Decision: [ADR 0020](../adr/0020-asset-pipeline-import-cook-stream.md). Detailed step list and support matrix: [asset plan](assets/plan.md). This file is the system-level contract that ties that plan to the [job system](job-system.md), the [scene ECS](ecs-scene.md), [geometry LOD](geometry-lod.md), and [ADR 0019](../adr/0019-agent-operable.md). Where this file and the plan disagree on a name, the plan wins and this file changes in the same commit.

## 1. Goal

A game loads glTF 2.0 models (`.gltf`, `.glb`) with PBR metallic-roughness materials, normal maps, occlusion, emissive (with `KHR_materials_emissive_strength`), and places them in the scene without a frame hitch. The same model loads byte-identically on a client, on a headless server (collision subset only), and in a test. Every step is driven and checked through text: data files, the CLI, MCP, and metrics. There is no editor GUI.

## 2. Where it sits today (master)

| Piece | State | Where |
|---|---|---|
| glTF 2.0 parse: meshes, `TEXCOORD_0..7`, tangents, node matrices, images | done | `crates/load/src/gltf.rs`, `examples/gltf_info.rs` |
| PNG / JPEG decode, mips | done | `png.rs`, `jpeg.rs`, `mips.rs` |
| `PbrMaterial` and one shade (ADR 0014) | done (#71) | `crates/load/src/shade.rs` |
| Texture page streaming under `VK_EXT_memory_budget` | done (#77) | `crates/load/src/stream.rs`, `pages.rs`, `vram.rs`; tests `crates/render/tests/material_stream.rs` |
| SDF + six cards `.gbake` | done | `crates/bake` |
| Scene-file read off the frame thread | done | `run_pumped`, thread `genos-scene-load` |
| Import document, cook to engine format, package, mesh streaming | cook writes `.gcook`, `.gtex`, `.gskin`; package and streaming still this design | `crates/cook`, `crates/load` |
| Agent source directory (`gsrc`) | prototype, proposed ([ADR 0044](../adr/0044-agent-source-assets.md)) | `crates/source` parses and writes the directory and builds an `ImportDoc`. `genos-cook --source` cooks that directory. |
| Placing a glTF node tree as scene objects | missing | this design, §6 |

### Native mesh loading in the scene runner

The GPU mesh viewer and games using `genos_scene_program::native_mesh` (feature `mesh`) share native file parsing, slot and clothing resolution, triangulation, skinning selection and PBR assembly. The viewer adds its own camera, diagnostic channels and optional authoring checks. Run the same native asset as a scene with `genos-mesh --scene mesh --mesh-workspace assets/source/soldier/dressed_cage.gmesh`.

- Construct a `NativeScene` around the destination render world. Call `preload(path)` on a scene-loading worker before the first frame that needs the model. This synchronous call reads source and sidecar files and assembles materials for the default outfit. Repeating it with the same path in that world is a cache hit.
- Call `spawn(path, transform)` to add a scene model and its draws. A missing preload returns an error immediately. Each instance gets independent bounds, transform and, where applicable, a skin palette. Materials stay in the world's atlases. Draws still copy vertex arrays. A mesh with pose correctives uses the same CPU geometry as the viewer at rest. The game supplies animation updates.
- Borrow `world()` for rendering or transfer ownership with `into_world()`. Discard the scene to release the prefab cache and reload changes. GPU upload and first presentation are separate costs. Existing glTF `scene.spawn` and editable, revision-tracked `mesh_doc_place` keep their own formats and lifetimes.

For a rigid prop, use `StaticMesh::load` and `attach`. Call
`StaticInstance::set_transform` to move the entire prop, including parts
with bone weights. Remove instances in reverse order to release their
draws, palettes and materials.

For a temporary actor in an existing world, run `AnimatedMesh::load(path)`
on a worker or use `AnimatedMesh::load_wearing(path, &choices)` to override
slot defaults for just that instance. Map each slot name to an option
name in a `BTreeMap<String, String>`. Use `none` to clear an optional
slot. The loader validates each choice before binding the selected clip
sets, curves and sockets. [Slot hides and shapes](slot-hides-and-shapes.md)
apply to the uploaded rest mesh, including options with empty `parts`.
Call `attach(world)` once on the host. Set parameters on
`animator_mut()` and pass elapsed seconds, the world transform and
visibility to `update`. The instance ticks its own animation graph using
the same rig, limits, sockets and clip curves as the viewer. Call
`remove(world)` in reverse attachment order to release the draws,
palette and added atlas rows. Adding permanent world objects above a
temporary actor prevents its storage from being reclaimed until unload.

Post-skin bone corrections share a palette slot across the triangle
corners of each affected vertex. This keeps vertices resident through
playback. Bones and corrected vertices together must fit 65,536 entries.
Run `cargo test -p genos-scene-program --features mesh corrected_skin`
to compare bend and release against the CPU result and exercise the limit.


For a scene capture, check for `loaded mesh` before the shot in `logs/run.log`. The `--frames` counter includes frames presented while the scene worker runs. A two-frame test can show an empty stage even when loading works.

Run these with the LFS assets present in separate release processes. The viewer probe compares the default outfit's geometry and atlas keys with a spawned instance. The game probe measures first preload and 11 resident CPU spawns. The ordinary test suite also removes a source after preload and spawns twice.

```sh
cargo test --release -p genos-editor --lib native_viewer_load -- --ignored --nocapture
cargo test --release -p genos-editor --lib native_game_load -- --ignored --nocapture
```

## 3. Pipeline: import → cook → runtime load

Three stages, each a pure function of its inputs plus a settings header, so each output has one content hash.

1. **Import** (`genos-asset import file.glb`). Runs the existing decoders. Writes the import document `.gimport`: the source bytes' SHA-256, the runtime projection (meshes, `PbrMaterial`, node tree, images still encoded), and a support note per dropped feature (e.g. `KHR_materials_transmission dropped`, `skin kept-not-used`). Required extensions the engine cannot honour fail the import with a `LoadError` that names them. Never on the frame thread.
2. **Cook** (`genos-asset cook`). Offline, deterministic, multithreaded on the job system's Slack pool or as a standalone CLI. Reads `.gimport`, writes `.gcook`:
   - vertex streams quantised (position f32 or snorm16 in bounds, normal oct16, tangent oct16 + sign, UV half or unorm16), indices `u16` when ≤ 65 535 vertices;
   - mesh LOD chain (geometry-LOD hook, §8) and later meshlets;
   - textures as KTX2 BC7 (desktop) / ASTC 4×4, normal maps RGBA8 (ADR 0014 §4), full mip chain, pages aligned to the #77 streamer;
   - the `.gbake` SDF and cards via `crates/bake`;
   - collision subset (hull or triangle mesh) for the server profile;
   - a header with cook version and every cook setting; the cook hash is SHA-256 over source hash + header.
3. **Runtime load** (`AssetServer` in `genos-load`). Opens a package (`.gpak`: manifest + aligned blobs, memory-mapped) or loose `.gcook` files. Resolves an `AssetId` (cook hash) to a handle at once; bytes arrive later. Uploads go through the transfer queue path #77 already uses. No transcode, no simplify, no tangent generation at runtime. Opt-in `--cooked DIR` (`RenderSettings::cooked_dir`, mirror `GENOS_COOKED`) loads `.gcook` geometry and `.gtex` BC7/BC5 into the #77 atlases (ADR 0035). Unset, the glTF and PNG path is unchanged. A manifest line with `mat=` loads through `load_covered`: geometry, materials, image sizes, block images and one stored shade per primitive, with no glTF decode. The draw is not wired to that shade yet; ADR 0035 decision 6 still reads factors from the glTF on `--cooked`. A line without `mat=` keeps that path. A bad `.gcook`, `.gtex`, or `.gmat` hash logs `assets fallback` and, when the source file is present, loads that asset from source. A bad `.gskin` (missing file, bad magic, or trailer) logs `assets fallback` and keeps the rigid `.gcook` mesh. `Package::verify` checks `skin=` and `mat=` when the line has them.

- Replicated state: none. A cooked package, including `.gmat`, is a local file. The wire still names `AssetId` and subset hashes; it does not carry the atlas or the material record.
- Authority: the machine that has the file. No server authority over the cook directory.
- Prediction / rollback: none. The load is not a predicted simulation step.
- Determinism: the same package bytes decode to the same meshes, instances, materials, shades and block rects on every machine.
- Headless server: geometry and materials may load from the package. Textures are not uploaded. A missing BC feature falls back to source geometry and source images. A `mat=` line still returns the stored shade from `load_covered`.

### Source directory (proposed)

[ADR 0044](../adr/0044-agent-source-assets.md). `genos-source` reads and writes a directory an agent can diff. `genos-source check DIR` prints one summary line or the reason the directory was refused. `genos-source rewrite DIR` writes the canonical files back into `DIR`. `genos-source import FILE DIR` writes a glTF, GLB, or OBJ file into that directory. `genos-cook --source DIR` cooks it: `.gcook`, `.gtex`, and `.gskin` when the asset has a rig. The manifest is the source of record. There is no environment variable. `GMT1` stays a cook output.

- Replicated state: none. The directory is a local file.
- Authority: the machine that has the directory.
- Prediction / rollback: none.
- Determinism: the same bytes decode to the same asset, and encoding that asset repeats the bytes.
- Headless server: the directory can be read with no GPU. This crate does not upload textures.

Dev loop: a `.glb` passed straight to the runtime is imported and cooked on demand into `~/.cache/genos/cook/` (or `--cook-cache`), keyed by hash, then loaded the same way. Shipping uses `Prebuilt` packages only. Hot reload: a changed source hash recooks and swaps the handle's generation; it emits ADR 0013 change records (material edit ≠ geometry rebuild).

## 4. Async streaming

States per asset: `Requested → Reading → Decoding → Uploading → Resident`, plus `Failed(reason)` and `Evicted`. A handle is drawable from the moment it exists:

- Missing geometry draws nothing in the main view and keeps its bounds for culling; an optional placeholder box draws in `view residency` only. Coarsest LOD loads first, finer LODs on demand.
- Missing texture mips read the next coarser resident mip, or the factor colour (ADR 0014 §4). Never black, never a half-written page.
- Priority: screen importance (projected size), then distance; scripted `asset.preload` requests outrank both.
- A new atlas starts with the first frame's upload estimate and keeps measured disk and decode rates. Fence times from the old images include the previous draw’s latency. Reusing a one-byte rate after slow frames left newly attached actors and their surroundings at coarse mips. Check with `cargo test -p genos-load a_replacement_atlas` and compare the yard immediately after Play with the settled view.
- Budget: the single device-local budget from `vram.rs` (`heapBudget` minus other allocations minus `max(5%, 256 MB)` headroom). Geometry and textures share it; geometry takes at most `geometry_share` of it.
- Per-frame caps: `upload_mb_per_frame` and `decode_ms_per_frame`, so a load never stalls the frame. A page or LOD flips visible only after its transfer submit's fence.

## 5. Job-system hook

Maps onto the four classes in [job-system §9](job-system.md):

| Work | Class | Notes |
|---|---|---|
| File read (mmap / `pread`) | Pumped thread `genos-asset-io` | Like `genos-scene-load`; one thread, bounded queue, no blocking in a frame scope |
| Decode, decompress, CPU-side validation | Slack | One task per blob; result goes to a lock-free completion queue |
| Choose what to request/evict this frame | Must (small) | Pure function of camera + resident set + budget; index-ordered, so replays match |
| Record the upload copies | Soon | Bounded by `upload_mb_per_frame`; leftover moves to next frame, `jobs.deferred` counts it |
| Import / cook (CLI or dev on-demand) | Slack, or workers of the CLI process | Reduction in input index order so the cook output is identical for any worker count |

Determinism rule: what is resident never changes gameplay. The server loads only the collision subset and loads it synchronously at session start, so job timing cannot change a server hash.

## 6. ECS scene binding

From [ecs-scene §5–7](ecs-scene.md):

- A model is a prefab. `asset.spawn("models/helmet.glb", pos)` (Rhai and MCP) creates one scene object per glTF node with a mesh, linked by `Parent` handles in node order, root first. The root gets `PrefabSource { asset: AssetId, path }`; children get it plus their glTF node index for overrides.
- Components: `MeshRef(AssetId, mesh index)`, `MaterialRef(AssetId, material index)` (overridable per instance), local TRS from the node (non-uniform scale lands here, which ecs-scene §7 left room for), `Bounds` from the cook header so culling works before bytes arrive.
- `.scene` stores the `AssetId` and the path, never the bytes; a reload with the same cook hash gives the same handles. A changed hash keeps handles and bumps the asset generation.
- Residency is not a component the server sees. The client keeps it in a side table keyed by handle.
- Skins and animation channels are kept by import, bound later by the [animation design](animation.md).

## 7. Formats and settings

`settings.assets` (`EngineSettings` text form, MCP `get_asset_settings` / `set_asset_settings`, CLI `--assets-*`, env `GENOS_ASSETS_*` only when the flag is absent):

| Key | Low (GTX 1060, 4 GB floor) | High | Meaning |
|---|---|---|---|
| `texture_quality` | Low (−3 mips) | Ultra | Existing ADR 0014 cap |
| `geometry_share` | 0.35 | 0.5 | Max share of the VRAM budget for vertex/index/cluster data |
| `upload_mb_per_frame` | 8 | 32 | Transfer cap |
| `decode_ms_per_frame` | 2.0 | 4.0 | Slack decode wall cap |
| `lod_bias` | +1 | 0 | Passed to geometry LOD |
| `cook_on_demand` | on in dev, off in ship | | |

**VRAM floor.** The engine must run with 4 GB device-local memory. With the Low preset at 1080p, the target is: render targets + GI + other fixed allocations ≤ 1.5 GB, leaving ≥ 2 GB budget for assets after headroom. The Sponza + 20 DamagedHelmet test scene must be fully resident at Low under a forced 4 GB budget (`--vram-budget-mb 4096`) with `materials refused=0`, and must degrade (coarser mips/LODs, no failures) under a forced 2 GB budget.

## 8. Geometry LOD bake hook

The cook is the only place [geometry-lod Stage 1](geometry-lod.md) simplification runs: 4 levels, `meshopt_simplify` targets 50/25/12.5 %, the object-space error stored per level in `.gcook`. Stage 2 adds meshlets and the cluster DAG to the same file, in a new section, without changing Stage 1 bytes. meshoptimizer is a cook-only dependency (never linked into the renderer, ADR 0007 as read by the asset plan). The runtime streams LOD levels coarsest-first as separate blobs; the coarsest level of every placed mesh is pinned resident.

## 9. Agent control and verification

Per ADR 0019.

- **CLI.** `genos-asset import|cook|pack|info|verify <file>`. `info` prints a stable text summary (meshes, prims, tris per LOD, materials, textures with format and mips, support notes, hashes). `verify` recooks and compares hashes.
- **MCP.** `asset.load {path}`, `asset.spawn {path, transform}`, `asset.unload {id}`, `asset.preload {ids}`, `asset.list` (state, bytes resident, LOD, mip per asset), `asset.info {id}`, `get/set_asset_settings`, `view residency|lod|mip|material_channel`.
- **Rhai.** `asset_spawn`, `asset_preload`, `await_resident(id, timeout_s)` for scripted tests.
- **Per-frame metrics** (one compact line, like `materials …`): `assets requested=N resident=N failed=N load_ms_p50=… load_ms_p99=… decode_ms=… upload_mb=… vram_tex_mb=… vram_geo_mb=… budget_mb=… evictions=N holes=N`. `load_ms` is request-to-resident wall time. Frame time impact is read from the existing `jobs.*` and frame stats.
- **Deterministic test scenes** in `debug/scenes/assets/`: `helmet.rhai` (one DamagedHelmet, fixed camera), `samples_grid.rhai` (§10 set on a grid), `sponza_helmets.rhai` (Sponza + 20 helmets, scripted camera path), `pressure.rhai` (the same with a forced budget). `debug/assets` binary on the shared [debugging](debugging.md) scaffold, `--check` headless, output `./genos-debug/assets/`.

## 10. Harness-first plan

Built before the feature, each step lands with its gate red first.

**Test assets** (Khronos glTF-Sample-Assets, fetched by a script like `cargo run -q -p genos-tools --bin fetch-sponza -- --out assets/built/sponza`, pinned by commit and SHA-256, never committed as binaries): Box, BoxTextured, BoxTexturedNonPowerOfTwo, DamagedHelmet, MetalRoughSpheres, NormalTangentTest, NormalTangentMirrorTest, TextureCoordinateTest, TextureSettingsTest, EmissiveStrengthTest, AlphaBlendModeTest, OrientationTest, CesiumMilkTruck (hierarchy), Sponza (scale), plus malformed fixtures (truncated `.glb`, bad accessor bounds, LFS pointer, unknown required extension).

**Gates.**

| Gate | Check | Planted bug it must catch |
|---|---|---|
| A1 import | `info` text golden for every sample; malformed fixtures return the named `LoadError` | drop tangents silently; accept unknown required extension |
| A2 cook determinism | cook twice, 1 and N workers → identical SHA-256 | unordered reduction |
| A3 round trip | decoded `.gcook` vertices within quantisation error of the source; index sets equal | oct-encode sign flip on tangent `w` |
| A4 LOD | tris per level within 10 % of 50/25/12.5 %; stored error monotonic | error stored in screen space |
| A5 picture | lavapipe screenshot vs reference with the CPU path tracer (`genos-gpuref`) on DamagedHelmet, MetalRoughSpheres, NormalTangentTest; channel views via `view material_channel` | normal map Y flipped; emissive not sRGB-decoded |
| A6 async | `sponza_helmets` scripted path: no frame > 1.5× median during loads; no hole frame; `failed=0` | upload on frame thread; flip before fence |
| A7 budget | forced 4 GB → all resident at Low; forced 2 GB → degrades with `refused` only on the lowest-importance items | geometry ignores `geometry_share` |
| A8 ECS | spawn → save `.scene` → reload → same handles, parents, transforms; CesiumMilkTruck wheel parents correct | renumber on reload |
| A9 server | headless profile loads only the collision subset; no Vulkan; hash matches client's subset hash | server pulling textures |
| A10 timing (4070, morning window) | Low preset: `load_ms_p99`, frame-time spike, VRAM; numbers recorded in the PR | — |

**Steps** (each one PR, harness first): S1 `info` + fixtures + A1 → S2 `.gimport` → S3 cook vertices/indices + A2/A3 → S4 KTX2 BC7/ASTC textures through the #77 streamer → S5 LOD chain + A4 (unblocks geometry-lod Stage 1) → S6 `AssetServer` async states + A6/A7 → S7 ECS spawn + A8 → S8 package `.gpak` + server profile A9 → S9 hot reload → S10 4070 timings A10.

## 11. Failure modes and probes

| Failure | Probe |
|---|---|
| Animated actor ignores a slot or keeps the wrong rest shape | `cargo test -p genos-scene-program --features mesh --test project_mesh load_wearing` checks the uploaded vertices, selected socket, linked clip errors and invalid choices. |
| Hitch during load | A6, `assets decode_ms`, `jobs.over_budget` |
| Only sky and lamp icons remain in Sponza when the editor copies back a scene | `cargo test -p genos-scene-program an_editor_light_edit_keeps_the_imported_draws` checks that a light edit retains the mesh and reference surface. Check the picture with `genos-editor --scene sponza --headless --frames 40`. `LiveScene::replace_scene` preserves the imported world while the fixed draw layout stays the same. |
| Black or wrong material | A5, `view material_channel` |
| Asset never arrives | `asset.list` state + `failed=` reason |
| VRAM over budget / OOM | `materials refused`, `assets evictions`, the #77 OOM retry |
| Nondeterministic cook | A2, `genos-asset verify` |
| Bad source directory (header, hash, path, id, non-finite number) | `genos-source check DIR` |
| Bad `.gmat` (hash, version, trailer, shade count, image size) | `genos-cook --verify`, `load_covered`'s error, `assets fallback` from `load_covered_or_source` |

## 12. Deviations flagged

- glTF `BLEND` alpha: kept as cutoff 0.5 until the transparent pass (ADR 0014).
- Missing tangents: generated at cook with MikkTSpace, not at runtime (ADR 0014).
- `KHR_texture_basisu`, `KHR_draco_mesh_compression`, `EXT_meshopt_compression`: not loaded in the first cut; import reports them.
- Placeholder geometry is only drawn in `view residency`; the main view shows nothing until the coarsest LOD is resident (it is pinned, so this is the first load only).

## 13. Decisions for Anthony

1. Package format `.gpak` (mmap manifest + blobs) instead of zip — OK?
2. Low-preset `geometry_share` 0.35 of the asset budget — OK?
3. Dev on-demand cook from raw `.glb` — keep on in dev builds?

## References

- Khronos glTF 2.0 specification. <https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html>
- Khronos glTF-Sample-Assets. <https://github.com/KhronosGroup/glTF-Sample-Assets>
- KTX 2.0 specification. <https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html>
- meshoptimizer. <https://github.com/zeux/meshoptimizer>
- [Asset plan](assets/plan.md), [ADR 0014](../adr/0014-pbr-materials.md), [ADR 0019](../adr/0019-agent-operable.md)
