---
name: mesh-hill-climb
description: Use when improving a mesh in rounds against reference silhouettes. Score the whole figure and zoomed regions, read the per-band missing and excess pixels, make one intent per round, keep it or undo it, and log each round's scores and screenshot.
---

# Hill-climbing a mesh against references

## Score

`reference_score` with `name`, an optional `part`, `window`, `rows`, `bands` and `png`.

- Both silhouettes are scaled to figure height: feet or neck cut at `v = 0`, the top at `v = 1`, centred at `u = 0`. The default window is the whole figure.
- A zoomed `window: [u0, v0, u1, v1]` scores one region. For a side-view face profile on a head-and-neck sheet, try `[-0.55, 0.35, -0.05, 0.85]`. Zoom on the head, hands and boots of a full figure the same way.
- Each band reports `missing` (the reference has it and the mesh doesn't: grow there) and `excess` (shrink there). The PNG shows grey for both, green for missing and red for excess.

## One round

1. Read the worst bands in each view and look at the overlap PNG.
2. Choose one intent, for example "move the neck back", "narrow the cranium" or "pull the chin in".
3. Send it as one batch, so one undo takes it back.
4. Rescore the whole figure and the zoomed regions.
5. Keep the change if the score rose, or if it fell slightly but the critique improved. Otherwise undo it.
6. Log the round: number, intent, calls, IoU per view and region, and the screenshot path.

## What moves the score

- Proportions first: scale the main mass per axis about a pivot, and extrude the big secondary masses (the neck from a skull). On a sphere-to-head start, this took front IoU from 0.51 to 0.91 and side from 0.59 to 0.84 in two rounds.
- Then profile features with small `brush grab` strokes (radius 0.02 to 0.04 head units) in the side window: brow, nose, lips, chin, under the jaw.
- Several grab strokes at one spot stack into a beak. Check the zoomed PNG after each stroke, and use `brush smooth` on the region.

## Sculpting detail

- Block out proportions on the low mesh first. Then `multires_add` with 2 or 3 levels, and carve on the high level with `brush_stroke` along short paths, with a seed. Go back to `multires_level low` for proportion fixes: the carved detail follows.
- A topology edit on the low level (extrude, loop cut) blocks the way back up. Finish topology before you add the level.

## Limits

A silhouette can't see eyes or a mouth in a front view, or anything else inside the outline. Silhouette IoU barely moves while you carve them; score them with `reference_detail` in a zoomed window (gradient_ncc up, detail_ratio toward 1) and check with `mesh-critique`.
