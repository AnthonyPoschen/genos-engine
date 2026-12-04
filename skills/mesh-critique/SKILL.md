---
name: mesh-critique
description: Use to judge your own mesh renders without a reference. Render full-body views and zoomed regions, then write a compact fault list (region, fault, severity) covering anatomy, artefacts and realism, which feeds the next round's edits alongside the metrics.
---

# Critiquing your own renders

Metrics miss whether a face reads as a face. Look at the picture as a modeller would, and write down what is wrong.

## Render

- Use `selection_inspect` with `png` for front, side and top views. Clear the selection first so nothing is tinted.
- Render zoomed regions too: the face, hands and feet (or boots). A 256 px view of a whole head hides eye sockets behind the wireframe.

## Look for

- **Anatomy:** proportions (head to body, limb lengths, the eye line halfway down the head, the ears between the brow and the nose base), joint placement, and whether the face reads as a face (brow, eye sockets, nose, mouth, jaw, ears).
- **Artefacts:** pinching where strokes stacked, spikes, faceting from too little resolution, sharp shelves where parts join, stretched UVs, and clothing poking through.
- **Realism:** whether it would pass as the subject at game-camera distance.

## Write the fault list

One line per fault, worst first:

`region | fault | severity (high, med or low) | proposed edit`

For example: `chin | wedge-shaped beak from stacked grabs | high | brush smooth r 0.03, then grab back 0.01`.

Feed the high faults into the next round. If the critique and the score disagree, say so in the round log.
