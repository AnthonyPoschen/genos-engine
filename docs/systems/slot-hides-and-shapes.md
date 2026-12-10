# Slot hides and slot shapes

A slot option can change the wearer when it is equipped. It can hide parts of the wearer's mesh, and it can reshape parts that stay visible. Boots hide the feet. Gloves hide the hands. A helmet hides the hair under its shell and folds the ears flat (`ear_tuck`). Long sleeves hide the forearm skin and pull the cuff in (`cuff_tight`).

This record is part of [mesh kernel](mesh-kernel.md) and [asset references](asset-references.md) ([ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md)). The words are in `CONTEXT.md`: **region**, **slot hide**, **slot shape**.

## Goal

The wearer looks right with each set of equipped options, and every check judges the mesh as it is worn. A hidden region cannot fail a layer check. A tucked ear is checked tucked.

## Intent

- **A region is a part.** A region is a part of the wearer's own document (for example `feet`, nested under `body`). Its faces are the faces whose corners are all in the part or its children. There is no second face-set concept. Vertex groups stay ad hoc edit masks. The reference-work regions in `regions.rs` are a different thing.
- **A slot hide** is the list of regions an option hides: `"hides": ["feet"]`. The faces of the hidden regions of every equipped option are not drawn and are not judged. Hides of several options join.
- **A slot shape** is a corrective shape with the `slots` driver: per-vertex rest-pose offsets, recorded from a sculpt. An option names the shapes it drives and a weight for each: `"shapes": {"ear_tuck": 1.0}`. Weights of one shape from several options add and stop at 1. Different shapes add their offsets.
- **A slot can act with nothing on.** Its `none` (`hides`, `shapes`, `sockets`) applies while the slot wears no option. A vest's fit to the bare body (`vest_fit_bare`) is a shape the top slot drives with `none`. `set_option_effects` with option `none` sets it. Fit shapes and surface sockets are in [character fit](character-fit.md).
- **Slot shapes go before skinning.** A worn rest position is the rest position plus the sum of weight times offset. Skinning (CPU or GPU) poses that worn rest. Bone-driven correctives still go after skinning, as before. The two add.
- **Derived state only.** Hides and shape weights are a pure function of the document and the equipped options. Nothing else is saved or replicated.
- **One evaluation.** `Mesh::worn()` gives the hidden faces and the shape weights; `Mesh::worn_rest()` gives the worn rest positions. The layer check, clip sampling, the snapshot the viewer draws, and the contact and gap tools read these and nothing else.

## Data

```json
{"name": "helmet", "order": 4, "optional": true, "default": "ach",
 "options": [{"name": "ach", "parts": ["helmet_ach"],
              "hides": ["hair_top"], "shapes": {"ear_tuck": 1.0}}]}
```

```json
{"name": "ear_tuck", "driver": "slots", "deltas": [[812, 0.0, -0.002, -0.004]]}
```

A corrective shape without `driver` is driven by a bone angle, as before. In `.gmesh` version 2, a slot shape is the same record as a bone shape with an empty bone name (no bone can have it). An older reader reads it as a shape on no bone, which never fires. A slot option's `hides` and `shapes` are in its JSON form, which version 2 already stores. Files without these fields read as before.

## Commands

- `set_slot` takes `hides` and `shapes` in each option.
- `set_option_effects` (`slot`, `option`, and `hides`, `shapes` and/or `sockets`) changes one option and keeps the rest. Option `none` changes the slot's `none`.
- `fit_to_layer` records a fit shape and drives it from one option ([character fit](character-fit.md)).
- `add_corrective_shape` with `driver: "slots"` adds a slot shape from explicit `deltas`.
- `record_slot_shape` (`name`, `base`): the offsets are the current positions minus the positions at checkpoint `base`. The positions then go back to `base`, so the rest pose stays as it was. Sculpt the tucked ear after a checkpoint, then record.
- `worn` reports what the equipped options do: hidden faces per region and the weight of each slot shape.
- `render_view` with `worn: true` draws the mesh as the active options wear it: only the active options' parts, their hidden regions left out, and (at rest) their slot shapes on.
- `slots` and `genos-assets refs` show each option's hides and shapes. `genos-assets check` reports `slot_hide_unknown` (a region that is not a part) and `slot_shape_unknown` (a name that is not a slot shape).

## Runtime

- The viewer's Slots drawer: an option equipped in the picture hides its regions and applies its shapes. Hiding the slot drops both. `MeshSnapshot::worn` computes the faces it does not draw; the CPU fill and the GPU skinning both draw from that filter. A test (`crates/scene-program/src/mesh_snapshot_slot_hides.rs`, on the dressed soldier when its LFS bytes are present) checks that it hides the same faces as `Mesh::hidden_faces` with each slot off, that each hidden face lies under its own option's garment, and that the bare body is whole with every clothing slot off.
- `DrawKind::SkinnedMesh` takes `hidden` (triangle ranges that the draw skips) and `morph` (per-vertex bind-pose offsets added before DQS skinning). The bind pose stays resident. A change of `hidden` re-records the draw and uploads nothing. A change of `morph` uploads the bind pose once. Per frame, only the bone palette changes.
- `Mesh::draw_groups()` puts the faces of each region in one run, so a hidden region is one or a few skipped ranges. `genos-mesh-build` writes the ranges in `build_report.json`.

## Networking

- Replicated state: the equipped option of each slot, which is already replicated slot state. Hides and shape weights are not replicated.
- Authority: the server owns the equipped options. A client does not choose hides or shapes.
- Prediction / rollback: none. An equip change is rare. A client applies the derived hides and shapes when the equipped option arrives.
- Determinism: hides and weights are a pure function of the document and the equipped options, in name order. Positions add in vertex-id order, so two machines give the same worn rest positions.
- Headless server: it draws nothing, so it needs no hidden ranges or morph upload. When a server check or physics shape reads the wearer, it uses `Mesh::worn_rest()` and the hidden faces, the same as the layer check.

## Limits

- The viewer filters hidden faces out of its snapshot (one upload per equip), because its CPU overlays read the filtered faces. The `hidden` draw ranges are for a game's character draw.
- A slot shape is linear. A shape that must follow a bend also needs a bone-driven corrective.
- `push_inside` moves rest positions. It does not apply slot shapes.
- `hidden` ranges skip the raster draws. The GI mesh field does not use them; the viewer object does not affect light.
