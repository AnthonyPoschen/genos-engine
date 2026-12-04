---
name: mesh-critique
description: Use to judge your own mesh renders without a reference. Render full-body views and zoomed regions, then write a compact fault list (region, fault, severity) covering anatomy, artefacts and realism, which feeds the next round's edits alongside the metrics.
---

# Critiquing your own renders

Metrics miss whether a face reads as a face. Look at the picture as a modeller would, and write down what is wrong.

## Render

- `render_view` gives a shaded grey-clay image at 768 px or more. Render the full figure at yaw 0, 90, 180 and 35 (three-quarter), then zoom with `center` and `extent` on the face, the hands and the feet. For a head 0.2 units tall, an extent of 0.08 fills the image with the face.
- Zoom example, the face of a head whose front surface is near z 0.11:

  ```json
  {"command": "render_view", "yaw": 0, "center": [0, -0.04, 0.06], "extent": 0.09, "size": 384, "png": "face0.png"}
  ```

  Repeat at yaw 35 and 90 for the three-quarter view and the profile. There is no `box` field: zoom is `center` plus `extent`, half the image height in world units.
- Write every render to a new file name (add the round, for example `r3-6-face0.png`). An image viewer or tool that read a path once may show the cached old image when you read the same path again; in head round 3 that made a changed mesh look unchanged.
- A non-zero `backfacing` in the reply means flipped faces in view.
- `selection_inspect` with `png` is for checking a selection, not form: its wireframe hides the eye sockets.

## Look for

- **Anatomy:** proportions (head to body, limb lengths, the eye line halfway down the head, the ears between the brow and the nose base), joint placement, and whether the face reads as a face (brow, eye sockets, nose, mouth, jaw, ears).
- **Artefacts:** pinching where strokes stacked, spikes, faceting from too little resolution, sharp shelves where parts join, stretched UVs, and clothing poking through.
- **Realism:** whether it would pass as the subject at game-camera distance.

## Write the fault list

One line per fault, worst first:

`region | fault | severity (high, med or low) | proposed edit`

For example: `chin | wedge-shaped beak from stacked grabs | high | brush smooth r 0.03, then grab back 0.01`.

Feed the high faults into the next round. If the critique and the score disagree, say so in the round log, and trust the critique: the scores are validated only for the narrow faults listed in `docs/systems/mesh-grading.md`, and the old ones (`reference_score`, `reference_detail`, `surface_quality`) stayed high while heads got worse.

## Close-up detail checklist

Work region by region against the reference drawing (ignore its guide lines and dimension marks). For each region, list the details the drawing shows and check each is present and reads right, not just "partly there":

- Face: brow ridge and arch, lid crease and almond opening (a lid is a fold with a margin, not a shell with a hole), nostril wings, cupid's bow and philtrum, ear helix, antihelix and lobe.
- Hard surface: panel seams, rivets and bolts, bevelled edges, greebles.

Render each region with `render_view`, `frame: "feature"` (center, radius) and `light: "studio"` from three angles (yaw -30, 0 and 30 off the way it faces), plus one from below for the jaw, neck and undersides. Side light makes relief read: square nostrils, ring ears, lid shells and soft seams show up there and not in a frontal headlight render. Write one fault line per missing or wrong detail. The `details` grade check confirms presence only; whether a detail looks like the drawing is your call.
