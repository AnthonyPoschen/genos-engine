---
name: mesh-references
description: Use when a mesh needs front or side references to align and score against. Get them from the user, a licence-safe source, or a generated orthographic sheet. Check the views agree and record each image's source and licence.
---

# Getting reference images

Alignment and scoring take their input from this step. A bad reference makes every later score lie, so check the references before you trust them.

## Where references come from, in order

1. **The user.** Use what they supplied. Record `source: user` and `licence: user-supplied`.
2. **A licence-safe search.** Public domain, CC0, or CC-BY with the attribution recorded. Record the page URL as the source and the licence by name. Skip any image whose licence you can't confirm.
3. **A generated sheet.** Generate front and side orthographic views from a text brief. Record `source: generated: <brief>` and `licence: own (generated for this project)`.

## A brief that cuts out cleanly

- Ask for a flat, uniform, saturated chroma-green background with no gradient, vignette or shadow. A grey studio backdrop fails: generated backdrops fade from corner to corner, and clay shading matches the grey, so the figure leaks into the background.
- Ask for both views at the same scale, with the top and bottom of the subject on the same lines, the cut (a neck, the feet) at the same height in both, orthographic, with no text or guide lines.
- Check the saved file's real pixel size before choosing crops. A sheet shown at 1024 px wide may be saved at 1280, and a crop measured on the preview cuts off the neck.

## One subject, one matched set (reference selection)

Surface detail belongs to one subject at one age. A person's wrinkles, bags and folds, or an object's dents, scratches and wear, come with that subject; mixing references from different subjects blends their ages and leaves creases nobody owns (a lip-corner crease or a deep brow furrow that no single face has).

1. **Pick one primary set.** Prefer a *matched* front and side pair of one subject, shot in one session: same camera, scale and lighting, neutral pose or expression, bare head, nothing across the feature (no hat over the brows, no hand, no moustache over the lips), the age and build you want the model to be. Official identification photographs (booking or inmate photographs held by a government archive) are often public domain and give exactly this; check the record's licence page rather than trusting a caption, and record `source` and `licence` on the reference. Reject pairs where the front and side differ in expression (one smiling), pose or scale.
2. **Record the subject.** Use `subject_set` with `age` (a string), `build`, `primary_ref` (front and side files, comma separated), `source` and `licence`. Give each subject distinct filenames, such as `A-front.png` and `B-front.png`. Check the full paths yourself. `region_set` compares filenames only. With `A/front.png` in `primary_ref`, it reports `reference_is_primary: true` even for `B/front.png`.
3. **Every feature target comes from the primary set.** Outlines for `outline_trace`, `outline_patch` and `outline_fit`, the gross proportions, and the checklist details all read from it.
4. **Secondary references are structure only.** Another subject may inform age-independent structure (bone landmarks, how a lid or a hatch is built, proportions between landmarks) when the primary set is silent, and the region says so with `structure_only: true`. Never copy surface creases, folds, bags, sag, scars or wear from it.
5. **Age- and wear-dependent detail is a separate late layer.** Wrinkles, folds, bags, sag, crow's feet, pores, and on hard surfaces dents, scratches, scuffs, chips and rust are added at the end as a deliberate detail pass from the primary set, after gross form, features and the gate are done. `region_set` lists such detail names in `late_layer`; do not tick or sculpt them early, and do not let them arrive by accident through a smoothed, widened or projected feature.
6. **When a crease appears, find its source.** Compare it with the primary set before fixing it: if the primary subject has no such crease, the cause is an edit or an old secondary reference, not the target.

## Load and check

- `reference_set` with `name`, `view` (`front` or `side`), `path`, `crop: [x, y, w, h]`, `tolerance` (try 60 on chroma green, 14 to 24 on a plain backdrop), `open` (pixels of guide line to drop), `source` and `licence`. The reply gives the cut figure's width, height and filled pixels.
- For a +Z forward subject, `side` looks from +X. Screen right is −Z. If the source faces right, use `"mirror":true` on `reference_set`. Check the nose and toes in the overlap before editing.
- Check `height` against what you expect. Views cut from one sheet should be within a few pixels of each other.
- Check `filled` against `width × height`. Pose and clothing affect the fraction. A good full-length uniform mask filled 53% of its tight crop. On old engraved plates (Richer, Gray) the paper texture is as dark as the shading, and the cut filled 67 % of the crop at `tolerance` 20 and the outline held the backdrop: `reference_score` then gave an IoU of 0.53 on a body inside every landmark range. Do not gate on that IoU. Measure widths and depths at landmark heights instead (see `humanoid/MESH.md`), or make a clean mask image first.
- Run `{"command":"reference_check"}`. Check that `references` contains the intended `front` and `side` views with their sources and licences. Even an empty list returns `consistent: true`. The check compares neck heights across views and pixel heights only for views from the same file. Resolve any `problems` before scoring.
- Score the bare primitive once and look at the overlap PNG. Holes or a straight cut edge in the grey mean the reference is wrong, not the mesh.
