# Asset references

Status: built ([ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md), proposed). The index, the checks, the CLI, the MCP commands, the Inspector rows, the mesh document's references and slot options, and action resolution are in. The production characters and their skeleton, clip sets and recipes are being rebuilt from a clean slate; the test fixtures in `assets/test/` exercise every reference kind (a mesh document with a skeleton, an animator, clip sets, slot options with clip sets, and recipe references).

## Goal

An agent or a person can see, for each asset, the assets it uses and the assets that use it. A mesh shows its textures, its skeleton, and its clip sets. A texture shows each mesh that uses it. Meshes share skeletons and skin clips, and a mesh can add its own skin clips.

## Intent

- A reference is a path plus an asset key. The path is primary. The key finds the file after a move.
- Every asset's key is on its line in `asset-registry.jsonl` at the project root, with its content hash, size, and created and updated times. No file beside an asset holds a key. A document this engine writes also holds its own key.
- A file the registry cannot match is flagged with what the registry last knew, for an agent to trace in git history or a person to name. Nothing guesses.
- `AssetId` (the content hash) stays the cook, cache, and network id. A reference never names it.
- Each asset kind declares its references in one function (`crates/assets/src/extract.rs`). The index, the checks, the MCP commands, the CLI, and the Inspector read that one function.
- A scene references its base terrain, floors, detailed insets, grass paint history, detail texture and models by their [terrain fields](terrain.md#open-the-terrain-in-the-editor).
- Each reference has a `field`, so the reader sees why the reference exists.
- A mesh opts in to clip sets. A skeleton does not give clips to a mesh.
- The engine gives variants and a deterministic `pick`. The game decides when to use them.

## Code

- `crates/assets` (`genos-assets`):
  - `key.rs`: the asset key and the `"key"` field of a JSON document.
  - `registry.rs`: `asset-registry.jsonl`, `sync` (add, change, move by key or content, lost, prune), `content_hash` (a Git LFS pointer hashes as its object), `timestamp`.
  - `reference.rs`: `AssetRef` (path and key) and `Edge` (a reference with its field and the kinds it takes).
  - `extract.rs`: the reference function per kind: mesh document (with its part materials), skeleton, clip set, scene, script (weak), text material, material recipe (no references; it must parse), glTF.
  - `recipe.rs`: `Recipe` (the `.recipe` material recipe) and `MaterialRef` (a part material: a name or a reference). See [material recipes](material-recipes.md).
  - `index.rs`: `Index::build`, `resolve`, `uses`, `used_by`, `reach`, `check`, `actions`, `ensure_key`, `sync`, `forget`, `fix`.
  - `anim.rs`: `Skeleton`, `ClipSet`, `ClipInfo`, `Action`, `Variant`, `ClipSource`, `resolve`, `clip_layer`, `pick`.
  - `report.rs`: the JSON replies and text lines the MCP commands and the CLI share.
  - `bin/genos-assets.rs`: `refs`, `check`, `actions`, `key`, `sync`, `forget`, and the logical-asset commands of [asset organization](asset-organization.md).
  - `manifest.rs`, `mount.rs`, `catalogue.rs`: manifests (their `files` are references), mount standards, logical assets ([asset organization](asset-organization.md)).
- `crates/meshkernel`: `layers.rs` (`Slot`, `SlotOption`, `Target`), `links.rs` (`Links`: key, skeleton, clip sets, own actions, texture key; `repair_refs`; the link commands), `save.rs` (the saved form).
- `crates/scene-program/src/asset_tools.rs`: `editor_asset_refs`, `editor_asset_check`, `editor_asset_actions`.
- `crates/editor-dock/src/window/assets_pane.rs`: the Inspector's **Key**, **Uses** and **Used by** rows; `selection.rs`: `AssetKind::Asset` opens a row by selecting its asset.
- `scripts/lint.sh`: `genos-assets check` fails the lint on an error.

## Formats

| Document | Fields |
|---|---|
| `.skeleton` (`genos-skeleton`) | `key`, `bones` [`name`, `parent`, `position`, `tail`] |
| `.clips` (`genos-clip-set`) | `key`, `skeleton`, `clips` [`name`, `duration`, `tracks` [`bone`, `keys`]], `actions` [`name`, `mode`, `variants` [`name`, `clip`, `from`, `weight`, `tags`]] |
| mesh document `.json` (`genos-mesh-document`) | top level: `key`, `skeleton`, `clip_sets`, `actions` (as in a clip set; `clip` names an own clip); `mesh.texture`: a reference or a path; `mesh.slots` [`name`, `order`, `optional`, `default`, `options` [`name`, `parts` \| `mesh` \| `material`, `clip_sets`]]; `mesh.parts[*].material`: a material name (not a reference) or a reference to a `.recipe` file (field `parts[<name>].material`) |
| `.recipe` (`genos-material-recipe`) | `key`, `base_color`, `roughness`, `metallic`, `pattern`, `wear_color`, `wear_roughness`, `wear_metallic`, `dirt_color`, `camo`, `tintable`, `params` [`name`, `default`, `min`, `max`]; no references |
| `asset-registry.jsonl` | line 1 `{"format":"genos-asset-registry","version":1}`; then one line per asset under `assets/` and `debug/scenes/`, sorted by path: `key`, `path`, `sha256`, `bytes`, `created`, `updated` |

A reference in JSON is `{"path", "key"}`. A plain string is a path with no key.

## Open a project mesh

Start the editor in the game root. Give `editor.viewer` the command `{"do":"open_file","path":"assets/characters/pilot/body.gmesh"}`. The viewer checks the working directory first, then the engine checkout. It also accepts an absolute mesh path.

For a mesh under `assets/` or `genos-debug/`, the viewer resolves its links from the parent of that directory. Keep skeletons, clip sets, animators and textures relative to that project root. For example, use `assets/rigs/pilot.skeleton`. The viewer does not search the engine for a missing link in a game mesh.

Check the returned `clips` list. Use `{"do":"viewer_view","clip":"walk","time":0.5,"play":false}` to inspect a pose. Run `cargo test -p genos-scene-program --features mesh --test project_mesh` to check the project fixture.

## Working with the registry

- After adding, moving or editing assets, run `genos-assets sync` and commit `asset-registry.jsonl` with them. It exits 1 when a line is lost.
- A move with `git mv` needs nothing more: the content hash finds the file, and `sync` moves the line. A document that moved and changed is found by the key it holds.
- A texture that moved and was repainted in the same change is lost. Find it with the command `asset_lost` prints, then `sync` once it is in place, or `forget` it.

## Game use

- Play an exact variant: `death/death_b`.
- Choose a variant: `pick(action, seed, tags)`. Seed it with the entity and the tick so that the server and the client agree.
- Set the active option of a slot by name (`set_active`). `none` clears an optional slot.

## Failure modes and probes

| Failure | Probe |
|---|---|
| A reference's file is gone, and the key finds it, finds two, or finds none | `ref_moved`, `ref_key_ambiguous`, `ref_missing` in `editor_asset_check` and `genos-assets check` |
| A file at the path holds another key | `ref_key_mismatch`, with where the key is now |
| A reference names the wrong kind | `ref_wrong_kind` |
| A copied document keeps its key | `key_duplicate`; `genos-assets check --fix` |
| A file moved and the registry still has the old path | `registry_moved`; `genos-assets sync` records it |
| A file moved and changed, or was deleted | `asset_lost`: key, last path, hash, size, last change, and the `git log --name-status -M` command; `genos-assets forget` for a deletion |
| An asset with no registry line | `asset_unregistered` (note); `genos-assets sync` |
| The registry file does not parse | `registry_unreadable` |
| A mesh, its clip sets, and the clip sets their variants name are on different skeletons | `skeleton_mismatch`, `bone_not_in_skeleton`, `clip_sets_no_skeleton` |
| A variant names a clip its document or its `from` clip set does not have | `clip_unknown` (the `set_action` command refuses an unknown own clip too) |
| A slot default that is not an option | `slot_default_unknown`, `slot_no_default` |
| A slot option hides a region that is not a part, or drives a name that is not a slot shape ([slot hides and shapes](slot-hides-and-shapes.md)) | `slot_hide_unknown`, `slot_shape_unknown`; `refs` lists each option's `slot_effects` |
| A document that does not parse, or a Git LFS pointer | `asset_unreadable`, `asset_not_pulled` (note) |
| Which actions a mesh plays, and from where | `editor_asset_actions`, `genos-assets actions`: each variant's source and each action's `replaced` |

Tunables: `depth` and `weak` on `editor_asset_refs`; `notes` on `editor_asset_check`; `slots` on `editor_asset_actions`.

## Cost

`genos-assets check` on this repository takes 1.1 s in a release build and about 5 s in a debug build (measured 8 Dec 2026, this machine). The soldier document (135 MB) is most of it: 0.65 s to parse in a release build. `genos-assets sync` hashes every registered asset: 1.4 s in a release build for the 84 assets here; SHA-256 runs at about 420 MB/s in a release build and 38 MB/s in a debug build. `check` hashes only the unregistered files, and only when a line's file is gone. An editor process parses it once and keeps the result while its size and modified time stay the same. The first Inspector selection after a start pays that parse on the frame thread.

## Networking

- Replicated state: `AssetId`, the active option per slot, the action, the variant index, and the clip time.
- Authority: the server.
- Prediction / rollback: the owning client predicts the variant with the same seed.
- Determinism: the same seed, action, and tags give the same variant.
- Headless server: the index, the skeletons, and the clip sets. No textures.

## Limits

- Engine test fixtures live under `assets/test/` (see [assets](../engine/assets.md)). The index lists and checks them like any asset, so `editor_asset_list` shows them; their names start with `test_` so a person does not take them for game art.
- The runtime does not play a clip set yet. `crates/scene` animation reads glTF skins; `editor_asset_actions` is the resolution a later runtime change plays.
- A binary mesh document (`.gmesh`) is listed and registered, and its key is on its registry line, but its references are not read: the index would need the binary decoder, which lives in `genos-meshkernel`. Its slots and references round-trip through the binary format (version 2).
- The mesh viewer draws part options only. A mesh or material option is listed in the slot drawer and not drawn.
- A scene, a text material, a glTF and a script name paths only, so a moved file they name is `ref_missing` until the path is edited.
- The index runs the Inspector's parse on the frame thread. A background index is a later change.
- There is no `debug/assets` binary yet. `genos-assets` and the MCP commands are the headless drive.
- Retargeting a skin clip to a different skeleton is not planned.

## Decisions

- [ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md): paths with a key fallback, opt-in clip sets, variants, slots.
- [ADR 0044](../adr/0044-agent-source-assets.md): the source directory and its local ids.
- [ADR 0038](../adr/0038-animation-adopts-design-and-fills-gaps.md): skins and skin clips.
