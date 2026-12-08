# Mesh asset

The bundled mesh asset (`genos-meshasset`) is one engine type that holds what a mesh needs: **parts**, **levels of detail**, **material slots** with their texture maps, a **rig**, **animation clips** and **collision shapes**. It is content, not a prefab: a prefab or scene object refers to a mesh asset by name, so one edit reaches every instance. The type is data, edit commands and checks. It draws nothing; the cook and the renderer read it in a later change. The plan is on the [native mesh authoring plan](https://cursor.com/canvas/store-e7cf9abb-6b02-4123-a592-226457364cc2/da504ae7-43f3-445e-938c-d47141afa805) page (stage 6).

## What it holds

| Part | Fields | Key |
|---|---|---|
| Part | `mesh` (a native document name or source mesh id), `slot` | name |
| Level of detail | `keeps` (share of level 0's triangles, above 0 and at most 1), `distance` (metres), optional authored `meshes` per part | level number; level 0 is the full mesh |
| Material slot | `material`; `maps`: texture ids for albedo, normal, orm, metallic_roughness, occlusion, emissive, height, tint_mask; `tints`: up to four runtime tint colours, one per `tint_mask` channel ([material recipes](material-recipes.md)) | name |
| Rig | bones, each with an optional `parent` bone | bone name |
| Clip | `source`, `duration`, the `bones` it keys | name |
| Collision shape | `layer` (physics, pick or trigger), `form` (box, sphere, capsule, hull, or the mesh of a part), `bone` (absent: static), `offset`, and for triggers the `senses` tags | name |

References between these are by name. A command checks its own fields (a name is not empty, a number is finite, a word is one of the known words). Whether the references hold is the checks' job, so an asset can be built in any order.

## In the open documents

`mesh_doc_open` with `asset: {}` opens an empty one. It is listed by `mesh_docs` with `kind: "asset"` beside the native meshes and the mesh-workbench workspaces. A name is held by one kind at a time. It has a revision, an author journal and undo, from `genos-docstore`, the same store the native mesh documents use. `mesh_doc_command` takes one command or a list of up to 1024 as one edit.

| Command | Does |
|---|---|
| `describe` | Counts of each thing and the number of findings. |
| `read` | The whole asset. |
| `check` | Every check; with an optional `known` (`meshes`, `materials`, `textures`, `clips`) it also resolves references. |
| `set_part`, `remove_part` | Add or replace a part; remove one. |
| `set_lod`, `remove_lod` | Add or replace a level; remove one. |
| `set_slot`, `remove_slot` | Add or replace a material slot; remove one. |
| `set_rig`, `clear_rig` | Replace the rig; empty it. |
| `set_clip`, `remove_clip` | Add or replace a clip; remove one. |
| `set_shape`, `remove_shape` | Add or replace a collision shape; remove one. |

## Checks

A finding has a `code`, a `path` to the thing and a sentence.

| Area | Codes |
|---|---|
| Parts and levels | `no_parts`, `lod_missing_base`, `lod_base_not_full`, `lod_keeps_range`, `lod_gap`, `lod_keeps_not_falling`, `lod_distance_not_rising`, `lod_part_unknown` |
| Slots | `slot_empty`, `part_slot_unknown`, `slot_unused` |
| Rig | `bone_duplicate`, `bone_parent_missing`, `bone_cycle` (one finding per cycle) |
| Collision | `shape_bone_missing`, `shape_size`, `hull_points`, `shape_part_unknown`, `trigger_senses_nothing` |
| Clips | `clip_no_rig`, `clip_bone_missing`, `clip_duration` |
| References, when the host lists what exists | `mesh_unknown`, `material_unknown`, `texture_unknown`, `clip_unknown` |

What the host did not list is reported under `not_checked`, never as clean.

`mesh_doc_command` fills `known` from a word in a `check`: `"known":"open"` lists the open native documents as the meshes that exist; `"known":"project"` also lists the project's mesh workspaces, materials (`.material` files) and textures by path, from the asset list (`editor_asset_list`), so a slot's `material` or map must be such a path to resolve. Animation clips live inside source assets and models and are not listed, so they stay under `not_checked` in both. Under `"open"`, materials and textures stay unlisted too. A project with no `.material` file lists no materials, so every slot material is then `material_unknown`. mesh-workbench workspaces that are open but not in the project folders are not listed.

## As text

`MeshAsset::to_text` writes what `read` returns, and `from_text` loads it by replaying it as the commands that would have built it. A file gets the same field checks as an edit; a refusal names the section and place (`collision[0]: not a layer`). A round trip gives the same asset and the same text. This is the form the source format will carry; writing it into a `.gsrc` file is not built.

## Failure modes

- A command that is refused leaves the asset as it was; a refused command in a list undoes the whole list.
- An edit based on an old read is refused when `expect_revision` is stale.
- Replicated state: none. Authority: the machine holding the document. Determinism: the same commands give the same asset and the same findings.

## Runtime tint

`apply_tint(base, mask, tints)` multiplies an sRGB base colour image by `mix(1, tints[c], mask[c])` for each mask channel `c`, in linear light. The mesh viewer snapshot applies a slot's `tints` when it loads the slot's `albedo` and `tint_mask`. A white tint changes nothing. Four channels at most. There is no per-instance GPU tint; a change loads the colour image again ([material recipes](material-recipes.md), Runtime tint).

## Not yet

- Writing the text into the source format (ADR 0044), and a save and load command on the open documents.
- The cook and the renderer reading levels, slots and collision.
- Trigger events (they wait on the parked gameplay model; the asset only marks the shapes).
- Resolving `known` clips (they need a list of the clips inside source assets and models).
