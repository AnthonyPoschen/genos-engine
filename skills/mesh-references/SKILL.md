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

## Load and check

- `reference_set` with `name`, `view` (`front` or `side`), `path`, `crop: [x, y, w, h]`, `tolerance` (try 60 on chroma green, 14 to 24 on a plain backdrop), `open` (pixels of guide line to drop), `source` and `licence`. The reply gives the cut figure's width, height and filled pixels.
- Check `height` against what you expect. Views cut from one sheet should be within a few pixels of each other.
- `reference_check` lists views from one sheet whose heights disagree, and a neck landmark that disagrees across views. Fix the crop or regenerate before you score.
- Score the bare primitive once and look at the overlap PNG. Holes or a straight cut edge in the grey mean the reference is wrong, not the mesh.
