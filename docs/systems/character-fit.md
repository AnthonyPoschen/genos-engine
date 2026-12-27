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
| A combination pokes through, tears or shows a hidden region | gate columns `layer`, `tears`, `exposed`; `tools/character/soldier_tops/exposed.py` and `layers.py` split them by region and pair |
| The butt pocket is buried or inside a layer | gate column `pocket` (height over the drawn surface, `buried`) |
| Which parts tear or show a hidden region in which pose, for one combination | `tools/character/soldier_rig5/wear_probe.py` (the worn parts only, as the gate) |
| Which layer pairs fail in the normal and production poses only | `tools/character/soldier_rig5/layer_probe.py` (the options' clip sets left out) |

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
