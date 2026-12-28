# Character fit

Gear must sit on what is under it in every set of worn options. A vest sits on a T-shirt, on a shirt, and on the bare body. Its pouches and the rifle's shoulder pocket move with it. This record covers four tools for that: surface sockets, fit shapes, the contact check, and the slot-combination gate.

This record is part of [mesh kernel](mesh-kernel.md) and builds on [slot hides and slot shapes](slot-hides-and-shapes.md). The words are in `CONTEXT.md`: **surface socket**, **fit shape**, **slot shape**, **socket**.

## Goal

Each combination of slot options looks right and passes its checks. The gear touches the layer under it within a gap and never goes inside it. Sockets on the gear (pouches, the shoulder pocket) follow the gear when it changes shape.

## Intent

- **A surface socket** is anchored to the surface: `surface: {vertex}` or `surface: {face, bary}` (one weight per corner), with `offset` `[tangent, bitangent, normal]` in metres. The frame at a vertex is its area-weighted normal and the direction to the corner after it in its lowest-numbered face. The frame on a face is its normal and its first edge. Its rotation turns as the frame turns from the document's rest.
- **It follows the surface.** In the worn rest, slot shapes and fit shapes move it (`layers::resolved_sockets`). In a pose, skinning and bone correctives move it (`surface_socket::posed_surface_sockets`; the `sockets` command with `clip` and `time`). The animator gets it as a socket skinned by its anchor's bones (`Animator::set_socket_skinned`), so an IK target on a vest follows the skinned vest.
- **Older readers still work.** A surface socket also saves its rest `position` and `bone` (the bone that skins the anchor most). A reader that does not know `surface` finds the socket where it is at rest.
- **Option sockets win as before.** An option's socket takes the place of the character's socket of the same name, and the outermost worn layer wins (A3). A surface socket on an option is placed after that choice, on the worn surface.
- **A slot can act with nothing on.** `none: {hides, shapes, sockets}` on a slot applies while the slot wears nothing. A vest's fit to the bare body is the shape `vest_fit_bare` that the top slot drives with `none`.
- **A fit shape** is a slot shape that `fit_to_layer` records for one worn configuration. The gear's inner surface goes onto the nearest shown under-surface plus `gap`. A face that only the gear's own options hide (the trousers under the belt) is still under the gear. The outer surface moves with the inner surface behind it, so the gear keeps its thickness (or takes `thickness`). The move is smoothed over the gear, then the inner surface goes back into the band from `gap` to `gap` + 1 mm, and no vertex stays inside. Rigid sub-parts (`rigid`: plates, pouches) move as rigid bodies that follow the gear within `attach` of them (Horn's least-squares fit). They are placed in the order given, and a later rigid part also follows the rigid parts placed before it: give a plate panel first, then the pouches on it.
- **The contact check** measures how gear sits on the layer under it: the inner-surface vertices with the layer within `reach`, how many are inside and how deep, and the gap (largest, mean, 95th percentile). As in the fit, a face that only the gear's own options hide is still under it.
- **The combination gate** (`debug/character`) runs the checks over every combination of given slot options.

## Data

```json
{"name": "mag_pouch_l", "bone": "chest", "position": [0.09, 1.26, 0.22],
 "surface": {"face": 4120, "bary": [0.25, 0.25, 0.25, 0.25], "offset": [0, 0, 0.004]}}
```

```json
{"name": "top", "order": 1, "optional": true, "default": "tshirt",
 "options": [{"name": "tshirt", "parts": ["tshirt"], "shapes": {"vest_fit_tshirt": 1}}],
 "none": {"shapes": {"vest_fit_bare": 1}}}
```

The `.gmesh` stores the sockets and the slots as JSON, so it keeps both. Files without these fields read as before.

## Commands

- `set_socket` takes `surface`: `{vertex}`, `{face, bary}`, or `{near: [x, y, z], part}` (the nearest face of the part, saved as `{face, bary}`), each with an optional `offset`. It refuses a vertex or a face the mesh has not got, and a `bary` with the wrong count of weights.
- `set_option_effects` takes `sockets` (option `none` for the slot's `none`). `set_slot` takes `none`.
- `sockets` (`wear`, and `clip` with `time`): every socket with what is worn, surface sockets placed on the worn rest or on the posed surface.
- `fit_to_layer`: `parts` (the gear), `under` (the under-layers or the body; a part the configuration does not wear is left out), `option: {slot, option}` (`none` for nothing on), and optional `wear` (other choices), `name` (default `<part>_fit_<option>`, `bare` for `none`), `thickness`, `gap` (0.003), `reach` (0.1), `smooth` (4 passes), `rigid`, `attach` (0.03). It replies with the inner and outer counts, the moved count, the largest offset, the largest gap, the least height and the gear vertices each rigid part followed. A second fit replaces the shape; the shape is off while it is fitted.
- `contact_check`: `parts`, `under`, optional `except` (parts not judged), `wear`, `reach` (0.05).
- `genos-assets check` reports `socket_anchor_unknown` (a surface anchor on a vertex or face the mesh has not got, or a `bary` with the wrong count of weights) and checks the `none` shapes and hides as an option named `none`.

## Debug binary

`genos-character-gate` (`debug/character`, [README](../../debug/character/README.md)): `--doc`, `--slot NAME=A,B` (repeat), `--follow SLOT:A,B` (slots that come off with SLOT, such as the pouches on a vest; repeat), `--contact GEAR:UNDER` (repeat), `--except`, `--pocket`, `--poses rest|clips|all`, `--reach`, `--contact-reach`, `--gap-max`, `--pocket-max`, `--out`, `--gate`. Per combination: `layer_check`, contact, tears, exposed hidden faces and the pocket check. One table, and `summary.json` under `./genos-debug/character-gate/`.

## Probes

| Failure mode | Probe |
| --- | --- |
| A fit leaves gear standing off the body or inside it | `fit_to_layer` reply (`max_gap`, `min_height`); `contact_check`; gate column `contact` |
| A socket does not follow the vest's shape or the pose | `sockets` with `wear`, and with `clip`/`time`; gate column `pocket` |
| A surface anchor points at a deleted vertex or face | `set_socket` refuses it; `genos-assets check` `socket_anchor_unknown` |
| A pouch deforms with the vest | `fit_to_layer` `rigid` reply; `tests/fit_shapes.rs` checks its edge lengths |
| A combination pokes through, tears or shows a hidden region | gate columns `layer`, `tears`, `exposed`; `soldier-tops-exposed` and `soldier-tops-layers` split them by region and pair |
| The butt pocket is buried or inside a layer | gate column `pocket` (height over the drawn surface, `buried`) |
| Which parts tear or show a hidden region in which pose, for one combination | `target/release/character-fit wear-probe` (the worn parts only, as the gate) |
| Which layer pairs fail in the normal and production poses only | `target/release/character-fit layer-probe` (the options' clip sets left out) |

Tunables: `gap`, `reach`, `smooth`, `thickness`, `attach` (fit); `reach`, `except` (contact); `--gap-max`, `--pocket-max`, `--reach`, `--contact-reach`, `--poses` (gate). Each is a command field or a gate argument.

## Networking

- Replicated state: the equipped option of each slot, which is already replicated. Fit shapes, surface sockets and their places are not replicated.
- Authority: the server owns the equipped options. A client does not choose a fit shape or a socket place.
- Prediction / rollback: none. An equip change is rare; a client derives the shapes and the socket places when the equipped options arrive.
- Determinism: fit shapes and socket anchors derive from the replicated slot choices and the document. Shape weights add in name order and positions in vertex-id order, so two machines place every socket the same.
- Headless server: it draws nothing. A server check that needs a socket (a weapon on its pocket, a hit on a pouch) calls `resolved_sockets` or `posed_surface_sockets` with the slot choices.

## Limits

- The exposed check judges a hidden face against all faces of its own option's parts, hidden ones too (each hidden face is judged against its own option), and skips faces of parts that no worn option wears.
- A rim vertex (two faces round it turn more than 95 degrees from each other: the edge of a two-sided panel) has a mean normal along the panel, not out of a surface. The layer check judges it through only when it is through along the normal of each face round it too. Before, the soldier's carrier back panel edge (top none) was flagged 37 mm "under" the IFAK beside it: the vertex was 15 mm outside the pouch (`tests/layers.rs` `a_folded_rim_beside_a_box_is_not_through_it`). A rim that really pokes through along only one of its faces is not reported; its neighbours on that face are.
- `fit_to_layer` runs in the editor, not at load time: its output is a saved slot shape. One fit covers one configuration; make one per under-layer that changes the fit (`vest_fit_bare`, `vest_fit_tshirt`).
- The fit is linear like any slot shape. A vest that must slide over a bending under-layer still needs bone correctives.
- A sheet gear (no inner surface that faces the under layer) fits every vertex as inner, at `gap`.
- The animator skins a surface socket linearly from its anchor's bones; the mesh skin is dual quaternion. At a strongly twisted joint the target can differ from the drawn surface by a few millimetres.
- The `sockets` command with `clip` places only surface sockets in the pose; a bone socket keeps its rest place there.
- The gate's `layer` column and `layer_check {poses: clips}` also judge every key of the worn options' clip sets (the soldier's carrier), not only the gated pose clips.
- The gate's pocket check uses the drawn surface, not the rifle: the animator's butt-on-pocket gate stays in `crates/scene-program/src/mesh_snapshot_gates.rs`.
- With rigid plates on `chest`, the aim's waist twist (17 degrees) goes into the 10 cm between the plates and the belt. Weights choose where it shows: the carrier's band on the chest share (rig round 5) lets the combat shirt come 19.6 mm through it (aim_grid@004); the band on the waist field makes the carrier tear (7 times the patches); the shirt on the carrier's weights lifts it off the hidden trousers. Rig round 6 keeps rig round 5's carrier weights. A fix needs a twist bone or a sliding band, not weights.
- The armpit of the combat shirt joins the side and the sleeve root across one 4 cm edge. The carry, the run and the reloads stretch it up to 4.6 times (up to 173 mm change). Weights do not spread one edge; it needs more edge rings.
- The cooked game skin (`genos_load` gskin) has no bone correctives; the soldier's correctives (neck, shoulder, waist shapes) show in the editor, the viewer and the kernel only.

## Measure a pair in a saved JSON document

Run `cargo run -q -p genos-character --bin layer-gaps -- DOC INNER OUTER`.
The command measures in metres along the inner vertex normals and reports
millimetres. Set `--reach` (0.05), `--min` (0) and `--worst` (5). Use
`--fix FILE` to write proposed moves with `--margin` (0.001) and
`--radius` (0.02). The source mesh stays unchanged. Use `--seat MAX` to
check the mount-facing patch of a rigid outer part against one or more
comma-separated inner parts. A missing patch or gap above MAX fails.

For an undressed soldier JSON document, run
`cargo run -p genos-character --bin body-landmarks -- DOC` to compare
cross-sections and segment lengths with the targets in the soldier
specification. `cargo run -p genos-character --bin torso-profile -- DOC --json`
measures outline turns, bumps and row bands. Omit `--json` for the text verdict.

## Rebuild the soldier fit and inspect the head

Run these builds at the engine root. The commands below live in
`target/release/`. Rendered sheets, plots and profile tracing require
ImageMagick 7 (`magick`). Sheet labels use Fontconfig (`fc-match`).

```sh
cargo build --release -p genos-character --bin character-fit --bin ear-gate --bin jaw-gate --bin fold-probe
cargo build --release -p genos-character-animation --bin posed-check
cargo build --release -p genos-character-outfit --bin soldier-tops-fit
cargo build --release -p genos-meshkernel --example mesh_do --example face_measure
```

For a full run, use `tools/character/soldier_face2/apply.sh`,
`tools/character/soldier_rig5/run.sh` and `tools/character/soldier_rig6/run.sh`.
Choose `--out DIR` for each run. The scripts replace source assets only with
`--write`. Use a fresh input for each face round because the field adds
displacement to the positions it reads.

### Head

- `character-fit design OUT [--measurements FILE]` rebuilds the template
  cage from the traced ear and the editable controls in
  [measurements.json](../../tools/character/head_template/measurements.json).
  The head grid has 13 rows of eight points per side. The 24 ear spokes
  share a smooth attachment field with the surrounding skin.
- `character-fit trace-profile PHOTO X0,Y0,X1,Y1 THRESHOLD OUT.csv`
  follows a right-facing silhouette, using the last dark pixel per row
  and rejecting isolated excursions. See the [reference photographs](../../assets/source/head/CREDITS.md).
- `character-fit ear-views DOC.json DIR LABEL` renders nine views and
  `ear_sheet.png` in head coordinates. `ear-gate DOC.json [--offset X Y Z]
  [--scale X Y Z] [--debug] [--png FILE]` checks the outline, relief,
  seam, ear wall and lower lid. Use the scale and offset of the placed
  head. Debug output includes section samples and outline areas.
- `fold-probe DOC.json [LIMIT] [--offset X Y Z]` reports ear turns past
  LIMIT (150 degrees by default) and the worst angle. Use 160 for the gate.
- `character-fit reshape FIELD.json BODY.json OUT.json [DOC.json DEST.json]…`
  applies the facial field to skin and carries it to each paired document.
  `character-fit layer-gaps BEFORE.json AFTER.json` compares skin distances.
- `jaw-gate DOC [--offset X Y Z] [--out DIR] [--json]` measures the jaw
  and neck after subdivision. The default offset is the soldier's
  `0 1.535 0.0599` metres. The output directory receives `profile.png`.
  Use `--json` for numeric output.
- `character-fit clay BEFORE AFTER OUT.png [--label TEXT]` compares six
  face and neck views.

### Clothing and weights

Use `character-fit` with the following subcommands. The collar and head
commands take native input and output paths. Work on copies for in-place
edits. Lengths are metres. Separate part and zone names with commas.

- `blouse-collar DOC OUT [--work DIR]` drapes the open collar and calls
  the adjacent `soldier-tops-fit` executable to press and refit the layers.
  `head-refit DOC OUT [--work DIR]` replaces the head, bridges the neck
  and transfers weights and ear tuck. Use `--work` for intermediate files.
- `smooth-field DOC.json [--region waist] [--sigma 0.04]` transfers a
  smoothed skin field. `smooth-parts DOC.json --parts NAMES [--hold NAMES]
  [--passes 20] [--drop-arms]` relaxes part weights while holding selected
  vertices or removing arm influences. Both edit the document in place.
- `panels DOC.json [--parts carrier_front,carrier_back]` transfers plate
  weights. `under-carrier DOC.json` blends them into the skin and tops.
  `pockets DOC` updates shoulder sockets. Each edits its input.
- `joint-field DOC.json [--zones crotch,seat]` edits leg weights in place.
  `seat-spec DOC.json OUT [--lift 0.012] [--back 0] [--radius 0.07]
  [--box X0,X1,Y0,Y1,Z0,Z1]` writes mirrored corrective strokes for
  `soldier-s3b hand-fix`. The round 6 script applies them only with
  `--seat --clips FILE`.

### Pose reports

Run `posed-check DOC --clips-only --out DIR` to write `pose_clips.json`.
Without `--clips-only`, select comma-separated sets with `--sets` from
`rest,normal,production,extreme,sweep,surface` or request `clips`.
Choose baked clips with `--production FILE`, rig axes with `--skeleton FILE`
and the number of printed tear patches per pose with `--list N`.

Use `character-fit wear-probe DOC --clips FILE` for tears and exposure,
or `character-fit layer-probe DOC --clips FILE` for pair gaps. Supply
`--wear SLOT=OPTION …`, `--sets normal,production` or `--only POSE,…`.
Wear reports can include `--list N` patches per pose. All three probes
accept `--mesh-do PATH` and `--out DIR` for the kernel executable and reports.

### Historical soldier builds

Run the following commands from the engine root. Use a scratch directory
for the exported documents. Several passes change their input in place.

```sh
cargo build --release -p genos-meshkernel --example mesh_do
cargo build --release -p genos-character -p genos-character-outfit -p genos-character-animation --bins
target/release/soldier-s3b bind --help
target/release/soldier-s3b openings --help
```

The older recipes use the matching generation of the body and clothing
cages. Vertex IDs and part names matter. For example, a newer face export
can leave thousands of vertices unmatched in an older dressed cage.
`soldier-s3b bind prep` rejects that combination before writing the mesh.

| Command in `target/release` | Inputs and checks |
| --- | --- |
| `soldier-s3a-fit-skeleton BODY.json OUT.skeleton` | Fit the original spine and neck. Use `--groups-from FILE` for bone groups and the socket frame. |
| `soldier-s3a-check-skeleton BODY.json SKELETON` | Set clearance with `--min-mm N` and the report with `--out FILE`. |
| `soldier-s3a-commands bones SKELETON OUT.json` | The `renders PNG_DIR OUT.json` mode selects a pose with `--clip NAME --time SECONDS`, a prefix with `--tag TEXT` and views with `--only NAME,…`. |
| `soldier-s3a-weight-rules BOUND.json SKELETON OUT.json` | Apply the numbered batches in order. Check the result with `soldier-s3a-weights-report BOUND.json [--limit FRACTION]`. |
| `soldier-s3a-pose-check DOC.gmesh SKELETON` | Check five poses with `--limit FRACTION` for volume or section loss. Use `--out DIR`, `--no-renders` or `--mesh-do PATH`. |
| `soldier-skel2-skeleton --in FILE` | Preview the split, use `--merged FILE` for binding or `--write --out FILE` to save the split. The write default replaces the humanoid skeleton. Limits and shares live under `tools/character/soldier_skel2/`. |
| `soldier-skel2-reweight DOC.json` | Split weights in place with `--skeleton FILE`. Set `--neck-blend`, `--spine-blend` and `--neck-smooth` in metres. |
| `soldier-skel3-symmetrize BODY.json` | Repair pairs in place within `--tol METRES`. Use `--dressed FILE` to move matching skin in a second document. Inspect unpaired IDs even if the tool moved other vertices. |
| `soldier-skel3-neck-weights DOC.json` | Adjust the leaning plane with `--tilt N`, `--zone LO,HI` and `--knots A,B,C,D` in place. The knots flag overrides `NECK_KNOTS`. |
| `soldier-skel4-neck-correctives DOC CLIPS OUT` | Test candidate shapes against every selected pose. Set `--poses PREFIX,…`, `--max RATIO`, `--rounds N`, `--top PART` and `--mesh-do PATH`. Keep a trial only if the selected pose improves without increasing worst stretch beyond tolerance. |

The dressed passes share `soldier-s3b` and the tables in
`tools/character/soldier_s3b/`. Run each subcommand with `--help`.

- `bind prep DOC BOUND SKELETON OUT` writes the initial weights and emits
  transfer commands. After running them, use `bind rules DOC [COPY]`
  with `--rim-share F`, `--chest-rule all|torso` and
  `--bend LO,HI|edge,FADE|none`. Finish with `bind report DOC`.
- `openings close DOC` adds bands. Repeating it updates band weights.
  `openings cover DOC [--skeleton FILE] [--sight all|skin|none]` rebuilds
  hides. `openings check DOC [--out FILE]` checks the default outfit,
  individual slots off and four pairs off. The optional final vertex ID
  in each opening fixes the starting point of the sampled rim. Changing
  the starting point can change which narrow gaps a ray sees.
- `hand-fix [--clips FILE] [--mesh-do PATH]` accepts `probe DOC POSE…
  [--detail]`, `apply DOC SPEC [--only NAME,…]` or
  `check DOC [--sets LIST]`. Apply edits to a copy.
- `correctives DOC OUT` records automatic corrections. Select
  `--stage 1` for normal poses, `2` for extremes or `3` for waist tucks.
  Set `--only NAME,…`, `--iterations N`, `--clips FILE` or `--mesh-do PATH`.
  Check the resulting contacts as well as the reported target distance.

For a reproducibility check, run `cargo test -p genos-character --test soldier`
and `cargo test -p genos-character-outfit`. The former exercises missing
mirror pairs, matching body and clothing positions, rigid parts and neck
gaps. The latter covers adjacency order. A changed summation order once
moved one fitted vertex by 2.35 mm even though the contact counts matched.
Compare positions and corrective offsets as well as summary counts.

### Fit a neck corrective across action poses

`soldier-skel4-neck-correctives` accepts a Genos clip set of single-frame
poses as well as tables of production and look poses. It samples time zero.
Use the aim gate to export the nine evaluated grid poses and the fire and
reload poses sampled every six ticks. Capture the actual arm, clavicle and
torso rotations alongside the neck. An isolated head turn misses the
garment strain.

The fitter now projects edge lengths across all selected poses in the
driver's parent frame. Each pose applies its own smooth trigger weight.
Poses under 5% activation stay in the final comparison but do not drive
the projection. The measured band starts at a combined neck weight of
0.10, matching the runtime threshold. The fitter includes some hidden
edges. The dressed runtime gate checks the visible selection. Keep all
measured endpoints available to the solver and constrain the surrounding
band too. Pinning the edge of the measured region left the original
1.225× stretch in place. The projection limits extension. It does not
guarantee a lower compression bound, clearance or a natural head posture.

To reproduce A1 from the engine root with the original LFS object available,
use the current carrier clips. The authored down-left key rolls the chest
about the bore by 1.4 degrees and releases half a degree of right ankle
flexion. In `humanoid_carrier.clips` the `aim_dl` chest rotation is
[3.7098, 8.3429, 2.8418] and foot_r is [−37.8957, −17.8113, 0.9262].
A fresh grid solve overwrites this art adjustment. Recheck the actual
evaluated pose after every regeneration.

```sh
d=genos-debug/humanoid-h2/aim
mkdir -p "$d"
git show d0d37a45:assets/source/soldier/dressed_cage.gmesh | git lfs smudge > "$d/before.gmesh"
cargo build --release -p genos-meshkernel --example mesh_do
cargo test -p genos-scene-program --features mesh --lib -- aim_stance_gates --nocapture
jq -s '{clips:(.[0].clips+[.[1].clips[]|select(.name=="m4_rifle_reload@60")])}' \
  genos-debug/soldier/a7/editor_aim.clips genos-debug/soldier/a7/editor_actions.clips > "$d/fit.clips"
cargo run -p genos-character --bin soldier-skel4-neck-correctives -- \
  "$d/before.gmesh" "$d/fit.clips" "$d/fit.gmesh" --max 1.13 --rounds 1
cmp "$d/fit.gmesh" assets/source/soldier/dressed_cage.gmesh
cargo test -p genos-scene-program --features mesh --lib -- aim_stance_gates held_carry_gates --nocapture
```

The nine grid poses alone passed at 1.130× while reload reached 1.170×.
Adding reload tick 60 to the fit brought the grid, shot and reload samples
to 1.130× or less at printed precision. The independent carry samples
peaked at 1.121× on the skin and 1.116× on the collar. Keep the runtime
limit of 1.15× separate from the tighter fit target.
