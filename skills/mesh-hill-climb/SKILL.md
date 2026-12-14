---
name: mesh-hill-climb
description: Use when improving a mesh in rounds against reference silhouettes. Score the whole figure and zoomed regions, read the per-band missing and excess pixels, make one intent per round, keep it or undo it, and log each round's scores and screenshot.
---

# Hill-climbing a mesh against references

## Try, score, keep or revert

Save a `checkpoint` before the edit and another after scoring it. Give each a unique `name`, a `note` with the tool, parameters and intent, and the same kind of `score`. Reusing a name replaces that checkpoint. If you reject the edit, use `checkpoint_revert` with the parent's name. The next checkpoint branches from there. Save `checkpoint_list` in the retro for the parent, note, score and delta of each trial.

`checkpoint_revert` restores the mesh but keeps the current references and regions. Mark details `reads` only after you keep the edit. After a revert, check the region with `{"command":"region_list","name":"head"}`. A brow marked `reads` during a rejected trial still says `reads`. Reset that mark with `{"command":"region_tick","name":"head","detail":"brow","status":"todo","note":""}` and inspect the restored brow with `focus`. If the crop or reference changed, restore the original framing and rescore both versions.

## Which evaluator, when

Metrics are tools, not gates. Pick the ones that can see the fault you are fixing:

- **Silhouette (`reference_score`) for proportions only.** It stayed at about 0.94 while every facial feature got worse; it can't see anything inside the outline.
- **`reference_detail` for features:** landmarks for heights, gradient_ncc and detail_ratio in a zoomed window for carving.
- **`surface_quality` for smoothness, opted in per asset or region.** Organic profile on skin; hard_surface (or an exclusion mask) where creases are meant. Its band check looks for stroke bands at a larger scale than its ripple check; per-step Taubin low-passing alone was blind to the h2 head's banding. Run the band check at the surface stage, not on a block-out: at its default scale a face's stack of brow, socket, cheekbone and mouth is itself alternating relief, and the e2 block-out head reported 3 bands, still 1 with the face masked (`skip_masked`) and 4 at band_scale 0.02. Scope it to broad surfaces (cranium, cheeks, a car's panels, a trunk) with `part`, `exclude` or the mask.
- **Your own eyes, always.** Never accept a round on scores alone: look at 35° and 90° raking renders and close-ups (`render_view frame feature`) next to photo crops of the same feature.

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
- **Read the zoomed overlap before a width fix.** "The face looks wide" in a render is not where it is too wide. In head round 4, narrowing the whole lower face lost 0.017 front IoU; the head-zoom overlap showed red only at the temples and jaw corners and green at the ears, and narrowing just those bands (and adding ears) took front IoU from 0.933 to 0.943.
- **Ears and other side masses:** grab from the side with `project: {"yaw": 90}` and `mirror: "x"`, with the path drawn outside the head (x 0.2): each dab lands on the side of the head. `probe` with `yaw: 90` finds the spot first.
- Several grab strokes at one spot stack into a beak. Check the zoomed PNG after each stroke.
- **Jagged detail carved on a coarser level can't be smoothed away.** After a sculpt level is raised, lids carved on the old level show a ripple, and a light smooth blurs the lids before it removes the ripple (round 4: gradient_ncc 0.290 to 0.273). Recarve the feature on the current level instead, then smooth lightly.
- **Smooth after each group of grab or draw strokes.** A broad grab leaves a crescent ring at its edge, and a draw followed by a low-level move can leave a thin flange (a lip that sticks out like a shelf). End every group with a `brush_stroke` of kind `smooth`, strength 0.5 to 0.8, along the same path. In head rerun 2 that one stroke fixed both faults and raised the profile IoU.

## Check landmarks before carving

Before the first carve and after any proportion change, run `reference_detail` on the front view in a face window (for a head-and-neck sheet, `[-0.3, 0.4, 0.3, 1.0]`) and read `landmarks`: the eyes, nose base, mouth and chin heights in the reference and the mesh. `delta` above 0 means the mesh's feature sits too high, and `delta_world` is how far to move it.

- Put each feature at the reference's height before carving it. When several deltas share a sign, the face is too short or too long: fix that on the low level (`multires_level low`, move the lower face with a proportional radius) and let the carving follow. In head rerun 2 that one low-level move added 0.07 to the profile IoU, more than any carving round.
- A landmark with a strength under about 0.03 is a guess. On a mesh that has no carved mouth yet, carve a light crease at the reference's height first, then read the landmark again.

## Know the surface before you stroke

`brush_stroke` snaps each dab to the nearest surface point by default. Nearest is not "behind the point as seen from the front": in head round 3, eye strokes drawn at z 0.11 snapped onto the side of the nose, because the eye surface was really at z 0.08, and the crease pulled the nose into spikes. Before carving a feature, `probe` it: `{"command": "probe", "at": [0.027, -0.004]}` returns the front surface point there. Or draw the stroke with `project: {"yaw": 0}` so each dab lands on the surface seen from the front, not the nearest one. Deep sockets are deeper than they look.

## Sculpting detail

- Block out proportions on the low mesh first. Then `multires_add` with 2 or 3 levels, and carve on the high level with `brush_stroke` along short paths, with a seed. For paired features (eyes, brows, nostrils, ears, cheekbones), stroke one side with `mirror: "x"`. Don't mirror a stroke that already crosses the middle, such as the mouth line: near the middle it would carve twice. Go back to `multires_level low` for proportion fixes: the carved detail follows.
- A topology edit on the low level (a new part, an extrude, a loop cut) rebuilds the sculpt level and reprojects the detail; new faces and the ring beside an edit start unsculpted. Still finish topology first when you can.

## Limits

A silhouette can't see eyes or a mouth in a front view, or anything else inside the outline. Silhouette IoU barely moves while you carve them; score them with `reference_detail` in a zoomed window (gradient_ncc up, detail_ratio toward 1) and check with `mesh-critique`.
