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
5. Keep the change if the score rose, or if it fell slightly but the critique improved. Otherwise undo it. A score only decides keep-or-revert for this one change; it never says the mesh is good. Render and critique (`mesh-critique`) every round anyway.
6. Log the round: number, intent, calls, IoU per view and region, and the screenshot path.

## What moves the score

- Proportions first: scale the main mass per axis about a pivot, and extrude the big secondary masses (the neck from a skull). On a sphere-to-head start, this took front IoU from 0.51 to 0.91 and side from 0.59 to 0.84 in two rounds.
- Then profile features with small `brush grab` strokes (radius 0.02 to 0.04 head units) in the side window: brow, nose, lips, chin, under the jaw.
- **Read the zoomed overlap before a width fix.** "The face looks wide" in a render is not where it is too wide. In head round 4, narrowing the whole lower face lost 0.017 front IoU; the head-zoom overlap showed red only at the temples and jaw corners and green at the ears, and narrowing just those bands (and adding ears) took front IoU from 0.933 to 0.943.
- **Ears and other side masses:** grab from the side with `project: {"yaw": 90}` and `mirror: "x"`, with the path drawn outside the head (x 0.2): each dab lands on the side of the head. `probe` with `yaw: 90` finds the spot first.
- Several grab strokes at one spot stack into a beak. Check the zoomed PNG after each stroke.
- **Jagged detail carved on a coarser level can't be smoothed away.** After a sculpt level is raised, lids carved on the old level show a ripple, and a light smooth blurs the lids before it removes the ripple (round 4: gradient_ncc 0.290 to 0.273). Recarve the feature on the current level instead, then smooth lightly.
- **Smooth after each group of grab or draw strokes.** A broad grab leaves a crescent ring at its edge, and a draw followed by a low-level move can leave a thin flange (a lip that sticks out like a shelf). End every group with a `brush_stroke` of kind `smooth`, strength 0.5 to 0.8, along the same path. In head rerun 2 that one stroke fixed both faults and raised the profile IoU.

## Place features from the drawing, then check details

The reference is concept art: inspiration, not a template. Don't chase pixel IoU past the proportions.

- Read feature heights off the drawing (eye line, nose base, mouth, chin), ignoring guide lines and dimension marks; a side view's profile landmarks (brow, nose tip, lips, chin) are what `grade` reads into a reference record when you pass `drawing` (a path, or a reference image already on the mesh), and put each feature at its height on the low level before carving it. When several features are off the same way, the face is too short or too long: fix that on the low level (`multires_level low`, move the lower face with a proportional radius) and let the carving follow. In head rerun 2 that one move added 0.07 to the profile IoU, more than any carving round.
- The image landmark detector (`reference_detail` landmarks) is dropped from grading: it put eyes on a hairline and missed rows by over half a figure height. Don't move a feature by its `delta_world`.
- Gate each region on gross form first (`outline_fit`: overlap and width, height and thickness against the traced outline). Never tick a detail while that region's form check is off. Then work down the region's detail checklist from the drawing: for a face, brow ridge and arch, lid crease and almond, nostril wings, cupid's bow and philtrum, ear helix, antihelix and lobe; for hard surface, seams, rivets, bevels and greebles. A `details` grade check says whether each is present; a close-up render (`mesh-critique`) says whether it reads like the drawing.

## Know the surface before you stroke

`brush_stroke` snaps each dab to the nearest surface point by default. Nearest is not "behind the point as seen from the front": in head round 3, eye strokes drawn at z 0.11 snapped onto the side of the nose, because the eye surface was really at z 0.08, and the crease pulled the nose into spikes. Before carving a feature, `probe` it: `{"command": "probe", "at": [0.027, -0.004]}` returns the front surface point there. Or draw the stroke with `project: {"yaw": 0}` so each dab lands on the surface seen from the front, not the nearest one. Deep sockets are deeper than they look.

## Sculpting detail

- Block out proportions on the low mesh first. Then `multires_add` with 2 or 3 levels, and carve on the high level with `brush_stroke` along short paths, with a seed. For paired features (eyes, brows, nostrils, ears, cheekbones), stroke one side with `mirror: "x"`. Don't mirror a stroke that already crosses the middle, such as the mouth line: near the middle it would carve twice. Go back to `multires_level low` for proportion fixes: the carved detail follows.
- A topology edit on the low level (extrude, loop cut) blocks the way back up. Finish topology before you add the level.

## Which grade checks to trust

`grade` with a pack (`grade_packs` lists them) runs validated checks on named regions and says how far each is trusted. Pass `drawing` to fill the reference record from a reference image, or pass the record as `reference`. Act only on checks marked trusted in the reply, and only for what they claim: `silhouette_*` for the whole-figure outline, `outline_fit` (`mouth_form`, `panel_form` and any region you give an outline) for that region's gross form, `details` checklists for whether listed details are present (ticks count only when that region's `outline_fit` passes), `lid_coverage`, `lips_attached` and `eye_loops` for structure, `chin_projection` for the chin, `eye_line` and `mouth_line` for feature heights, `profile` for midline landmarks. Proportion and profile checks hold the mesh to numbers read off your reference, not a canon. Surface relief claims only fine relief (strokes, bands, lumps up to about 3% of the mesh across); a broad dent or bulge is form, so judge it on the silhouette, profile and `outline_fit`. A passing grade never replaces the critique. Trust comes from labelled controls and injected faults (`docs/systems/mesh-grading.md`).

## Limits

A silhouette can't see eyes or a mouth in a front view, or anything else inside the outline. Silhouette IoU barely moves while you carve them; score them with `reference_detail` in a zoomed window (gradient_ncc up, detail_ratio toward 1) and check with `mesh-critique`.
