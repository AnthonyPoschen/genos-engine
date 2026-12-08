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

Note (8 Dec 2026): the soldier, `m4_rifle` and the files this context names were removed for a clean-slate rebuild. The context above is how they were. The engine's test fixtures in `assets/test/` show each reference form now: `assets/test/meshes/test_mannequin.json` names its skeleton, animator and clip sets, and its `weapon` slot names `test_rifle` and `test_pistol`, each with a clip set.

## Decision

### Identity

1. An **asset key** is a stable random id. It is 16 lowercase hex digits (64 bits) from the operating system random source. The key is created one time, when the asset is first registered or saved. An edit does not change the key.
2. `AssetId` stays the content hash. The cook, the cache, and the network keep using `AssetId`. A reference never names an `AssetId`.
3. The **asset registry** is one file at the project root, `asset-registry.jsonl`. Its first line names the format (`genos-asset-registry`, version 1). Each other line is one asset under `assets/` or `debug/scenes/`: `key`, `path`, `sha256` (of the content), `bytes`, `created`, and `updated` (UTC, to the second). Lines are sorted by path, so a diff and a merge touch only the assets that changed. Scratch output under `genos-debug/` is not registered. The file is text and stays out of Git LFS.
   - The content hash of a Git LFS pointer is the object it names, so a clone without the LFS bytes agrees with one that has them. The hash of a folder asset (a mesh workspace, a `.gsrc` source) is the hash of its files' paths and hashes.
   - A JSON document this engine writes (a mesh document, a `.skeleton`, a `.clips` clip set) also holds its key in a top-level `"key"` field after `"version"`, so the key moves with the file, and a document that moved and changed is still found. Where the document and its line disagree, the document wins. The index reads that field from the first 512 bytes, so a large document is not parsed for its key.
   - No other file holds a key. The parsers of those formats do not change, and the files under `assets/source/` stay untouched.
   - `genos-assets sync` brings the registry up to date: a new asset gets a line (its document's key, or a new one), a changed asset gets a new hash and `updated`, and a line whose file is gone moves to the unregistered asset that holds its key or, failing that, to the one unregistered asset with its content hash.
   - A mesh document's `save` writes the document's key, or the key the file at that path already holds, or the registry's key for that path, or a new one. The save does not change the open document, so it is not an undo step, and a save to a new path is a new asset with a new key. `genos-assets key PATH` gives a key to any asset.

### References

4. An **asset reference** is a path plus a key. The path is the project path, with `/` between parts.
   - JSON: `{"path": "assets/test/rigs/test_humanoid.skeleton", "key": "3f9a0c1e7b2d4a65"}`. A plain string is read as a path with no key, which is how the mesh document's `texture` was written before.
   - A scene file, a text material, a glTF and a script name paths only. Those references are found by path, and the check notes them as `ref_no_key`.
5. The path is primary. The key is the fallback when the path finds no file. A reference resolves in this order:

   | At the path | Key | Result | Finding |
   |---|---|---|---|
   | a file with the same key | — | that file | none |
   | a file, and the reference or the file has no key | — | that file | `ref_no_key` (note) |
   | a file with a different key | — | that file | `ref_key_mismatch`, with the path that holds the key now |
   | no file | one asset holds the key (its document, or its registry line), or the key's registry line is gone and one unregistered asset holds its document key or its content hash | the match | `ref_moved`, with the new path |
   | no file | two or more assets hold the key | nothing | `ref_key_ambiguous` |
   | no file | no match | nothing | `ref_missing`; when the registry has the key, the finding names its last path |

6. A move does not need a move tool. The index resolves through the key after a move. The mesh document's `load` command writes the path the key found into each reference whose file moved, and its reply lists them as `moved`, so the next save writes the new path. `genos-assets check --fix` writes every stale path in every JSON referrer at one time, as a diff a person can review.
7. A copied document copies its key. The index reports `key_duplicate`. `--fix` gives a new key to each copy that no reference names by path. A copied file that holds no key is a new asset to `sync`: two unregistered files with one hash do not take a gone line's key.
8. A registry line whose file is gone and that nothing matched is **lost**: the file moved and changed, or was deleted. The line stays, and `asset_lost` names its key, its last path, its hash, its size and when it last changed, with the `git log --name-status -M` command that shows where the path went. An agent follows the git history, or a person names the file; putting it at a path and running `sync` records it. `genos-assets forget PATH|KEY` drops the line of an asset deleted on purpose, and `sync --prune` drops each lost line that no reference names.

### The reference graph

9. Each asset kind has one function that reads its bytes and returns its key and its references. A reference has a `field` (where it is in the referrer, for example `slots[weapon].options[test_rifle].mesh`) and a target. That function replaces the text search in `Library::used_in`.
10. A string literal in a `.rhai` script that resolves to an asset path is a **weak** reference. A weak reference is listed only when the caller asks for weak references.
11. The project index holds, for each asset: the path, the key, the kind, the references out, and the references in. The index walks the same roots as `Library` and reads the registry; it does not write it. In one process it parses a mesh document, a model, a skeleton, a skin clip, or a clip set again only when the file's size or modified time changed. It hashes files only to match a gone line, and keeps each hash while the file's size and modified time stay the same. A Git LFS pointer is not parsed: it is the note `asset_not_pulled`.
12. The checks on the graph are the rows in decision 5, `key_duplicate`, `registry_moved` (a line whose file was found at a new path; `sync` records it), `asset_lost`, `asset_unregistered` (a note), `registry_unreadable`, `ref_wrong_kind` (for example a texture where a skeleton is expected), `ref_cycle`, `asset_unreadable`, `asset_unused` (a note), and the checks of decisions 18 and 23.

### Skeletons, clip sets, and variants

13. A **skeleton** is its own asset: a `.skeleton` file, a JSON document of format `genos-skeleton`, with the bones and the bind pose, in the fields a mesh document's bones use (`name`, `parent`, `position`, `tail`). A mesh references one skeleton (`skeleton`). The mesh's bones must be bones of that skeleton (`bone_not_in_skeleton`).
14. A **clip set** is a `.clips` file, a JSON document of format `genos-clip-set`: a `skeleton` reference, an array of skin `clips` in the mesh document's clip form (`name`, `duration`, `tracks`), and optional `actions`. A track bone must be on the skeleton. There is no file for one skin clip: a clip set of one clip is that file, so every clip names its skeleton once, with its siblings.
15. An **action** is a name and one or more **variants**. A variant names a clip (`clip`) of the same document, or with `from` (a clip set reference) a clip of that clip set; a weight above 0 (default 1); and tags. Each clip that no action of its document names is an action of one variant with the clip's name, in a clip set and in a mesh document alike. A variant that names no such clip is `clip_unknown`. The JSON formats keep these documents beside the mesh document; the text files of ADR 0044 stay inside a `.gsrc` source directory.
16. A mesh opts in to clip sets (`clip_sets`, in order). A skeleton does not give clips to a mesh. Two meshes on one skeleton can use different clip sets. A mesh with clip sets and no skeleton is `clip_sets_no_skeleton`.
17. The actions of a mesh are resolved in this order: its clip sets, then the clip sets of each slot's active option (slots by order, then name), then its own clips and its own `actions`. An action with the same name as an earlier one replaces it, and the resolved action lists what it replaced. An action marked `extend` adds its variants to the earlier action. Each resolved variant records its source: `clip_set:<path>`, `slot:<slot>/<option>:<path>`, or `own`.
18. A clip set on a different skeleton from the mesh, or a variant's `from` clip set on a different skeleton from its document, is `skeleton_mismatch`. Retargeting is not part of this decision.
19. The engine does not choose when to use a variant. A game plays an exact variant (`death/death_b`), or it calls `pick(action, seed, tags)`. `pick` is a weighted choice among the variants that carry every tag, from one SplitMix64 step of the seed. The same seed and tags always give the same variant.

### Slots

20. A **slot** is a name and one or more options. One option is active at a time. A slot marked `optional` can have no active option. A slot with one optional option is an on/off slot. A slot with several options switches between them.
21. An option is a name and a target. The target is one of these:
   - part names in the same mesh document (the test mannequin's `body`)
   - a mesh reference (the test mannequin's `test_rifle`)
   - a material reference, which overrides the material on the slot's parts
22. An option can list clip set references. Those clip sets are added after the mesh's own clip sets while the option is active. The rifle's reload actions come with the rifle option.
23. The slot keeps the name "slot". It is saved as `{name, order, optional, default, options}`, and an option as `{name, parts | mesh | material, clip_sets}`. The reader and `set_slot` still accept the older `alternatives` (part names, one option each) and `active`. A slot that is not optional and names no default takes its first option. A default that is not an option is `slot_default_unknown`. `set_active` takes `option`, or `none` for an optional slot; it still accepts `part`.

### Access

24. MCP, in the `editor` section beside `editor_asset_list`:
   - `editor_asset_refs`: `path`, `direction` (`uses` or `used_by`), `depth` (default 1, at most 16), `weak` (default false). The reply lists each reference with its `field`, its target path and key, where it resolved, the resolved kind, and its resolution row.
   - `editor_asset_check`: the findings of decision 12 for one asset or for the project; notes only with `notes: true`.
   - `editor_asset_actions`: the resolved actions of a saved mesh document, with `slots` to choose options.
   - The mesh document commands `links`, `set_skeleton`, `set_clip_sets`, `set_action` and `remove_action` edit the document's references; `set_slot` takes options.
   - `editor_asset_list` scene filter is everything the scene reaches through the graph.
25. CLI: `genos-assets refs PATH [--used-by] [--depth N] [--weak] [--json]`, `genos-assets check [PATH] [--fix] [--notes] [--json]`, `genos-assets actions PATH [--slot SLOT=OPTION]... [--json]`, `genos-assets key PATH... [--new]`, `genos-assets sync [--prune]`, and `genos-assets forget PATH|KEY`. Every command takes `--root DIR` (default: the current directory). There is no environment variable.
26. Editor: the Inspector shows the selected asset's **Key**, then **Uses** and **Used by**, with the field of each reference. Opening a row selects that asset (`AssetKind::Asset`), so a person walks the graph from the Inspector. The mesh viewer's slot drawer lists the options.
27. `scripts/lint.sh` runs `genos-assets check` and fails on `ref_missing`, `ref_key_ambiguous`, `ref_wrong_kind`, `key_duplicate`, and `skeleton_mismatch`.

## Rejected

- **Key only.** A key-only reference is not readable in a diff, and an agent must look up each key.
- **Path only, with a move tool.** A `git mv` outside the tool breaks every reference to that file.
- **A key sidecar beside each file (`<file>.gkey`).** A sidecar left behind by a move is worse than none, and one file per asset fills the tree. The registry keeps the key, and the content hash finds a file that moved without it.
- **`AssetId` as the reference.** Each edit changes `AssetId`, so each edit breaks every referrer.
- **Shared skin clips on the skeleton.** Every mesh on that skeleton would get every skin clip. A creature on the humanoid skeleton would get soldier actions.

## Networking

- Replicated state: the `AssetId` of each asset, as the asset plan states. A character also sends the active option per slot, the action, the variant index, and the clip time. The key and the path stay on each machine.
- Authority: the server chooses the active options and the variants.
- Prediction / rollback: the owning client predicts a variant with the same `pick` seed, then takes the server's choice.
- Determinism: the same seed, action, and tags give the same variant. The same files give the same index.
- Headless server: loads the index, the skeletons, and the clip sets. It does not load textures.
