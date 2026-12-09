# Slot hides and slot shapes

Read this when a clothing or kit option must change the body under it. Boots hide the feet. Gloves hide the hands. A helmet hides the hair under its shell and folds the ears flat. Long sleeves hide the forearm skin. The record is `docs/systems/slot-hides-and-shapes.md` in the engine repository.

Use a slot hide or a slot shape. Do not delete faces from the body, and do not move body vertices in the rest pose to make one option fit. The bare body must still pass its gate, and other options must still fit.

## Hide a region

A region is a part of the wearer's own document. Its faces are the faces whose corners are all in the part or its children.

1. Make the region a child part of the body, so the body keeps it: `add_part` with `name: "feet"`, `parent: "body"`, and the vertices. Use the same names on every character (`feet`, `hands`, `hair_top`, `forearm_l`, `forearm_r`), so options and checks carry over.
2. Keep one edge loop of the body outside the region where the option's edge sits. The hidden faces stop on that loop. A hide that ends inside the visible cuff leaves a hole.
3. Name the region in the option: `set_option_effects` with `slot`, `option` and `hides: ["feet"]`. Or give `hides` in the option of `set_slot`.
4. Read `worn`: `hidden_faces` and the face count per region. Zero faces means the part has no whole face; the region is too thin.

A hidden region is not drawn and the layer check does not judge it. It also covers nothing as an outer layer.

Hide all skin the default outfit covers, and cloth that the layer over it covers. The soldier (`tools/character/soldier_s3b/bind.py`, `COVER`): a vertex is covered when a ray along its normal meets the garment within 5 cm; the region is the covered set less one ring at its edge, so a band stays drawn under each edge (collar, cuffs, boot tops). Regions: `torso_cover`, `arm_cover_l/r`, `leg_cover_l/r` (skin), `trousers_under_coat`, `coat_under_armour`, `belt_under_armour`, `armour_under_<pouch>` and others (cloth). This took the skin out of the elbow and crouch pokes (19 and 11 mm). Do not hide cloth under soft kit that bends another way: trousers hidden under the knee pads showed a hole in a crouch. A crease in a sleeve over hidden skin shows the sleeve's inside. Keep the skin at the front of the elbow drawn (`bind.py` `elbow_crease`, 6 cm each side of the joint): with it hidden, the sleeve's deep crease at a bent elbow showed the sleeve's inside.

## Reshape what stays visible

A slot shape is a corrective shape that the equipped options drive, not a bone. Its offsets go on the rest positions before skinning, so it poses with the body.

1. `checkpoint` with a name, for example `before_ear_tuck`.
2. Sculpt the change in place: fold the ear flat against the head, flatten the hair, pull the cuff in. Do not add or delete vertices.
3. `record_slot_shape` with `name: "ear_tuck"` and `base: "before_ear_tuck"`. The reply gives the vertex count and the largest offset. The rest pose goes back to the checkpoint; the shape keeps the change. Every vertex that moved since the checkpoint goes into the shape, so make no other edit between the checkpoint and the record.
4. Drive it: `set_option_effects` with `shapes: {"ear_tuck": 1}`. A weight below 1 applies part of the shape.
5. `correctives` lists the shapes and their drivers.

Weights of one shape from two options add and stop at 1. Different shapes add their offsets. A bone-driven corrective still goes on after skinning, and adds to the slot shapes.

Use the standard names: `ear_tuck`, `hair_flat`, `cuff_tight`, `collar_tight`, `sock_tight`.

## Check

- `layer_check` judges the mesh as the active options wear it: shapes on, hidden regions out. Its reply has `worn`. Run it with each option active (`set_active`), not only the default.
- A hidden region must stay covered in every pose, not only at rest. `layer_check` does not judge hidden faces, so it passed while aiming down opened the soldier's carrier and showed the hidden coat. Run the posed exposure check (`posed_check.py --sets surface`, [RIG.md](RIG.md)).
- `worn` with `wear: {"helmet": "none"}` shows what another set of options would do, without changing the document.
- In the viewer's Slots drawer, wear each option and look at the edge of each hidden region and each shape at grazing angles.
- `genos-assets check` reports `slot_hide_unknown` and `slot_shape_unknown` after a part is renamed or a shape is removed. `genos-assets refs` lists each option's hides and shapes.

## Limits

- A slot shape is linear. A fold that must follow a bend also needs a bone-driven corrective.
- Where some vertices of a part stay and their neighbours move, fade the move in over about 10 mm from the vertices that stay. A full fold beside a vertex that stays tilts its normal, and `layer_check` then sees the layer behind it through the skin (soldier `ear_tuck`: the ear's front top saw the hair and the eyewear arm).
- `push_inside` moves rest positions and does not apply slot shapes. Fix a tucked part with the shape, not with `push_inside`.
