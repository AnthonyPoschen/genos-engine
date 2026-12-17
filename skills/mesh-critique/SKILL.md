---
name: mesh-critique
description: Use to judge your own mesh renders without a reference. Render full-body views and zoomed regions, then write a compact fault list (region, fault, severity) covering anatomy, artefacts and realism, which feeds the next round's edits alongside the metrics. At the end of every art stage, also run GATES.md.
---

# Critiquing your own renders

Metrics miss whether a face reads as a face. Look at the picture as a modeller would, and write down what is wrong.

## Render

- `render_view` gives a shaded grey-clay image at 768 px or more. Render the full figure at yaw 0, 90, 180 and 35 (three-quarter), then zoom with `center` and `extent` on the face, shoulders/armpits, hips/groin, hands/wrists, and feet/ankles. For a head 0.2 units tall, an extent of 0.08 fills the image with the face.
- **For removable clothing, inspect the uncovered body too.** Use `render_view` with `part: "body"` (or `hide_slots: [...]`) so armor, gloves, sleeves, and boots cannot hide broken bare-body anatomy. Render both clay (`wire: false`) and wireframe (`wire: true`) on shoulder, hip, wrist, and neck joins so disconnected intersecting tubes cannot masquerade as smooth joints.
- **For a fixed outfit**, isolate each continuous surface with `part`. Inspect clothed joins in the complete figure too. A clean glove says nothing about the gap to the cuff.
- Zoom example, the face of a head whose front surface is near z 0.11:

  ```json
  {"command": "render_view", "part": "body", "yaw": 0, "center": [0, -0.04, 0.06], "extent": 0.09, "size": 384, "png": "face0.png"}
  ```

  Repeat at yaw 35 and 90 for the three-quarter view and the profile. There is no `box` field: zoom is `center` plus `extent`, half the image height in world units.
- Write every render to a new file name (add the round, for example `r3-6-face0.png`). An image viewer or tool that read a path once may show the cached old image when you read the same path again; in head round 3 that made a changed mesh look unchanged.
- A non-zero `backfacing` in the reply means flipped faces in view — treat any non-zero count on a closed limb, hand, or foot as a `high` fault.
- `selection_inspect` with `png` is for checking a selection, not form: its wireframe hides the eye sockets.

## Look for

- **Soft bodies.** For any surface that changes shape, run the [soft-body review](GATES.md#soft-bodies-in-motion) before accepting its deformation. Compare bind topology, each clip's heat maps and clay playback. Include hidden and contacting surfaces.
- **Joint continuity (mandatory on characters).** Check in wireframe that torso-to-arm, torso-to-neck-to-head, pelvis-to-leg, forearm-to-wrist-to-palm-to-fingers, and ankle-to-foot form **one continuous skin mesh**. Run the [bare-body gate](../humanoid/MESH.md#3-mandatory-bare-body-stage-gate-before-clothing-rig-or-subdivision) with the document's actual detached parts. For the soldier's `body_cage.gmesh` use `evaluate {body: "body", separate: ["eyeball_l", "eyeball_r"]}` and check `skin_islands == 1`, `folds == 0` and `degenerate == 0`.
- **Anatomy:** Proportions (7.2–7.5 head heights, shoulder width ~2–2.3 head widths, eye line halfway down the head, ears between brow and nose base), real landmarks per region (clavicle/deltoid/pectoral/ribcage/pelvis/scapulae, wrist styloid/sculpted palm/angled thumb/tapered fingers, ankle malleoli/heel/instep/arch/forefoot), and whether the face reads as a face (brow, eye sockets, lids, nose, mouth, jaw, ears). A smooth featureless tube or extruded L-slab is a `high` fault, never "clean anatomy".
- **Artefacts:** Pinching where strokes stacked, spikes, faceting from too little resolution, sharp shelves or z-fighting seams where parts intersect, crumpled wrists/fingers after `push_inside` or `subdivide`, stretched UVs, and clothing poking through.
- **Head kit and waist (soldier S2, 2026-12-10):** eyewear that reads as a thick flat block or a ski-goggle slab is a fault: a ballistic lens is one 2 to 3 mm shield wrapped 60 to 75 degrees round the face, with a nose piece and pads on the nose and arms about 4 mm tall that run straight over the temple hollow. A thickness check alone passes the slab; gate the wrap angle, the arm height and the pads too (`tools/character/soldier_s2/eyewear_gate.py`). A chin strap that is one wide flat ribbon in front of the ear reads as a plank: build the four straps (front, rear, buckle under the ear, jaw strap to a chin cup), each 20 to 25 mm wide on the skin, and lift it only where it crosses the eyewear arm. A coat hem that ends a hand's width under the belt and the carrier reads as a separate flared band: tuck it under the belt, or let it hang on the hips.
- **Realism:** Whether it would pass as the subject at game-camera distance — both dressed AND bare (when slots are removable).

## Write the fault list

One line per fault, worst first:

`region | fault | severity (high, med or low) | proposed edit`

For example: `shoulders | arm cylinders intersect torso wall with floating deltoid blobs | high | fuse torso, deltoids and arms with voxel_remesh union, sculpt clavicle/deltoid/pec transition, then retopo`.

- **Never write an optimistic checkpoint note that contradicts the renders.** Describe what the pixels actually show.
- **End of a stage:** run every step in [GATES.md](GATES.md) before you report the stage as done: calibrate each check on the visible fault, render at grazing angles, show before/after pairs, and check the list of faults seen before.
- **Stage gate:** Do not advance from bare body to clothing, rigging, or subdivision while any `high` bare-body fault remains open or `evaluate {body: ...}` fails. Feed the high faults into the next round. If the critique and the score disagree, say so in the round log.
