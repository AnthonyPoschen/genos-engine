# 0044: An agent edits a text source asset, and the cook reads that directory

Status: **Proposed** (1 Dec 2026). Anthony Poschen reviews this before it is accepted. This file does not accept itself.

`genos-source` parses and writes the directory. `genos-cook --source DIR` cooks that directory to `.gcook`, `.gtex`, and `.gskin`. The crate does not write `GMT1` and does not register MCP commands. The living notes are [asset loading](../systems/asset-loading.md) and [mesh workbench](../systems/mesh-workbench.md). Words stay in `CONTEXT.md`. An animation clip in this file is a skin clip. It is not the PCM clip named Clip there.

## Context

An agent needs to read and change a mesh's desired end state: geometry, a rig, skin weights, animation clips, and a PBR material on every asset. The change has to be a git diff a person can review. The running editor should later show the entities and apply the same edits. The cook and the runtime stay on the formats they already have.

[ADR 0020](0020-asset-pipeline-import-cook-stream.md) is import, then cook, then stream. The cook reads a `genos_load::ImportDoc` (`cook` in `crates/cook`). That document holds the decoded scene: meshes, `PbrMaterial`, images, skins, clips, instances, notes, and the raw JSON of a feature the loader kept but does not draw. The cook writes `.gcook` (`GCK1`) and the sibling `.gtex` (`GTX1`) and `.gskin` (`GSK1`, [ADR 0038](0038-animation-adopts-design-and-fills-gaps.md)). `GCK1` stores geometry. It does not store joints. A material record `GMT1` is drafted on [PR #178](https://github.com/AnthonyPoschen/genos-engine/pull/178) and is not on `master`. It stores factors, texture slots, and one shade mean per primitive. The mean is a cook output. This proposal does not write `.gmat` and does not reuse that extension for source text.

[ADR 0014](0014-pbr-materials.md) is metallic-roughness: base colour, metallic, roughness, a metallic-roughness texture (G roughness, B metallic), normal, occlusion, emissive, and `KHR_materials_emissive_strength`.

[ADR 0042](0042-mesh-workbench-is-linked-into-the-editor.md) pins mesh-workbench (`gpt-mesh`, revision `c88a38fb`) as a dependency of `genos-meshbench` only. The editor binary is the only one that links it. A finished mesh still enters a game as a GLB through import, cook, and load. The linked crate reads workspace versions 1 through 8.

[atk-mesh](https://github.com/NathanChambers/atk-mesh) is Nathan Chambers' standalone successor of that workbench, read here at `f14dc97` (29 Nov 2026, "Guide reconstruction choices and early shape review"). The package is `atk-mesh` 0.1.0, edition 2024. Its `repository` field still says `https://github.com/NathanChambers/mesh-workbench`. Dependencies include `serde`, `serde_json` (`float_roundtrip`), `png`, `ufbx`, `manifold-rust` 0.19.6, `flate2`, `rstar`, and `uvunwrap`. Binaries are `atk-mesh` (a localhost viewer, optional `--lan`) and `atk-mesh-cli` (JSON commands, or `--mcp`). The README says the command API and the workspace format may change. A workspace is a directory: `project.json` (document version 2 through 9, from `Document::project_version`), `workflow.json`, and `sessions/`. Geometry is JSON maps of vertices and n-gon faces. Textures are inline `rgba_base64`. Paint maps are `base_color`, `normal`, `roughness`, `metallic`, and `specular`. There is no packed ORM slot and no emissive map in that stack. A rig is bones with a parent name, a position, an optional tail, and a rotation limit in degrees. Influences are unlimited (`BTreeMap<u64, Vec<Influence>>`). A clip is tracks of euler degrees and a translation, with step, linear, or cubic interpolation. There is no inverse bind and no scale key. Agents drive it with `help`, `workflow_status`, `query_mesh`, and revision guards. The tool list in `src/mcp_tools.json` is 188 tools. The viewer is read-only WebGL.

No file on `master` names `atk-mesh`. The trial in this repository is the pinned `gpt-mesh` revision above. `deny.toml` allows that one git URL.

## Decision

1. The git source of an editable asset is a directory this repository owns. The manifest is `asset.gsrc`. Sidecars are one text file per mesh, material, rig, and animation clip. Large buffers are files named by stable ids, and every file's SHA-256 is on the manifest line that names it. Adopting `project.json` as that source is rejected. Wrapping atk-mesh so agents edit its commands while git stores its document is rejected.
2. mesh-workbench stays the modeler, on the pin ADR 0042 already sets. A later bridge may export a workspace into this directory. This change does not move the pin and does not add a git dependency.
3. `genos-cook --source DIR` reads the directory. The manifest bytes are the source of record: `asset_id` is their SHA-256, and every sidecar is an external. `to_import` is the `ImportDoc` that cook uses. A glTF cook of the same scene matches the mesh, texture, and skin payloads. The file headers differ because they name the source of record. A factor slot is an explicit default and is not an image, so it does not change the bake key or `.gtex`. Mips, residency, and a `GMT1` mean are cook outputs and are not stored.
4. The prototype crate is `genos-source`. It depends on `genos-load` only. `genos-cook` depends on it for `--source`. `genos-source check DIR` prints one summary line or the reason the directory was refused. `genos-source rewrite DIR` writes the canonical bytes back. `genos-source import FILE DIR [--material FILE]` writes a glTF, GLB, or OBJ file into a new directory. `--material` is the text material for an OBJ file. There is no environment variable. MCP names below are the map for a later command. This change does not register them.
5. A `gsrc` directory does not live under `assets/source/`. That tree is the untouched archive ([art assets](../engine/assets.md)). Text sidecars are not Git LFS. Content-addressed blobs can be a later LFS rule if a tree of them lands in git.

## What was rejected

**Adopting atk-mesh as the source of truth.** `project.json` is one JSON document. Textures are base64. Selection, workflow, paint layers, and construction history sit in the same file as the mesh a reviewer wants to diff. The document version is already 9, and the README says the format may change. The crate is edition 2024 and pulls `serde`, `manifold-rust`, and `ufbx`, plus its own HTTP server. Putting that crate on the cook or the loader path breaks ADR 0042 (only `genos-meshbench` names `gpt-mesh`) and ADR 0007 (a helper that owns a server and a viewer is not a decoder). The rig is not glTF: euler degrees, no inverse bind, no scale keys, unlimited influences, cubic tracks. The materials are not albedo, normal, ORM, and emissive. There is no round trip to `GCK1`, `GSK1`, `GTX1`, or `GMT1`.

**Wrapping it.** A wrapper would still store the git-hostile document, and the agent would edit atk-mesh commands rather than the files under review. The cook would still need a second conversion into `ImportDoc`. The wrapper would also track a format its own author says may change, one version past the pin this repository already loads.

**glTF or `GCK1` as the editable source.** A glTF buffer is binary, and the accessor JSON is a poor diff of one vertex. `GCK1` is quantised cooked geometry. ADR 0035 and PR #178 already refused putting material factors into that file. `GMT1` is the cooked sibling for factors. It is not the authoring file.

## Layout

Ids match `^[a-z][a-z0-9_-]{0,31}$`. The writer sorts meshes, materials, textures, rigs, and clips by the trailing integer, then by the id. Instances, primitives, joints, and keys stay in authored order. Every line ends in one newline. Strings are quoted. Floats are the shortest decimal that parses back to the same `f32` bits on this toolchain, or `bits:` plus eight lowercase hex digits. `+0` is `0`. `-0` is `-0`. A re-encode of a document the reader accepted is byte-identical on that toolchain. It is not a golden string checked across rustc versions.

```text
gsrc 1
name "asset"
buffer buffers/m0_p0.bin <sha256>
mesh m0 meshes/m0.mesh <sha256>
weights m0 weights/m0.gwgt <sha256>
material mat0 materials/mat0.pbr <sha256>
texture tex0 <width> <height> textures/tex0.rgba <sha256>
rig r0 rigs/r0.rig <sha256>
clip c0 clips/c0.clip <sha256>
kept "<gltf path>" kept/k0.json <sha256>
instance m0 rig r0 node "knee"
transform <16 floats, column-major>
note used "<path>" "<feature>"
note loaded-unsupported "<path>" "<feature>"
skin-note "<text>"
```

A directory written before 8 Dec 2026 names `.gmesh`, `.gbuf`, `.gpbr`, `.grig` and `.gclip` files. The reader takes each path from the manifest and does not check the extension, so such a directory still reads, and `genos-source rewrite` writes the current names. The first line of each text file (`gmesh 1`, `gpbr 1`, and the others) is its format tag and does not change.

A path is relative, uses `/`, and has no empty, `.`, or `..` component. The hash is lowercase SHA-256 of the file bytes (`genos_load::sha256`). The filename is the id, so a one-texel edit changes the file in place and the hash on its manifest line. Two identical textures are two files. The manifest lists a buffer before the mesh that names it, and a weights file after that mesh.

`meshes/<id>.mesh` is `gmesh 1`, an optional `name`, then one or more primitives. A primitive is `primitive <id>`, `material <id>` or `material none`, then either `buffer <path>` or `attrs` plus `v` and `tri` lines. `attrs` starts with `position` and may add `normal`, `uv0` through `uv7`, and `tangent`. An empty UV set is a gap and is omitted from `attrs`. The reader puts the gap back. A primitive with more than 4096 vertices (`TEXT_VERTEX_MAX`) is a `GBUF` blob at `buffers/<mesh>_<primitive>.bin` instead of `v` lines. The blob is little-endian: magic `GBUF`, version 1, flags (normal, tangent, skin), a UV bit mask, vertex count, index count, then the vertices and `u32` indices. Skin in that blob is four `u16` joints and four `f32` weights per vertex.

Skin weights for a text primitive go to `weights/<mesh>.gwgt` (`gwgt 1`, then `primitive` and `v <index> <j0 j1 j2 j3> <w0 w1 w2 w3>`). A blob primitive keeps its skin inside the blob and is absent from the weights file. Mixing a weights file onto a primitive that already has joints is refused.

`materials/<id>.pbr` is `gpbr 1`, optional `name`, then `albedo` (four floats), `metallic`, `roughness`, `emissive` (three), `emissive_strength`, `alpha opaque|blend|mask <cutoff>`, `double_sided true|false`, and slots. A slot is `slot <kind> <texture id> <set> <scale>`, or `slot <kind> factor` when that map is the explicit default and has no image. The writer adds a factor slot for any missing base colour, normal, ORM (or the split maps), and emissive. A following `sampler` line is written only when the sampler is not the glTF default (wrap 10497, filters 0). The texture id `factor` is reserved. The material id `none` is refused, because `material none` means no material.

`rigs/<id>.rig` is one joint per index: `joint <index> "<name>" <parent> <node>`, then `t`, `r` (quaternion x, y, z, w), `s`, `bind` (inverse bind, 16 floats), and `ancestor` (16 floats). `parent` is an index in the same rig, or −1. Notes follow the joints.

`clips/<id>.clip` names its rig, a duration, and the glTF animation index. A channel is `channel <joint> translation|rotation|scale linear|step` and `k <time> <values>`. Cubic-spline keys are not stored. The loader already notes them and drops them.

`textures/<id>.rgba` is raw RGBA8, row-major, top to bottom. Width and height are on the manifest, and the byte length is `width * height * 4`.

## Materials

| Source slot | Cook slot on the way back |
|---|---|
| `albedo` | `base_color_texture` |
| `normal` | `normal_texture` |
| `orm` | `metallic_roughness_texture` and `occlusion_texture`, both scale 1 |
| `metallic_roughness` | `metallic_roughness_texture` |
| `occlusion` | `occlusion_texture` |
| `emissive` | `emissive_texture` |

`orm` is written only when the metallic-roughness slot and the occlusion slot share an image, a texcoord set, a sampler, and both scales are 1.0. Otherwise the two slots stay split, so an occlusion strength other than 1 is kept. An `orm` slot with a scale other than 1.0 is refused. A material has at most one slot of each kind, and it does not have `orm` together with either split slot.

## Round trip

`from_scene` assigns `m0`, `p0`, `mat0`, `tex0`, `r0`, `c0` from file order. Names are stored beside the ids. UV sets come from `texcoord_sets` when any set is present, otherwise from `TEXCOORD_0`. `from_import` keeps the import notes and the dropped JSON. `from_triangles` reads an OBJ mesh: one primitive per `usemtl` name and attribute combination, in first-seen order, corners unwelded. With no flat colour the albedo is white, metallic is 0, and roughness is 1, because an OBJ file has no metalness and a metallic factor of 1 would shade black under Lambert. A texture file name on that flat material becomes a `loaded-unsupported` note. There are no pixels to store, so it is not a slot.

`to_scene` restores glTF slots, including expanding `orm`. It leaves mips empty. The instance matrix is the world matrix the importer already baked. Parent nodes are not stored again. `to_import` is what `genos_cook::cook` takes. A texel change changes the manifest hash, so `asset_id` changes.

The tests cover the cube glTF fixture, an OBJ with two materials, a skinned primitive with a linear translation clip and a step rotation clip, albedo, normal, ORM, and emissive plus a split occlusion of strength 0.8, a 4097-vertex primitive that becomes `buffers/m0_p0.bin`, a flipped blob byte that fails the hash check, `Edit::SetPosition` on one vertex, and `genos-source check` / `rewrite`. Re-encoding the bytes the reader accepted matches.

## Edits

Today's `mesh_command` stays on the mesh-workbench session (ADR 0042). These are the source-asset operations a later command writes once a scene opens a `gsrc` directory. `apply_edit` clones, changes one field, validates, and leaves the asset untouched on failure.

| MCP name, not registered yet | Operation |
|---|---|
| `asset_summary` | `SourceAsset::summary` |
| `asset_set_position` | `Edit::SetPosition` |
| `asset_set_factors` | `Edit::SetFactors` |
| `asset_set_slot` | `Edit::SetSlot` (`None` is the factor slot) |
| `asset_set_weights` | `Edit::SetWeights` (four influences) |
| `asset_set_joint` | `Edit::SetJointRest` (translation, rotation, scale) |
| `asset_set_key` | `Edit::SetKey` |
| `asset_check` | `read_dir` |

`SetJointRest` does not recompute the inverse bind or the ancestor matrix. Those stay as stored. `genos-source check` is the probe until the MCP names exist.

## Failure modes

| Failure | What `genos-source check` prints |
|---|---|
| Bad header or version | `gsrc header` |
| Hash mismatch | `hash <path>` |
| Path that leaves the directory | `path <text>` |
| Unknown id, bad length, non-finite number, `orm` mixed with a split map, material id `none` | the reason string |
| Weights applied twice, or onto a blob that already has joints | `weights already set` |

`TEXT_VERTEX_MAX` is a format constant, not a live setting.

## Networking

- Replicated state: none. The directory is a local file.
- Authority: the machine that has the directory.
- Prediction / rollback: none.
- Determinism: the same bytes decode to the same asset, and encoding that asset repeats the bytes.
- Headless server: the directory can be read with no GPU. This crate does not upload textures.

## Departures

- ORM is a source spelling. The cook input expands it back into the two glTF slots. ADR 0014 does not gain an ORM texture.
- OBJ materials get metallic 0 and roughness 1. The text material's colour becomes albedo. Its texture file name is a note, not a slot.
- Decoded images are raw RGBA sidecars, not the original PNG bytes.
- The instance stores the baked world matrix. The glTF node hierarchy above that mesh is not a second tree.
- Cubic-spline animation, morph targets, and a fifth skin weight stay on the loader's notes. This format does not invent a place for them.
- `SetJointRest` does not rebuild the inverse bind.
- Byte-stability is per toolchain, via the shortest decimal that round-trips, not a decimal frozen across rustc versions.
