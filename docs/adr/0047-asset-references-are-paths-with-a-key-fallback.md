# 0047: Asset references are paths with a key fallback

Status: **Proposed** (7 Dec 2026). Anthony Poschen reviews this before it is accepted. This file does not accept itself.

The living note is [`docs/systems/asset-references.md`](../systems/asset-references.md). Words are in `CONTEXT.md`.

## Context

Assets name other assets in four ways today:

- A project path. `soldier.json` names `"texture": "assets/meshes/soldier_albedo.png"`. A `.scene` file names `workspace debug/scenes/mesh/sample`.
- A document name. The soldier's `weapon` slot names the document `m4_rifle`.
- An id that is local to one file. A `.gsrc` manifest names `m0`, `tex0`, `r0` ([ADR 0044](0044-agent-source-assets.md)).
- `AssetId`, the SHA-256 of the source bytes ([asset plan](../systems/assets/plan.md)). Every edit changes it. It names a version, not an asset.

Nothing answers "what uses this asset". `Library::used_in` in `crates/assets` searches the scene text for known paths, and it follows one `.gltf` level.

Each mesh holds its own bones and skin clips. `soldier.json` has 21 bones and 11 skin clips. `.gskin` holds one skeleton per cooked mesh. A second character cannot share the soldier's skeleton or its skin clips.

The mesh document already has a slot: `slots[] { name, order, alternatives[], active }`. Every soldier slot has one alternative, except `weapon`.

## Decision

### Identity

1. An **asset key** is a stable random id. It is 16 lowercase hex digits (64 bits) from the operating system random source. The key is created one time, when the asset is created or first indexed. An edit does not change the key.
2. `AssetId` stays the content hash. The cook, the cache, and the network keep using `AssetId`. A reference never names an `AssetId`.
3. The key is stored in the asset:
   - A JSON document this engine writes (`genos-mesh-document`, `genos-skeleton`, `genos-skin-clip`, `genos-clip-set`) has a top-level `"key"` field after `"version"`. The index reads it from the first 512 bytes, so a large document is not parsed for its key.
   - Every other file (`.png`, `.jpg`, `.wav`, `.gltf`, `.glb`, `.scene`, `.material`, `.rhai`, and other formats) has a sidecar `<file>.gkey`. A folder asset (a mesh workspace, a `.gsrc` source) has `<folder>/asset.gkey`. The sidecar holds one line: `key <hex>`. The sidecar is text and stays out of Git LFS. The parsers of those formats do not change, and the files under `assets/source/` stay untouched.
   - A mesh document's `save` writes the document's key, or the key the file at that path already holds, or a new one. The save does not change the open document, so it is not an undo step, and a save to a new path is a new asset with a new key. `genos-assets key PATH` gives a key to any asset.

### References

4. An **asset reference** is a path plus a key. The path is the project path, with `/` between parts.
   - JSON: `{"path": "assets/rigs/humanoid.json", "key": "3f9a0c1e7b2d4a65"}`. A plain string is read as a path with no key, which is how the mesh document's `texture` was written before.
   - A scene file, a text material, a glTF and a script name paths only. Those references are found by path, and the check notes them as `ref_no_key`.
5. The path is primary. The key is the fallback when the path finds no file. A reference resolves in this order:

   | At the path | Key | Result | Finding |
   |---|---|---|---|
   | a file with the same key | — | that file | none |
   | a file, and the reference or the file has no key | — | that file | `ref_no_key` (note) |
   | a file with a different key | — | that file | `ref_key_mismatch`, with the path that holds the key now |
   | no file | one indexed match | the match | `ref_moved`, with the new path |
   | no file | two or more matches | nothing | `ref_key_ambiguous` |
   | no file | no match | nothing | `ref_missing` |

6. A move does not need a move tool. The index resolves through the key after a move. The mesh document's `load` command writes the path the key found into each reference whose file moved, and its reply lists them as `moved`, so the next save writes the new path. `genos-assets check --fix` writes every stale path in every JSON referrer at one time, as a diff a person can review.
7. A copied file copies its key. The index reports `key_duplicate`. `--fix` gives a new key to each copy that no reference names by path. The editor's duplicate command creates a new key.

### The reference graph

8. Each asset kind has one function that reads its bytes and returns its key and its references. A reference has a `field` (where it is in the referrer, for example `slots[weapon].options[m4_rifle].mesh`) and a target. That function replaces the text search in `Library::used_in`.
9. A string literal in a `.rhai` script that resolves to an asset path is a **weak** reference. A weak reference is listed only when the caller asks for weak references.
10. The project index holds, for each asset: the path, the key, the kind, the references out, and the references in. The index walks the same roots as `Library`. In one process it parses a mesh document, a model, a skeleton, a skin clip, or a clip set again only when the file's size or modified time, or its sidecar's, changed. A Git LFS pointer is not parsed: it is the note `asset_not_pulled`.
11. The checks on the graph are the rows in decision 5, `key_duplicate`, `key_sidecar_orphan`, `ref_wrong_kind` (for example a texture where a skeleton is expected), `ref_cycle`, `asset_unreadable`, `asset_unused` (a note), and the checks of decisions 17 and 19.

### Skeletons, skin clips, and variants

