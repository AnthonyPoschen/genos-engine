# Slot hides and slot shapes

Read this when a clothing or kit option must change the body under it. Boots hide the feet. Gloves hide the hands. A helmet hides the hair under its shell and folds the ears flat. Long sleeves hide the forearm skin. The record is `docs/systems/slot-hides-and-shapes.md` in the engine repository.

Use a slot hide or a slot shape. Do not delete faces from the body, and do not move body vertices in the rest pose to make one option fit. The bare body must still pass its gate, and other options must still fit.

## Turn a fixed outfit into options

Inspect what a slot will reveal before moving parts. Dunlin's first coat
ended at mid-chest. Hiding the vest exposed missing shoulders. Finish
the underlying layers, then give every garment one root with children
for its hardware. A snap shared by two pouches must split with them.
Keep wrist and forearm vertices on the same ring inside the cuffs.
Both regions need that ring because a hide selects whole faces.

Check every top from the front and back with armour and headgear off.
Use the same neck, clavicle and upper arm landmarks across the tops.
Fit armholes and pads to the finished clothing. Check the empty top
option too. If pads hover above a thinner layer, drive the correction
from the top slot's `none.shapes`. Move the equipment alone. Inspect
the sleeve join again after restoring the vest. A high sleeve cap can
hide a notch when the pad covers it. See the
[shoulder check](../mesh-critique/GATES.md#body-and-head).

Give each root one owning slot, including the wearer. The GPU viewer
can show unassigned parts that a CPU `render_view` with `worn:true`
omits. Set a named default on optional slots that start equipped.
For an accessory on a removable mount, put the accessory root in the
mount's `none.hides` and in the hides of every incompatible alternative.
Here the raised goggles require the helmet and the shades fit any head.

```json
{"command":"set_slot","name":"helmet","order":6,"optional":true,
 "default":"covered","options":[{"name":"covered","parts":["covered_helmet"]},
 {"name":"cap","parts":["patrol_cap"],"hides":["dust_goggles"]}],
 "none":{"hides":["dust_goggles"]}}
```

The accessory stays selected. Its own effects still apply. Include any
downstream hides explicitly. Inspect `shown_faces` and the picture while
switching the host off, back on and to an alternative. A checked box
only records the choice. Viewer changes preview the outfit. To change
the file use `set_active` with `slot` and `option` (or `"none"` on an
optional slot) and save. Test full names in the actual Slots drawer.
Long common prefixes can hide which side a control affects.

## Hide a region

A region is a part of the wearer's own document. Its faces are the faces whose corners are all in the part or its children.

1. Make the region a child part of the body, so the body keeps it: `add_part` with `name: "feet"`, `parent: "body"`, and the vertices. Use the same names on every character (`feet`, `hands`, `hair_top`, `forearm_l`, `forearm_r`), so options and checks carry over.
2. Keep one edge loop of the body outside the region where the option's edge sits. The hidden faces stop on that loop. A hide that ends inside the visible cuff leaves a hole.
3. Name the region in the option: `set_option_effects` with `slot`, `option` and `hides: ["feet"]`. Or give `hides` in the option of `set_slot`.
4. Read `worn`: `hidden_faces` and the face count per region. Zero faces means the part has no whole face; the region is too thin.

A hidden region is not drawn and the layer check does not judge it. It also covers nothing as an outer layer.

Hide all skin the default outfit covers, and cloth that the layer over it covers. The soldier (`tools/character/soldier_s3b/bind.py`, `COVER`): a vertex is covered when a ray along its normal meets the garment within 5 cm; the region is the covered set less one ring at its edge, so a band stays drawn under each edge (collar, cuffs, boot tops). Regions: `torso_cover_coat`, `torso_cover_trousers`, `arm_cover_l/r`, `leg_cover_l/r` (trousers), `leg_cover_boots_l/r` (skin), `trousers_under_coat`, `coat_under_armour`, `belt_under_armour`, `armour_under_<pouch>` and others (cloth). This took the skin out of the elbow and crouch pokes (19 and 11 mm). Do not hide cloth under soft kit that bends another way: trousers hidden under the knee pads showed a hole in a crouch. A crease in a sleeve over hidden skin shows the sleeve's inside. Keep the skin at the front of the elbow drawn (`bind.py` `elbow_crease`, 6 cm each side of the joint): with it hidden, the sleeve's deep crease at a bent elbow showed the sleeve's inside.

Give each region one garment and one slot. The option of that slot hides only the skin its own garment covers. A region that two garments cover (the torso under the coat and the trousers), or a region on a slot whose garment does not cover all of it (the whole leg on the boots), stays hidden when the person turns the other garment off: the soldier's body was gone with the coat and the trousers off. Erode each region only against regions of its own slot, because another slot can be off.

Close each opening on the layer under it, and keep skin drawn inside it (`tools/character/soldier_s3b/openings.py`):

1. `close`: taper the last loops of each cuff, collar, trouser hem, boot top and glove top onto the layer under it (the lining 3 mm off, the shell 6 mm off, fading out over 6 cm). The stand collar keeps its shape and gets only the hem band: tapered onto the neck, which is not round and widens into the shoulders, it put skin 17-23 mm through the collar. Blend those vertices' weights toward the layer under them, so the cuff follows the wrist. Add an inner hem band (a lip 3 mm inside the edge and a lining up to 2 cm long, shorter where the layer under it widens; part `hem_<opening>`), so a look into the opening meets cloth, not an open tube. Close the inner layer first (glove top before cuff, trouser hem before boot top).
2. `cover`: build the regions. A face with corners in two regions is hidden by neither, so a region takes the ring of its neighbour region where its own garment is over that ring within 15 cm (the waist between the coat's and the trousers' cover). Keep the regions drawn for 1.5 opening diameters along the limb inside each limb opening. Then un-hide each hidden face that a sight line from around an opening meets first, with each slot off in turn; un-hide it only from the regions that outfit hides. Do not count the slot that wears the body as an outfit: with the body off, every line into the collar met hidden cloth.
3. `check` is the gate: sight lines from eyes outside the figure (an eye inside the coat sees nothing) into every opening, for the default outfit, each slot off and four pairs. A line whose first face is hidden fails.

## Reshape what stays visible

A slot shape is a corrective shape that the equipped options drive, not a bone. Its offsets go on the rest positions before skinning, so it poses with the body.

1. `checkpoint` with a name, for example `before_ear_tuck`.
2. Sculpt the change in place: fold the ear flat against the head, flatten the hair, pull the cuff in. Do not add or delete vertices.
3. `record_slot_shape` with `name: "ear_tuck"` and `base: "before_ear_tuck"`. The reply gives the vertex count and the largest offset. The rest pose goes back to the checkpoint; the shape keeps the change. Every vertex that moved since the checkpoint goes into the shape, so make no other edit between the checkpoint and the record.
4. Drive it: `set_option_effects` with `shapes: {"ear_tuck": 1}`. A weight below 1 applies part of the shape.
5. `correctives` lists the shapes and their drivers.

Weights of one shape from two options add and stop at 1. Different shapes add their offsets. A bone-driven corrective still goes on after skinning, and adds to the slot shapes.

Use the standard names: `ear_tuck`, `hair_flat`, `cuff_tight`, `collar_tight`, `sock_tight`.

## Make tops and fit gear to them

Read this when a top slot has several options (none, T-shirt, shirt, blouse) and gear (a vest, a carrier) goes over each. The record is `docs/systems/character-fit.md`.

1. Make a tight top as a skin-offset module: copy the body's torso and arm faces with the same topology (`select_duplicate`), push them out 2 to 4 mm along the normals (`select_shrink_fatten`), and copy the body's skin weights exactly. It then follows the body in every pose and cannot go through the skin. Cut the sleeve on whole edge rings of the arm (a lathe arm has one ring per 24 ids); a cut across rings leaves a ragged hole. Where a layer under the top comes out past the offset (the trousers' waist, the glove top), put the copy over that layer plus 2.5 mm and fade the lift over 2 rings. Give each open edge (neck, sleeve end, hem) a band 1.5 mm further out and a lip down to 1 mm over the layer under it. Hide the skin under the top less the edge ring (`hides`), and keep drawn each face whose normal ray misses the top within 5 cm (the gate's exposed check). Soldier: `tools/character/soldier_tops/tops.py` (`tshirt` 2.5 mm, short sleeve to mid upper arm; `combat_shirt` 3 mm torso and 3.5 mm OCP sleeves to the wrist over the glove top, mock collar).
2. A loose top has realistic ease, not air: torso 8 to 15 mm, sleeve 5 to 8 mm. The soldier's old coat (21 mm torso, 31 mm sleeve) became the `blouse` at 12 mm and 7 mm, cinched to 4 mm under the belt; its collar and closed cuffs stayed. A carrier presses a loose top flat: give the carrier option a slot shape that moves the top's vertices under it to 4 mm over the body (`blouse_under_vest`), and fit the carrier with that shape on.
   The ease runs up to the neckline too. The blouse kept the coat's 18 to 21 mm round the neck and its wide stand collar, and came 5.3 mm through the carrier's front panel top. `tools/character/soldier_rig5/blouse_collar.py` takes the blouse to 5.5 mm at the neckline (7.5 mm 8 cm lower), presses it under the carrier again, and builds a fold-down collar: a stand 4.5 mm off the neck (2 cm at the back, 1.2 cm at the front), a fall that follows the stand and the shoulders 3.5 mm off them, points beside an open throat (the helmet's chin cup hangs there), each vertex on its nearest skin vertex's weights. A fall point that comes within 8 mm of the carrier is drawn up. After any JSON edit that adds vertices or faces, put `next_vertex` and `next_face` past every id: the tops stage left `next_vertex` at 221,137 under ids to 223,700, so an import gave new vertices the T-shirt's ids. The kernel now raises both counters past every id when it loads a document.
3. Fit the gear to the thickest default top, and make that fit the gear's rest (add the shape to the rest positions and drop it). Then fit once per other top: `fit_to_layer` with `parts: ["vest", <pouches>]`, `under: [every top part, "belt", "trousers", "body"]` and `option: {slot: "top", option: "tshirt"}`. An under part the configuration does not wear is left out, so one `under` list serves every top. Use `option: "none"` for the bare body: the shape is `vest_fit_bare`, driven by the top slot's `none`. Fit the belt before the carrier, because the carrier's lower edge rests on the belt. Read the reply: `max_gap` at most `gap` + 1 mm and `min_height` at least `gap`.
4. Rigid parts: give `rigid` in order. A plate panel (the plate and the carrier cloth within 2 cm of it, one part) goes first; then the pouches, which follow the panel. With soft carrier cloth and rigid plates, the cloth bends round the chest and goes through the pouches, and separate front pouches slide into one another (6 mm): make the three mag pouches one rigid part. After each fit, step a pouch out of its host along the host's normal by the layer check's depth + 0.5 mm (soldier `fit.py` `seat`).
5. Hide the cloth under each kit item per top, one garment and one slot each: `<top>_under_armour`, `_back`, `_belt`, `_pouch_dump`, computed in that top's fit; and the torso skin under the carrier for top `none` (`body_under_armour`, on the carrier option).
6. Check each fit at rest with `contact_check`. Give both `parts` and `under`. Use `slots` to check the names in your document. For example, on the soldier's `dressed_cage.gmesh` the carrier sits over the T-shirt.

   ```json
   {"command":"contact_check","parts":["armour"],"under":["tshirt","combat_shirt","blouse","belt","trousers","body"],"except":["plate_front","plate_back","carrier_front","carrier_back"],"wear":{"top":"tshirt","armour":"msv"}}
   ```

   Require `judged > 0` and `inside == 0` in each row of `parts`. With no samples in reach, even a floating part reports zero inside and zero gap. Compare `p95_gap` and `max_gap` in metres with the intended clearance. Check excluded parts separately against their mounts. Faces that only the gear itself hides still count underneath it.
7. Put pouch and pocket sockets on the gear's surface, not on a bone: `set_socket` with `surface: {near: [x, y, z], part: "vest", offset: [0, 0, 0.004]}`, or the same in an option's `sockets` (`set_option_effects`). The socket follows each fit shape and the skinned vest. Read `sockets` with `wear` to see where it lands. Give the shoulder pocket a socket on each top and on the carrier; the outermost worn layer wins.
8. Run `genos-character-gate` on every combination before you commit (see `debug/character/README.md`). List each slot with `--slot`. Use `--follow` for pouches that come off with the vest. Give each gear and layer pair with `--contact`. Add `--gate` for a failing exit status when a combination fails. See `tools/character/soldier_tops/gate.sh` for the soldier's slot names. Check `failures` in each row of `summary.json`.

   The gate checks contact at rest. Its gap limit applies to the 95th percentile (default 6 mm), even with `--poses clips`. Add production poses to a copy as static clips (`gate_doc.py`) for the layer and exposure checks. Inspect contact in motion separately. For example, watch the shoulder pad at the arm-down phase of a walk from a grazing angle.

A fit is one configuration. Fit again after the top or the vest changes; a second fit replaces the shape.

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
- A hide belongs to one option. It cannot say "hide this skin when the coat and the trousers are both worn". Skin that one outfit shows (the waist with the coat off, seen down the trousers' waistband) is then drawn in every outfit, and it can come through the clothes in a pose (soldier: 28 mm through the carrier aiming down). Skin kept drawn inside a cuff does the same at a bent elbow or wrist.