12. A **skeleton** is its own asset: a JSON document `genos-skeleton` with the bones and the bind pose, in the fields a mesh document's bones use (`name`, `parent`, `position`, `tail`). A mesh references one skeleton (`skeleton`). The mesh's bones must be bones of that skeleton (`bone_not_in_skeleton`).
13. A **skin clip** is a JSON document `genos-skin-clip`: a `skeleton` reference, a `duration`, and `tracks` in the mesh document's clip form. A track bone must be on the skeleton.
14. A **clip set** is a JSON document `genos-clip-set`: a `skeleton` reference and a list of `actions`. An **action** is a name and one or more **variants**. A variant is a skin clip reference (`clip`), a weight above 0 (default 1), and tags. The JSON formats keep these documents beside the mesh document; the `.grig` and `.gclip` text files of ADR 0044 stay inside a `.gsrc` source directory.
15. A mesh opts in to clip sets (`clip_sets`, in order). A skeleton does not give clips to a mesh. Two meshes on one skeleton can use different clip sets. A mesh with clip sets and no skeleton is `clip_sets_no_skeleton`.
16. The actions of a mesh are resolved in this order: its clip sets, then the clip sets of each slot's active option (slots by order, then name), then its own clips and its own `actions`. An own action's variant names a skin clip (`clip`) or a clip of the document (`own`). Each own clip that no own action names is an action of one variant with the clip's name. An action with the same name as an earlier one replaces it, and the resolved action lists what it replaced. An action marked `extend` adds its variants to the earlier action. Each resolved variant records its source: `clip_set:<path>`, `slot:<slot>/<option>:<path>`, or `own`. An own variant that names no clip of the document is `own_clip_unknown`.
17. A clip set or a skin clip on a different skeleton from the mesh is `skeleton_mismatch`. Retargeting is not part of this decision.
18. The engine does not choose when to use a variant. A game plays an exact variant (`death/death_b`), or it calls `pick(action, seed, tags)`. `pick` is a weighted choice among the variants that carry every tag, from one SplitMix64 step of the seed. The same seed and tags always give the same variant.

### Slots

19. A **slot** is a name and one or more options. One option is active at a time. A slot marked `optional` can have no active option. A slot with one optional option is an on/off slot. A slot with several options switches between them.
20. An option is a name and a target. The target is one of these:
   - part names in the same mesh document (the soldier's `blouse`)
   - a mesh reference (the soldier's `m4_rifle`)
   - a material reference, which overrides the material on the slot's parts
21. An option can list clip set references. Those clip sets are added after the mesh's own clip sets while the option is active. The rifle's reload actions come with the rifle option.
22. The slot keeps the name "slot". It is saved as `{name, order, optional, default, options}`, and an option as `{name, parts | mesh | material, clip_sets}`. The reader and `set_slot` still accept the older `alternatives` (part names, one option each) and `active`. A slot that is not optional and names no default takes its first option. A default that is not an option is `slot_default_unknown`. `set_active` takes `option`, or `none` for an optional slot; it still accepts `part`.

### Access

23. MCP, in the `editor` section beside `editor_asset_list`:
   - `editor_asset_refs`: `path`, `direction` (`uses` or `used_by`), `depth` (default 1, at most 16), `weak` (default false). The reply lists each reference with its `field`, its target path and key, where it resolved, the resolved kind, and its resolution row.
   - `editor_asset_check`: the findings of decision 11 for one asset or for the project; notes only with `notes: true`.
   - `editor_asset_actions`: the resolved actions of a saved mesh document, with `slots` to choose options.
   - The mesh document commands `links`, `set_skeleton`, `set_clip_sets`, `set_action` and `remove_action` edit the document's references; `set_slot` takes options.
   - `editor_asset_list` scene filter is everything the scene reaches through the graph.
24. CLI: `genos-assets refs PATH [--used-by] [--depth N] [--weak] [--json]`, `genos-assets check [PATH] [--fix] [--notes] [--json]`, `genos-assets actions PATH [--slot SLOT=OPTION]... [--json]`, and `genos-assets key PATH... [--new]`. Every command takes `--root DIR` (default: the current directory). There is no environment variable.
25. Editor: the Inspector shows the selected asset's **Key**, then **Uses** and **Used by**, with the field of each reference. Opening a row selects that asset (`AssetKind::Asset`), so a person walks the graph from the Inspector. The mesh viewer's slot drawer lists the options.
26. `scripts/lint.sh` runs `genos-assets check` and fails on `ref_missing`, `ref_key_ambiguous`, `ref_wrong_kind`, `key_duplicate`, and `skeleton_mismatch`.

## Rejected

- **Key only.** A key-only reference is not readable in a diff, and an agent must look up each key.
- **Path only, with a move tool.** A `git mv` outside the tool breaks every reference to that file.
- **`AssetId` as the reference.** Each edit changes `AssetId`, so each edit breaks every referrer.
- **Shared skin clips on the skeleton.** Every mesh on that skeleton would get every skin clip. A creature on the humanoid skeleton would get soldier actions.

## Networking

- Replicated state: the `AssetId` of each asset, as the asset plan states. A character also sends the active option per slot, the action, the variant index, and the clip time. The key and the path stay on each machine.
- Authority: the server chooses the active options and the variants.
- Prediction / rollback: the owning client predicts a variant with the same `pick` seed, then takes the server's choice.
- Determinism: the same seed, action, and tags give the same variant. The same files give the same index.
- Headless server: loads the index, the skeletons, the clip sets, and the skin clips. It does not load textures.
