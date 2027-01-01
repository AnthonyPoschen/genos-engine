---
name: mesh-editing
description: Load before any genos-engine mesh session (mesh.doc_open, mesh.doc_command, mesh.doc_undo). Covers the select, inspect, act and evaluate loop, selection pitfalls, batching and undo, and when to use live edits or a reproducible source build.
---

# Editing meshes through the genos MCP tools

The mesh tools are a deterministic modelling kit. You work the way an artist works in Blender's edit mode: look, select, change, then check. Each command is journaled, so a session can be replayed and undone.

When to use each command, when not to, and how overlapping tools differ, is in [TOOLS.md](TOOLS.md).

## Start a session

- Load all the mesh skills before the first call: this one, `mesh-hill-climb`, `mesh-critique` and `mesh-references`. For a weapon or another machined prop, load `hard-surface-weapons` too. Skipping one costs calls: in head rerun 2, `mesh-critique` wasn't loaded and a `render_view` call guessed a field that doesn't exist.
- Prefer [project MCP](../../docs/systems/project-server.md#edit-a-mesh) for native edits.
  Select the checkout and include `selection_id` on every mesh call.
  Call `mesh.native_help` with only `selection_id` for all commands by task
  and a starter batch. Pass `query` for details. Use `mesh.doc_command` to
  batch an edit. Use the mesh revision for `expect_revision`. Save
  before disconnecting. If the tool list is stale, reconnect the bridge.
- For standalone workbench sessions or live placement, run the server headless: `genos-mesh --headless --mcp-port PORT --out DIR`. Call `initialize` and send its `Mcp-Session-Id` header on every later call. A restart gives a new session id and loses open documents, because documents live in memory.
- `mesh.doc_open` with `native.primitive` (cuboid, cylinder, uv_sphere, grid, lathe, loft, prism) or `native.import`. Start with the resolution you will need. A 24 by 16 sphere has three or four vertices across a nose. Sculpting needs 64 by 48 or a subdivided level.
- Check the document kind first. `mesh_commands` describes the workbench. For native edits, read the `mesh.doc_command` description and [TOOLS.md](TOOLS.md). For example, select a native part with `{"command":"select","by":"part","name":"coat"}`.

## The loop: define groups, edit within them, check

Groups are ad hoc and task-driven: define whatever groups the current edit needs, name them for that job, and drop them when you are done. They are not a fixed anatomy taxonomy. They may overlap and nest, each vertex carries a weight 0..1, and they are saved with the document.

1. **Define groups.** `group op: set` (or add, subtract, intersect) from a selection, a part, another group, a geodesic ball, the inside of a loop, a sphere, a box, or ids. A reference outline is `select by: outline` then assign the selection. Soften a border (`soften`) when the edit should fade; `cleanup` drops stray islands.
2. **Lock and edit within them.** `group op: lock` makes the named groups the active set: every other vertex is kernel-locked (bit-identical after the command, or the whole edit is refused). A single command can also take `within` (a group name or a list of names). Falloff and smoothing cannot leak past a weight of 0. Then select and act as usual: move, scale, rotate, extrude, inset, bevel, loop cut, bridge, fill, shrink or fatten, smooth, or a brush.
3. **Check.** `group op: info` reports size, bbox, border length and jaggedness, overlaps, connected components and islands (or, on a mirrored group, pair-match max and p95). `render_view` `groups: true` (or a list of names) colours the groups with a legend. Then rescore (see `mesh-hill-climb`), render, critique (see `mesh-critique`), and keep the change or undo it.

Connected features: edit inside the group, then `group op: stitch` (or `select_smooth tangential: true` on the border strip) to re-even spacing at the join without flattening the form. Separate parts: place the part, `select by: hidden_by` to find the skin it hides, delete those faces, and join at a clean root.

**Mirrors.** Use live mirror (`group op: live_mirror`) for block-out and topology: one half is authored, the other is derived, read-only and always exact; `group op: apply` makes both halves ordinary geometry. Use symmetric editing (`group op: mirror` on a group) for detail on real geometry: an edit applies to both sides, and if a partner is locked or unmatched the whole edit is refused, nothing applied, with the vertices listed. Add asymmetry last, after `apply` or with the mirror flag off.

A sculpt mask and `selection_save` still exist (session or one scalar). They do not enforce a lock on other commands; groups do.

For a soft body, [review the deformation across all animations](../mesh-critique/GATES.md#soft-bodies-in-motion)
after changing topology, weights, shapes or motion. Save a baseline before
editing so you can tell a moving crease from a fault in the bind mesh.
Plan the closing and stretching surfaces while laying out the cage.
Reserve continuous rows on both sides of the contact line. Test the
bound surface through the range of motion before committing to a bake
or fitting a layer over it. Repeat on the saved result.

## Thin attached features: ears, flaps

Recipe proven on the ear1 benchmark (`/workspace/ge-live/ear/RESULT.md`):
1. Build the flap as its own sheet: `add_primitive` (half uv_sphere), `loop_to_outline` with `relax` onto the reference outline, `select_shear` for flare, proportional `select_move` for cupping, `select_solidify` for thickness. Never cap a plate onto a full ring cut in the head (every rim fuses: a blob).
2. Join only at the root: delete a patch on the flap's back and a matching hole in the head, then `loop_bridge`.
3. Resolution first: `select_subdivide` to about 2 mm before a rolled rim and about 1 mm before fine folds, then `layer_along` (probe the path points first), then taubin to remove ledges.
4. Scale the whole part about a root pivot to hit the reference size.
5. Make the seam regular: delete the band, `select_extrude` each hole loop a hair and `select_scale` it inward to get a clean ring of equal count on each side (the irregular staircase poles stay one ring out), `select_tris_to_quads` on any tri fan next to the seam, then `loop_bridge` the two rings (equal counts, no resample). `pole_report`'s list stops at 40: read `poles_on_border`.
6. Clean the join: taubin on the band, then `select_smooth_curve` (0.5, 25-30) on each bridge loop, last. Isolate bridge loops with `select by ids` (edges); `select by loop` stops at poles.
7. Before a local cleanup (mastoid crease, behind-ear skin), define a group for just that strip, lock it, and relax with `select_smooth tangential` so the ear and the rest of the head stay put. Check `group op: info` and a wire close-up.
8. Measure, don't eyeball: `pole_report`, `loop_report`, `feature_compare`, a wire close-up, and a numeric rim-to-head gap per sector.

## Selection pitfalls seen in live sessions

- **Selecting by normal catches more than you meant.** "Faces facing up" on a body also takes the tops of the arms and shoulders. Intersect the normal selection with a box around the region you meant: `op: intersect`.
- **An extruded cap is a dome, not a flat ring.** After `select_extrude` on a sphere's cap, a box just under the cut picks only the inner vertices. Inspect the bounds, then widen the box to the whole moved cap.
- **Scaling the end of a tube tapers the whole tube.** Flaring a neck base by scaling the bottom cap slopes every wall up to the next ring. Pull the cap back first, then extrude a short new segment and scale that, so the flare stays at the end.
- **Box limits are in world units.** Read the current bounds from the last reply. Don't reuse numbers from a mesh at another scale.
- **The selection persists between calls.** A `brush` with a selection only touches the selection. Use `select by none` before free strokes.
- **A box crosses parts.** A box around a new primitive also takes the faces of whatever it touches (shoulder straps took neck faces, a helmet mount took helmet faces). Select a new primitive by the first face id in the `add_primitive` reply, then `select by linked`.
- **`select_extrude` normalises `direction`.** `distance` is the length. A direction of `[1, 0, 0]` with `distance: 1` moves one metre.
- **`select_extrude_steps` `taper` applies per step.** It compounds: 0.62 over six steps ends at 0.06, a point. Use about 0.9 per step for a limb.

## Check where the loops go

Start with a sparse cage. Trace the loops around an opening and follow
them out to the surrounding surface. Mark where three or five edges
meet. Check whether they fall on a silhouette, highlight, moving fold
or broad quiet surface. A regular grid can still funnel long quads
into the corners. Inspect flat shading and the unsmoothed wire first.

Use the [quad flow audit](../../docs/systems/mesh-kernel.md#audit-edge-flow-across-assets)
on the whole mesh and on a box around each suspect corner. Compare
density and angles at matching camera scale. Keep a support row when
removing it changes a measured rim, a highlight, a contact or a moving
seal. Spend fewer segments behind a rim unless an underside view
exposes the loss. Inspect the same crop at the intended subdivision.

On a rigid part measure the profile, rim width and depth separately.
On moving skin replay the extremes and transitions. Check edge length
ratios and adjacent face turns together. A low sliver count cannot
establish either result. Use the pose option only on identical topology.

## Structure first, surface last

Head round 9's retro (`docs/systems/mesh-kernel.md` and the r9 root-cause list) found that tool calls diverged from intent mostly because structure was sculpted rather than modelled. The rules:

- **Block out with mesh ops, not brushes.** Masses, proportions, sockets, the jaw angle, the neck and feature placement are `select_move`, `select_scale`, `select_rotate` with `proportional`, `select_extrude`, `select_inset` with `region: true`, `select_cast` shape `cylinder`, `select_shrinkwrap` and loop cuts on a low mesh with edge loops where the features go. Brushes are for surface detail only. If a brush moves anything by more than about 5% of the object's size, it is doing structure: stop and use a mesh op.
- **Features are parts or cut-and-bridged openings, not bumps.** An eye is an eyeball part plus a skin opening whose rim (`select` `by: boundary`, saved with `selection_save`) is shaped and shrinkwrapped onto it with `falloff`. A mouth is a line cut into the skin with the lips pulled from the skin around it. Don't add floating spheres or blocks for features the skin should form.
- **Check the block-out before any multires.** Front, side and 3/4 renders against photo references (`mesh-references`), plus `reference_score` overlays. A silhouette that doesn't read as the subject won't be rescued by sculpting.
- **Structure before openings.** An opening (a nostril, a vent, an exhaust, a knot hole, a socket) sits on a surface that already faces the way the opening points. Build that surface first as structure: a downward-facing underside, a flat end cap, a rear panel. If the profile only has a long slope there, an opening cut into it faces the wrong way, whatever the tool.
- **Pick an opening's faces by normal, not by a probe.** A front `probe` returns the surface facing the camera, which is often the wrong side of a corner. Select with `by: normal`, `direction` set to the opening direction and `angle` about 35, then `op: intersect` with a sphere or box around the region. Read the reply's `normal` before you inset: if it doesn't point the opening's way, the structure is missing. Fix that first.
- **Check an opening from its own side.** Take a feature close-up looking into the opening, plus one from the main view. An opening meant to face down shouldn't read as a hole from the front.
- **Verify automatic landmarks before acting on them.** A detector's landmark delta is a hint. Compare it with the photos and the subject's standard proportions before moving a feature by it.
- **Block a feature out from its outline first, then sculpt.** When a feature's shape is wrong (lips that are a boxy slot, a hard philtrum bar, a flat brow, a square eye), moving points by a millimetre won't fix it. Re-block it:
  1. Register the region's reference so it lines up with the mesh: `region_set` `crop` until the feature sits where the mesh's does in `focus`. Anchor the scale on neighbours the mesh already has right, not on the wrong feature itself.
  2. Pick rough points on the reference, then `outline_snap` them (`region`, `points` in the image's pixels, `search` in pixels, `closed`, `png` to check yellow rough over red snapped): each point moves along its normal to the strongest luminance edge, and the reply gives each shift and edge strength (0 where no edge was in reach, so check those by eye). Feed the snapped points to `outline_trace`, `outline_patch`, `outline_fit` and `select by outline`. Then trace the outline on the reference with `outline_trace` (`region`, points in the image's own pixels, `mirror` for a symmetric feature, `png` to check the red trace over the render and the reference).
  3. Lay it with `outline_patch` (`region`, the same points): `parting` for lips, lids or a panel split (rings close onto a sunk line; `taper: false` for a groove such as a philtrum), `open` for an opening, or a centre for a dome. Give `depth` so only the old faces just behind the outline go.
  4. Smooth the new patch with `select_smooth` (`relax`, then `taubin`, with `fade`), then gate it.
  5. Only then sculpt the details on the new loops (`layer_along`, `select_slide`, `select_loop_profile`).
  The parting line is saved as a feature line, so gate with `surface_quality` `exclude_intended: true`. Mark other deliberate creases with `feature_mark` so the check doesn't score them as damage. Lines you mark yourself count as intended, so mark only creases the reference shows.
- **Save before restarting the server.** Documents live in memory. `save` first, then `load` the saved file after the restart. That resumes the same document; it isn't rebuilding it.
- **One file per asset.** Document `soldier` saves only to `soldier.json` (in any folder); another file name is refused. Never save a copy such as `soldier.pre-cull.json` before a risky step: take a `checkpoint` instead, and `checkpoint_revert` to go back. The checkpoints are inside the file, so a person sees one soldier.
- **Subdivide where detail goes.** Before cutting a feature, `select_subdivide` the patch around it, so the rim has enough vertices to take the shape (an eye opening needs about 16 rim vertices).

## Detail type to tool

`docs/systems/mesh-tool-coverage.md` lists the operators humans use to solve modelling problems, with what we have. Its section "What the missing and partial tools solve" says what each missing tool is for and which of our struggles it would have eased. Find the detail or problem below, use the tools we have, and when the right tool is one we lack, log it in the retro rather than faking the detail with many small moves. After the table, "How experts use these tools" has one reach-for line per operator and recipes for creases, pinching, poles, stretch, lumps, bevels and panel seams.

| Detail or problem | Use now | Would help (missing or partial) |
|---|---|---|
| Feature whose block-out is wrong (lips, eye, brow, vent, hatch) | `outline_trace` on the region's reference, then `outline_patch` (`parting`, `open` or centre) | |
| Opening (eye, mouth, nostril, vent) | `nostril_cut` (`center` on an underside, optional `facing`, `width_mm`, `length_mm`, `depth_mm`) for a small blind opening: it cuts the oval itself into the surface (the hole edge follows the oval at any mesh density), insets a rim ring and pushes the floor in, and refuses an oval that runs onto a surface facing another way; `outline_patch` `open` from a traced outline; or `select` by normal ∩ region, `select_inset` with `region: true`, `select_extrude` (`round_outline`), `select_outline_loop` + `select_loop_profile` for its rim | |
| Parting line (closed lips, lid line, panel gap) | `outline_patch` `parting` when re-blocking; `select_knife` with `points` along the line, and `depth` and `width` for a groove on existing faces; `select by path` with `snap` and `corridor` to pick a line | rip / edge split |
| Round a turn in an opening's rim where a strip or bridge meets it | `select_smooth_curve` with `boundary: true` (follow open edges only, so a rim vertex with an edge across the strip still moves) and `carry` (the skin within that reach follows the rim); a true hairpin (the loop reversing in one step) folds instead: re-split the bridged chain so its ends meet the rim in line | |
| Close a rim or edge onto a ball or part (lid margin, caruncle, cuff) | `select_push_toward` `{part}` with `offset`; extrude a rim segment first when the gap needs new faces | |
| Rim that varies (helix, lip border, arch lip, leaf edge) | `select` `by: loop` (or `select_outline_loop`), then `select_loop_profile` (`relative`, `toward`); `select_slide` to place a border or crease along the surface | directional select by path |
| Ridge, fold or crease (brow ridge, lid crease, philtrum) | `outline_patch` `parting` with `taper: false` for a groove between two ridges; `select_loop_profile` height on a loop, `brush_stroke` crease; `feature_mark` an intended crease; `select_smooth` with `fade` after | draw sharp; crease in shading and subdivision |
| Full soft mass or a rolled border (upper lip, vermilion roll, brow ridge, muscle) | `layer_along` (points, height, width, soft) for a strip along a line; `select_move` with `proportional` for a blob | clay |
| Long protrusion (lobe, horn, toe, branch) | `select_extrude` with `segments` and `taper`, `select_move` with `proportional` | snake hook, skin, curve to mesh |
| Gross form of a feature against its reference (too narrow, thin, wide) | lasso the feature (`select` `by: outline`), `outline_fit` (overlap and ratios against the traced outline, `png` overlay), then `select_scale` / `select_move` with `proportional` (and `follow` on single-layer skin) | surface-aware spread that ignores inner layers | Don't fit faces you lassoed with the same outline: the number is true by construction, and the reply says `circular` with a `warning` (`strict: true` refuses). Fit a `part` instead, with `visible: true` to count only what shows, or faces picked another way.
| Irregular region (a lip, a wrinkle, a panel) | `select` `by: outline` (lasso in the view: facing the camera and first hit, so walls behind an opening stay out) | |
| Crease or shelf after a scale on a curve | `follow` on the transform; or `select_shrinkwrap` / a depth move with falloff, then `select_smooth` `relax`; smooth last. See the recipes below. | Offset edge loop cut; Surface Smooth |
| Pinching at a corner or pole | move the pole onto a flatter area with `select_slide`, or recut the patch so loops circle the feature; then `select_smooth` `relax` | |
| Mass and proportion | `select_move` / `select_scale` / `select_rotate` with `proportional`, `select_shrinkwrap` | lattice / cage deform |
| Detail smaller than the faces (philtrum, rivet, pore) | check `focus`'s `mean_edge`, then `select_subdivide` the region | dyntopo, stamp / alpha |
| Faceting or stretched faces | `select_smooth` `relax` (evens spacing, keeps volume), then `select_subdivide` if faces are still too large; `taubin` with `scale` and `fade` for faceting | remesh, mark sharp / crease with subdivision surface, grid fill |
| Folds, spikes or slivers from many local edits (a zipper of notches along a seam) | `region_remesh` on the selected faces: splits, collapses, flips toward valence six and relaxes toward one edge `length` (0 = the region's mean); the region's border never moves; `protect` names saved selections (eye and mouth loops) whose faces stay out; `project: false` also smooths spikes out, the default keeps the surface; refuses a result with flat triangles; triangles out, `select_tris_to_quads` after | |
| Joining two parts (neck to jaw, ear to head, a lump into a rim corner) | `loop_bridge` (two boundary chains, open or closed, any counts: the shorter is split so pairs sit at the same place along both; `segments` rows; refuses chains that would twist; selection becomes the strip for `select_smooth`) | boolean union, merge by distance on a selection |
| Panel seam, rivet row, greeble | `select_knife` (`depth`, `width`) for the seam; stopgap `select_array` for rivets | rivets along a path, array along a curve, greeble scatter |
| Hard-surface edges | `select_bevel`; or two `select_loop_cut`s + `select_slide` as support loops (closer = sharper) | select sharp edges, Offset edge loop cut, weighted normals, bevel vertices |
| Round part from a profile (hub, wheel, barrel) | primitives + `select_loop_cuts` | spin / screw |

## How experts use these tools

The catalogue lists operators. This section is how expert modelers describe *when they reach for each one*, from the Blender manual, the Polycount topology wiki and threads, Topology Guides, and artist write-ups on BlenderArtists and Blender Stack Exchange. Sources are at the end. Commands below are our MCP names.

### Stages

Experts don't use every tool at every stage. The usual order, for a face, a hatch, a branch or a rivet row alike:

1. **Block-out.** Primitives, extrude, inset, loop cut, proportional move / scale / rotate (with `follow` on a curve), shrinkwrap, symmetrize, to-sphere / to-cylinder. Brushes are not for structure.
2. **Topology.** Loop cut, offset edge loops (`select_offset_loop_cut` on one edge: a support loop each side, `offset` a fraction or `distance` in world units; quad rings only), knife, knife project (`select_knife_project`: an outline from a view or a region's reference, cast onto the surface along the view and cut; `spacing` defaults to four edges, so the cut follows the curve in straight steps longer than a face), bridge, grid fill, dissolve, rip, slide, merge, inset, bevel. Loops follow the form; poles sit on flatter areas.
3. **Sculpt.** Clay or clay strips to build mass, grab / snake hook for large pulls, crease or draw sharp for lines, pinch to tighten, scrape / fill or flatten to plane off lumps.
4. **Smooth and polish, last.** Relax or Surface Smooth to even spacing or the surface *without flattening the form*. Laplacian smooth is only for small noise, and it shrinks volume. Never start a crease, shelf, pinch or lump fix with a wide smooth.

### Recipes for common defects

**Crease or shelf after scaling on a curved surface.** The crease is usually a shape step, not a wiring problem. World-space `select_scale` (without `follow`) moves the feature off the underlying curve, so the neighbours fold back sharply to meet it — lips that stay as proud as before after being widened, a panel that stands off a hull. A wide `select_smooth` only rounds that fold.

1. Checkpoint.
2. Put the form back on the curve. `select_scale` / `select_move` with `follow` wraps a spread on plain, single-layer skin (a cheek patch, a hull panel). Don't use it across relief or around an opening: on the lips it snapped the whole proportional zone back onto the old surface and undid a quarter of the spread and 40% of the vertical growth (diagnosed in the retro, `follow` stays local and faces the same way now but still pulls relief back). There, widen with plain scale, then fix depth with `select_shrinkwrap` / `select_shrink_fatten`. If the shelf is already there, `select_shrinkwrap` the moved verts onto a pre-edit copy of the surface with falloff and a small offset, or move the proud verts back in depth / `select_shrink_fatten` them inward, along the surface's normals, not a world axis (a world-axis move flattens a compound curve).
3. Check edge flow. Rings should *circle* the feature (a mouth, a hatch). A square grid at the corners pinches and reads as a crease. If the scale stretched or broke that flow, delete just that patch and refill with `outline_patch` or `loop_bridge` so the loops follow the outline. A 5-pole at a corner is fine if it sits slightly off the high-curvature border, not on it. Don't judge it by eye: select the feature's faces and run `pole_report` (`rings`, `reach`, `region` + `png` for the picture; `border: "features"` measures from marked feature lines, and `border: "outline"` with `outline` from a drawn border, because a lasso's edge is not the feature's edge). It lists every pole near the border with its valence and distance from it (`on_border` is the one to fix), and steps rings out and in from the border to check each keeps the border's loop count with no pinched vertex (`circles`). Red is the border, blue rings go out, teal go in; diamonds are poles (3 green, 5 yellow, 6+ magenta).
4. Even the spacing with `select_smooth` `relax` (keeps volume). Do not use plain Laplacian here.
5. Last, a light `select_smooth` `taubin` with `fade`, compared with the checkpoint and `surface_quality`; revert if it's worse.

**Pinching.** Usually a pole or a tight support loop on a curved area, or uneven segment spacing. Move the pole to a flatter neighbour with `select_slide`, or cut and refill so the support loops don't run out across the curve (`select_knife` rather than a full `select_loop_cut`). Then `select_smooth` `relax`, not a strong smooth.

**Poles (a vertex with 3 or 5 edges).** Needed to turn edge flow. They pinch under subdivision if they sit on high curvature, a highlight, or a deformation line (lid, lip border, knee). Place them on flatter areas (a cheek, a panel centre). Avoid 6+ poles. Plan the intersections in the block-out; moving a pole later means adding a loop on one side and removing one on the other.

**Stretched faces.** After a big scale or grab, faces become long and skinny and won't hold detail. `select_smooth` `relax` evens the spacing and keeps the form. If they're still too large, `select_subdivide` the region, then relax again. If the flow itself is wrong, delete the patch and refill with `select_fill` `grid: true` (quads; a plain `select_fill` makes one n-gon). Don't fix stretch with Laplacian smooth.

**Lumpy surfaces.** From stacked draw strokes or many small proportional moves. Plane the lumps off with `brush_stroke` `flatten` (experts use scrape / fill, which we lack), then `select_smooth` `taubin` with `scale` set to the lump wavelength and `fade`. If the lumps are leftover strip ridges, stroke across them, not along them. Compare with the checkpoint; revert if the form flattens.

**Hard-surface bevels and support loops.** Nothing real is infinitely sharp. `select_bevel` the hard edges, or add support loops close to an edge so subdivision keeps it crisp (closer = sharper). Experts add a pair of loops on both sides of the edge in one step (Offset Edge Slide, which we lack): the workaround is two `select_loop_cut`s and `select_slide`. Keep those loops from running out across a curved body — isolate them with `select_knife`. Don't put a pole on the bevelled corner. Select-sharp-by-angle and weighted normals (both missing) are how experts bevel a whole hard-surface part and keep the faces shading flat.

**Panel seams.** Inset the panel (`select_inset` with `region: true`) then cut a groove with `select_knife` (`depth`, `width`), or `outline_patch` `parting`. The inset ring is the support loop that stops subdivision softening the edge. For a 2D panel outline, experts Knife Project a curve from the view (we lack it): trace with `outline_trace` and cut with `select_knife` or `outline_patch`. Rip / edge split (missing) opens a real gap; a groove is the stand-in. Rivet rows want array-along-curve (missing).

### Experts use it for

One line per operator, mapped to our commands. Stage is block-out, topology, sculpt or smooth. "Missing" or "partial" means use the workaround and log the gap in the retro.

**Selection**

- `select` `by: all, none, ids` — start from everything, nothing, or a known id; topology / any stage.
- `select` `by: box, sphere` — isolate a region in world space; pitfall: also takes back faces and inner walls, so intersect with `by: normal`.
- `select` `by: normal` — pick faces that point a given way (an underside, a panel front); always intersect with a region box or sphere.
- `select` `by: loop, ring` — grab a continuous loop or the rings that cross it, for support loops, rims and deformation.
- `select` `by: grow, shrink, linked` — expand or trim a selection, or take a whole connected piece.
- `select` `by: boundary` or `non_manifold` — pick an open rim (a hole, a sleeve hem) or a non-manifold join.
- `select_outline`, `select_outline_loop` — the outer loop of a face patch, or the rim nearest a point (one opening inside a patch).
- `select` `by: path` — walk a line across the surface between waypoints (`snap`, `corridor`); a knife line or a seam without a ready loop.
- `select` `by: outline` — lasso: faces inside a drawn outline in the view, facing the camera and first along the ray, so walls behind an opening stay out. Experts use this for irregular features a box can't isolate (a lip, a wrinkle, a panel).
- `select` `by: mirror` — add the other side of a symmetric selection.
- `select` `by: part, object, material, bone, uv_island` — take a named piece, a bone's verts, or a UV island.
- `selection_save`, `selection_load` — stash a rim or a region and come back to it after other edits.
- Select sharp edges by angle (missing) — pick every hard edge of a part at once, to bevel or crease it.
- Select similar (missing) — grab every face like the one you picked (every vent, every tread).
- Select random / checker deselect (missing) — break a regular pattern: scatter, thin out bark or bolts.
- Invert selection (partial: subtract from all) — edit everything except a protected part.

**Edit Mode**

- `select_move`, `select_scale`, `select_rotate` — block-out and proportion. Use `proportional` so neighbours blend. On a curve, pass `follow` (true or 0..1) so a spread or slide wraps around the surface instead of standing off it as a shelf; don't use `follow` when the intent is to push a mass out. Pitfall: world-space scale without `follow` is the usual cause of a crease after widening a feature.
- `select_shear` — skew a block or a panel in one axis; occasional block-out and hard-surface tweak.
- `select_randomize` — break perfect regularity (bark, a slightly uneven surface); easy to overdo.
- `select_cast` — push a messy patch toward a `shape` (`sphere` or `cylinder`: a joint, a barrel, a limb).
- `select_extrude` (`round_outline`) — the main way to add volume: limbs, rims, walls from a face or an edge loop. With only open boundary edges selected (`select` `by: boundary`) it extrudes the rim itself, with no cap: grow a neck from a skull-base rim. The direction defaults to the averaged normal; a zero-length extrude needs none. A tube ring with a real distance whose normals cancel still asks for a direction. Pitfall: a zero-length extrude can leave hidden doubles; merge or undo.
- `select_extrude` with `segments` and `taper` — a limb, a finger, a branch in even segments.
- `select_extrude_individual` — raise each face on its own (greebles, studs).
- `select_inset` — a border ring inside a patch, for a panel, a window, or a rim to extrude. `region: true` insets the patch as a whole; without it, every face is inset on its own (a grid of holes if you then delete). Depth on an inset recesses the panel in one step (we inset, then extrude or knife).
- `select_bevel` — chamfer a sharp edge so it looks real and holds under subdivision. Pitfall: overlapping bevels on tight corners; too many segments.
- Bevel vertices (missing) — round one corner without bevelling its edges.
- `select_loop_cut`, `select_loop_cuts` — add a loop around a quad ring, for resolution, deformation, or a support loop. Stops at tris, n-gons and boundaries. Add smoothness so the new loop follows the curve rather than cutting a chord.
- Offset edge loop cut (missing) — add a *pair* of support loops, one on each side of an edge, in one step. Workaround: two loop cuts and `select_slide`.
- `select_knife` (`points`, `depth`, `width`) — a freeform cut or a groove that doesn't need existing loops (a seam, a parting, damage). Pitfall: tris and n-gons; clean up after.
- Knife project (missing) — project a 2D curve or outline onto the mesh from the view (a panel, a decal, an opening). Workaround: `outline_trace` + `select_knife` or `outline_patch`.
- `loop_bridge` — join two open loops or chains (a neck to a jaw, an eye opening's inner and outer rims).
- `select_fill` with `grid: true` `{span?, offset?, smooth?}`: close one selected boundary loop with an `a × b` quad grid (Coons patch over the rim; `a + b` = half the rim). Without `offset` it tries every rotation and keeps the one with no folded quads and the squarest worst corner. An odd rim is refused: split one rim edge first. `part` (here and on a plain `select_fill`) puts what the fill makes into that part. `part_add_verts {name, vertices?}` adds vertices (default: the selection) to an existing part. A plain `select_fill` still makes one n-gon, which subdivides into a star point and a zigzag rim.
- Part seams: `seam_add {name, a, b?, ring?}` records one ring of vertex ids that part `a` and part `b` (default `root`, the mesh outside parts) both hold. The ring defaults to the selected vertices and must be one closed edge loop. An edit through either side moves the one ring. `seam_select {name}` selects the ring, `seam_check` lists every seam with its faults (an open seam is one summary line) (`broken`: a part or ring vertex gone, or no longer an edge loop; `mismatched`: a side dropped ring vertices, or a ring edge's faces are not one from each side; `open`: a ring edge with a face on one side only). `check` fails on a broken or mismatched seam; an `open` one (other side not built yet) is listed but passes. Seams save with the document and follow part renames and welds.

**Retopology**

- `retopo` — rebuild a quad mesh over the open sculpt and leave the sculpt where it is. Give `faces` (or `target_faces`) or `edge`. `guides` is a list of polylines (`[[[x,y,z], ...], ...]`), `guide_vertices` is the same as vertex-id chains (`[[id, ...], ...]`). A closed guide (the ends meet, or stop one step apart) is seated on one vertex ring so that ring's edges become the guide loop. `keep_rings` is a list of seam names (`seam_add`); each named ring comes back with the same vertex count. `boundary` (default true) keeps open boundary loops. `part` names the new part (default `retopo`); `save` writes a new document and, with no `part`, does not touch the open mesh. `source` stamps the subject as a retopo of that document. The reply is `faces`, `quad_fraction`, `poles` (valence → count, valence 4 omitted), `max_distance`, `mean_edge`, `singularities` (interior vertices whose valence is not 4), `boundary_loops`, `manifold`, `consistent`, `kept_rings` (`name`, `requested`, `vertices`), `guide_fit` (max distance from each guide's samples to an output edge) and `part`.
- `retopo_strip` — lay a quad strip along one guide by hand (an eye loop, a mouth loop) when the automatic cage needs a loop placed exactly. `guide` is a polyline or `vertices` is a chain of ids. `segments`, `width`, `rows` (default 1), `closed`. The strip is projected onto the open mesh. `part` and `save` behave as on `retopo`. The reply is `faces` and `part`.
- `select_delete`, `select_dissolve` (`what`: `faces` or `edges`, or from the select mode) — delete leaves a hole; dissolve keeps the surface closed. Use dissolve to strip a needless edge without opening the mesh.
- Limited dissolve (missing) — strip needless edges from a flat or gently curved area in one step, before detailing.
- `select_weld` — join coincident or selected verts. `{distance}` merges by distance among the selected vertices only: each cluster within `distance` (transitively) becomes one vertex at the cluster's centre, unselected vertices never move or join, and the selection becomes the survivors. `at: center` merges the selection to one point at its centre. Use it on a fan of sub-millimetre faces at a slit tip or corner (select a small sphere there first).
- `select_duplicate`, `select_separate` — copy a patch (a label, a plate) or split it into its own part.
- Rip / split edges (missing) — open a gap along an edge (a panel gap, a lip parting, a hem) without deleting faces.
- `select_slide` — move a vertex or an edge along its adjacent edges, to place a support loop or tighten a crease without leaving the surface's existing edges.
- Slide Relax / topology slide along the surface (partial) — experts drag topology across the surface to where detail is needed, or Shift-relax to even spacing, without changing the shape. We have edge `select_slide` and `select_smooth` `relax`, but not a stroke that redistributes topology along the surface.
- `select_triangulate`, `select_tris_to_quads` — prepare for a game mesh, or recover quads after a knife cut.
- `select_smooth` with `mode: band` — take out relief between two wavelengths and keep both the form and the fine detail: `low` and `high` in world units (e.g. 0.006 and 0.020 for 6–20 mm streaks), `repeat` (default 4), `strength` (0 to 1), `keep` (crease keeping, default 0.5; 0 turns it off), `fade`. Each vertex moves along its normal only, by the difference of a coarse and a fine quadric fit, so a sphere does not shrink. A crease narrower than about half of `low` is held. Open-boundary vertices stay put. Neighbourhoods use the whole mesh, but only surface facing the same way. The reply gives `moved`, `held` and `max_shift`. Use this, not everyday `select_smooth`, for streaks or banding on a modelled form: Taubin or Laplacian by `scale` also takes away the creases.
- `lid_open` — open an eyelid to a size: select the opening's whole rim (one open loop), then give `ball` (the eyeball part), `width` and `height` (the opening seen along the gaze, world units), `offset` (gap kept to the ball, default 0.0008), `falloff` (how far the skin round the rim follows, default 0.008), `corner` (0 ellipse to 0.9 pointed, default 0.3), and optionally `center` and `facing`. Every rim vertex lands on the ball, keeping its order round the rim, and no skin is left inside the ball. The reply gives `width`, `height`, `off_ball` and `skin_moved`. Rim points past the ball's front cap (the corners: a 28–30 mm fissure round a 24 mm ball) are held on the skin in front of the ball's middle, never inside it; the reply counts them in `corners_off_ball` and gives `deepest_inside`. It refuses a width over twice the ball's diameter or a height over it, a selection that is not one loop, or a missing part. Take the size from the landmarks (eye-outer to eye-inner), not from a render: `render_view` `extent` is half the image height.
- `select_push_toward` — push the selection along each vertex's own line to a target: `target` is `{point: [x, y, z]}`, `{center, radius}` (a sphere) or `{part: name}` (its nearest surface point), `distance` (the most a vertex moves; negative pushes away with no stop) and `offset` (the gap kept from the target's surface, or short of a point). A vertex never passes its goal. With `proportional` (`radius`, `falloff`, `connected`), each vertex around the selection moves along its own line by its falloff share of what its nearest selected vertex moved, never past its own goal, so a wall already near the target isn't flattened onto it. The reply gives `moved`, `reached` (selected vertices that stopped at the goal), `max_move` and `mean_move`. Use it to close a rim onto a ball, or to take a new edge to a part (extrude a rim segment, then push the new edge onto the eyeball). Don't push a whole eye rim onto the ball: the corners sit on skin past the globe by anatomy, so push only the central rim (within about 9 mm of the ball's front) with small moves.
- `rim_rings` — concentric edge loops (orbicularis loops) round an opening, before `lid_open` or lip shaping: select the opening's whole rim (one open loop), then `rings` (1 to 8, default 3), `width` (how far the rings spread from the rim) and `margin` (default 2 × width: how far beyond the skin is pressed outward to make room). The rim stays put and becomes the innermost ring. The old rim moves out by `width`, with the new rings evenly between. Every moved or added vertex is projected back onto the surface as it was. New vertices join the rim's parts, and the selection becomes the new rim. Don't use a general remesh round eyes or mouth: it destroys these loops. It refuses a pointed rim (one that turns more than 100° at a vertex, a corner under 80°, such as an almond eye's tip), because the rings fold at such a corner: lay the rings with `outline_patch`, or round the corner first with `select_smooth_curve`.
- `junk_report` — the rim-junk gate that ripple misses. Scope it with a selection, `part`, or `all: true`. It flags `degenerate` faces (no area, or doubled corners), `slivers` (a fan triangle whose smallest angle is under `sliver_deg`, default 10) and `folds` (an edge whose faces turn more than `fold_deg`, default 100, or a bow-tie polygon). It lists the `worst` first, with `kind`, `face`, `at` and `deg`. The 4 mm ripple averages a millimetre-wide spike away (h1 read 47.5°, the same as f1, with 29–34 folds at each eye corner), so gate re-cut openings and corners with this as well. `skip_intended: true` (opt-in) passes over fold edges marked as intended creases with `feature_mark` and counts them in `intended_skipped`; mark only a true crease, never to hide bad topology.
- `loop_report` — the rim-smoothness gate that `junk_report` and ripple miss (a rim free of folds can still render jagged, with a lumpy roll beside it). Select one opening's rim (boundary ∩ a sphere) or one edge loop, then `rings` (default 2), `exclude_parts` (the eyeballs), `jag_limit` (default 20°), `band_limit` (default 25°), `top`. Along the loop: each vertex's signed turn and its jag (how far that turn is from the mean of its neighbours' turns: an even curve, however tight, is near 0; a zigzag about twice its turn), as `turn_mean_deg`, `jag_p95_deg`, `jag_max_deg` and the `worst` vertices. Across it: per ring out, the mean bend between the two faces of each edge a vertex holds (`rings[].p95_deg`, `max_deg`). `smooth` is true when both are within their limits. A deliberate hairpin in the rim (a caruncle strip's ends) reads as a high jag at its two vertices: check `worst` before chasing it. To clean a rim: `select_smooth_curve` on the rim (factor 0.5, a few repeats), then `select_smooth` `taubin` with `scale` about 4–6 mm and `fade` on the rim grown by a few rings, eyeballs subtracted.
- `select_subdivide` — add resolution only where the next detail needs it, then fade-smooth the edge.
- Poke faces (missing) — a centre vertex in a face, to raise a stud or a spike.
- Spin / screw (missing) — lathe a profile into a hub, a wheel, a barrel, a thread.
- `symmetrize` — copy one side across the mid-plane; block-out and cleanup.
- `select_shrink_fatten` — move along the normals, the same distance, to thicken or thin (Alt+S, not scale). Use this for thickness and projection; use scale for width and height in the surface's plane (add `follow` only on plain skin with no relief or opening). Enable even offset in spirit: uneven normals at a corner flare. Give it `proportional: {radius, falloff}` (as on `select_move`) when the feature sits in a surface: the neighbours follow along their own normals and fade out, so no hard step forms at the selection edge (a ring pushed in 1.5 mm with no falloff made a ridge that tripled the roughness).
- `select_smooth` — polish or even a surface. `relax` evens spacing and keeps volume (use this after a scale, for stretch and after a retopo). `taubin` with `scale` removes waves of a given length and keeps the form. Plain Laplacian rounds and shrinks volume — last resort for tiny noise, never the first move on a shelf, a pinch or a lump. Always give `fade` so the selection edge doesn't leave a seam.
- Surface Smooth (partial: `taubin`) — Blender's volume-preserving surface polish, the expert finish after clay. Our `taubin` is the stand-in; a dedicated Surface Smooth filter is still a gap.
- `select_smooth_curve`, `round_outline` — relax an edge chain or a rim into a smooth curve.
- `select_loop_profile` (`relative`) — vary height and width around a rim (a helix, an arch lip, a leaf edge) as fractions of the rim's span.
- `recalculate_normals`, `flip_faces` — fix shading and any tool that follows normals (shrinkwrap, fatten, inset).
- `mark_seams`, `unwrap_uvs`, `pack_uvs`, `project_uvs` — UV layout, after the mesh is stable.
- `feature_mark` (partial: no shading or subdivision crease) — mark an intended crease so `surface_quality` can leave it out; not yet a crease that holds under subdivision.

**Modifiers as operators**

- `symmetrize`, `mirror` — keep or copy symmetry.
- `select_array` — repeat a part in a straight line (a row of vents or treads). Array along a curve or radially (missing) is what experts use for rivets on a curved seam and for fan blades.
- Boolean (missing) — cut a vent, a socket or a window, or fuse two parts; retopo or remesh afterwards, because the cut is messy.
- `select_solidify` — give a sheet a thickness and a rim (an ear, a fender, a panel). `inflate_part` only puffs a closed part along its normals; it is not a shell.
- `multires_add` (partial: no creases) — subdivision / sculpt levels. Creases that hold a sharp edge under subdivision are missing.
- `multires_level`, `multires_apply`, `multires_info` — move between sculpt levels and bake them down.
- Remesh, voxel remesh, dyntopo (missing) — rebuild even topology after booleans or heavy sculpt, or add triangles only where the brush needs them.
- Decimate (missing) — drop face count for LOD or foliage, keeping the shape.
- Lattice / cage deform (missing) — change a whole part's proportions with a few handles, without a stack of proportional moves.
- `select_shrinkwrap` — project verts onto another surface (retopo, a feature onto a head, clothes, a spread back onto a curve). Use a small offset and falloff at the edges; nearest-point can sink in tight concavities, project along normals when that happens.
- Displace (missing) — fine pattern from a texture: pores, bark, plating noise.
- Weighted normals (missing) — hard-surface faces shade flat, bevels shade round, even when the topology is messy.
- Skin, curve-to-mesh (missing) — grow a tube from a stick skeleton, or lay a cable / pipe / branch along a path.
- Bend / twist / taper (missing) — simple deform of a whole part (a blade, a horn, a branch).

**Sculpt**

- `brush_stroke` `draw` (`height`) — add or carve a soft bump; for detail, not structure. Prefer a height in world units.
- `brush_stroke` `inflate` — move along normals, to fatten a form already in the right place.
- `brush_stroke` `flatten` — push toward a plane; the stand-in for scrape / fill when levelling lumps.
- `brush_stroke` `pinch` — pull toward the stroke, to tighten a crease or a lid line.
- `brush_stroke` `grab` — pull a mass around; for mid-sculpt form, not for the first block-out.
- `brush_stroke` `crease` — sharpen a fold (a lid crease, a cloth fold). Draw sharp (missing) is the thinner, harder version.
- `brush_stroke` `smooth` — local polish under the brush; same caution as `select_smooth`.
- Clay (missing) — build form in soft flat layers, like adding clay; the expert block-out brush.
- `layer_along` (partial clay strips) — a flat-topped strip along a path (a muscle, a lip roll, a brow). Experts use a square-tipped clay-strips stroke; we lay one strip by its path. Give sizes in millimetres: `height_mm` (the raise; negative lowers), `width_mm` (the whole flat top, half each side of the path) and `shoulder_mm` (the ease to nothing beyond it; default the width). The reply's `peak_mm` is the largest move and `reach_mm` how far from the path anything moved. Two strips closer than their reaches stack: an upper and a lower lip roll 13 mm apart with 7 mm half-widths both lift the lips. The older `height`, `width` (half-width) and `soft` (a fraction of the width) are world units.
- Scrape / fill (missing) — plane off peaks or fill hollows toward a plane; the expert fix for a lumpy area. Flatten is the stand-in.
- Snake hook (missing) — pull out a long shape (a horn, a toe, a branch, a lobe) in one stroke.
- Nudge / thumb / rotate (missing) — push the surface sideways along itself (tuck a lip corner, slide a lid).
- Elastic deform (missing) — grab a feature and have the surroundings follow without tearing.
- Pose (partial: rotate with proportional) — bend a limb at a joint with a smooth falloff.
- Boundary brush (missing) — reshape an open border as a curve (a hem, a mouth rim).
- Draw sharp (missing) — a thin hard line: a wrinkle, a panel line, a sharp lid crease.
- Trim (missing) — slice a sculpt flat along a line or a box, for hard planes.
- `brush_stroke` kind `mask` (with `value` for a fractional target), `mask_invert`, `mask_blur`, `mask_clear`, `mask_selection` — protect a region while sculpting the rest.
- Face sets (partial: parts and saved selections) — hide, mask or select a region quickly.
- Stroke spacing / falloff curve (partial) — shape the brush profile; no custom curve yet.

**Session and evaluation**

- `focus` — judge a region beside its reference crop, at the same scale, and read `mean_edge`.
- `region_set`, `region_tick`, `region_list` — inventory and tick details one region at a time.
- `checkpoint`, `checkpoint_revert`, `checkpoint_prune`, `checkpoint_list` — a named save point before a risky pass.
- `mesh_doc_undo` / redo — step back one intent (one batch).
- Saved history: `save` also writes `<path>.history.json` (the journal with each command's arguments and reply, plus the last 8 undo and redo states), and `load` reads it back, so undo and the provenance record survive a restart. The `save`/`load` reply's `history` field says what was kept or why not (none beside the file, or damaged: the document still loads, history starts at the load). It is an audit log and undo, not a way to build assets: never replay it.
- `probe` — read a point on the surface; don't use a front probe to pick an opening's faces (use `by: normal`).
- `render_view` `frame feature` — a close-up of one feature. Two ways to frame a close-up: `frame: "feature"` with `center` and `radius` (world units) frames the vertices within `radius` of the point; or `center` with `extent` (half the image height in world units, e.g. 0.05 for a 10 cm tall view) and no `frame`. `radius` alone (no `frame`) frames the same close-up; `extent` wins when both are given, and `radius` with `frame` all or selection is refused rather than ignored.
- `reference_set`, `reference_score`, `reference_check`, `reference_detail` — overlays and scores against a reference.
- `surface_quality` (`exclude_intended`) — roughness and bumps, with intended creases left out.
- `outline_trace` — draw the feature's outline on the registered reference (experts' grease-pencil over a background image).
- `outline_deviation` — the gross-form gate: signed distance from the reference outline to the mesh silhouette along the whole contour, in named spans, with the worst spans ranked and the mesh vertices on each. It says which part to change and which way.
- `outline_extract` — the silhouette of the subject in a reference image as an outline polygon in the image's own pixels (`path` or `region`): background from the image border (dark or light ground), blur, opening of specks, the largest piece or the one under `seed`, traced and simplified. `crop`, `erase` and `add` pixel boxes are the manual fixes and are echoed back, never silent. Feed `points` to `outline_deviation` or `outline_fit` as the outline. Look at the result against the photo before trusting it: hair, a collar or a shadow can join the subject, so `erase` them or lower `blur`. With `region` and `store: true` the points, these settings and any `ignore` view boxes (`[min right, min up, max right, max up]`) are kept in the region and saved with the document; `outline_deviation`, `outline_fit` and `conform_warp` on that region then reuse them when the call gives no `outline` (and no `ignore`), so numbers from different stages compare. Store one baseline per view and don't re-extract between stages.
- `conform_warp` — conform a whole form to reference outlines without snapping its silhouette vertices: `views` (`region`, `outline` in reference pixels, `ignore`), optional `pins` (`vertex` to a region `landmark` or `pixel`), `locked` / `locked_part` (held exactly), `strength`, `rounds`, `tolerance`, `pull` (outline pull against bending, default 0.05; 0.01 on a dense head), `detail_pull`, `base_window` (arc of the running median that splits broad from detail, default a quarter of the view radius), `detail_reach` (how far a detail correction spreads, default a tenth of the radius), `spans` (a list of span names as `outline_deviation` gives them, e.g. `["jaw-l","jaw-r"]`: only those spans' gaps are closed and every other scored sample is held where it is, so the whole volume still moves smoothly but the rest of the outline stays put; the region's landmarks name the spans and its stored `ignore` applies, as in `outline_deviation`), `ripple_box` and `ripple_tolerance` (default 0.75 degrees: a round is undone when the ripple at 8 and 16 mm in the box exceeds, by more than this, the ripple of the same mesh moved by a smoothed copy of that round's displacement; so the intended fit and new features do not count, only ripple the fit did not ask for, reported per round as `ripple_excess_deg`). Each round scores every view with `outline_deviation`, pulls each view's silhouette vertices toward the outline in that view's plane (depth free), pulls pins, holds locked and out-of-scope vertices, and applies the displacement of least bi-Laplacian (bending) energy over the surface (conjugate gradients, inverse-edge-length Laplacian). There are no slices or rows, so it does not band along mesh rows; a narrow profile bump stays local because the broad pass sees only the running median of the gaps. It reports per round, in mm, each view's p95/max, pin error, ring roughness, ripple and the largest move, undoes a round that makes the worst view worse, and stops when within tolerance or no longer improving. Use it for the gross form before hand edits; it cannot add geometry (a missing neck or ear is `no mesh edge within reach`: extrude it first) or fix a concavity both views hide. Background: `docs/systems/mesh-reference-fitting-research.md`; per-technique levels and gaps: `docs/systems/mesh-skill-gaps.md`.
- `ripple_report` — the banding and ripple gate: at each vertex and each scale (default 4, 8, 16, 32 mm) the angle between its normal and the area-weighted mean normal of the vertices within that distance, so a ripple or band shows large at the scales that match it; `index_deg` is the worst p95, `finest_flagged_scale_mm` says how fine the ripple is, `worst` lists vertices, `png` with a `region` draws a green-to-red heat of the vertices facing the view. Scope with a selection, `part` or `all`; neighbourhoods always use the whole mesh so a scope edge does not bias it. `limit` (default 4 degrees) sets `banded`. It reads shape too (a sharper egg reads higher at 32 mm), so compare before and after on the same scope, and judge banding at 8 and 16 mm. Ring roughness (`roughness`, one ring) only sees spikes and pinches and misses ripples spread over several rings: it is not a banding check. `conform_warp` uses it as its round guard. Once a face has openings and partings, their rims and creases read as ripple (a cut mouth scores 90° and more): add `exclude_openings: true` (leaves out vertices within each scale of an open boundary: eye holes, a neck ring), `exclude_intended: true` (within each scale of marked feature lines: an `outline_patch` parting, `feature_mark` creases) and `exclude_parts` (e.g. the eyeballs). Each scale's `scored` says how many vertices still count. A dent or band away from them still shows.
- `landmark_set` / `landmark_get` / `landmark_clear` — name points on a region's reference in the image's own pixels (nose tip, chin, ear top), stored once with the region and saved with the document. `pixel_to_world` and `world_to_pixel` convert between the reference's pixels, the region's view and world positions (on the plane through the region centre facing the view; a pixel has no depth), so no crop arithmetic is done by hand.
- `outline_fit` — overlap and ratios of the mesh silhouette against that outline. Overlap is a secondary number, not a form gate (see below).
- `outline_patch` — re-block a region from the traced outline (parting, opening, or dome), so the rings follow the form. `mirror: true` completes a half outline across the view's vertical centre line, within the one view: use it for a symmetric feature traced on one side of a front view (a mouth). It does not put the feature on the other side of the head. `opposite: true` lays the same patch again across the x = 0 symmetry plane (an ear from a side view onto both sides). Delete an old block-out stub before patching over it: a patch over a sharp-edged stub comes out spiky.
- `select_knife` with `depth` and `width` — a panel groove along a path.
- Rivets along a path, greeble scatter, stamp / alpha (missing) — repeating hard-surface or surface-detail patterns.

### Sources

- Blender 5.3 manual: [Edit Mode toolbar](https://docs.blender.org/manual/en/latest/modeling/meshes/tools/toolbar.html), [Extrude](https://docs.blender.org/manual/en/latest/modeling/meshes/tools/extrude_region.html), [Inset](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/face/inset_faces.html), [Bevel](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/edge/bevel.html), [Loop Cut](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/edge/loopcut_slide.html), [Offset Edge Slide](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/edge/offset_edge_slide.html), [Knife Project](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/mesh/knife_project.html), [Grid Fill](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/face/grid_fill.html), [Delete and Limited Dissolve](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/mesh/delete.html), [Shrink/Fatten](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/mesh/transform/shrink-fatten.html), [Slide Vertices](https://docs.blender.org/manual/en/latest/modeling/meshes/editing/vertex/slide_vertices.html), [Proportional Editing](https://docs.blender.org/manual/en/latest/editors/3dview/controls/proportional_editing.html), [Shrinkwrap](https://docs.blender.org/manual/en/latest/modeling/modifiers/deform/shrinkwrap.html), [Sculpt brush types](https://docs.blender.org/manual/en/latest/sculpt_paint/sculpting/brushes/brush_types.html), [Clay Strips](https://docs.blender.org/manual/en/latest/sculpt_paint/sculpting/brushes/clay_strips.html), [Smooth (Surface vs Laplacian)](https://docs.blender.org/manual/en/latest/sculpt_paint/sculpting/brushes/smooth.html), [Relax Slide](https://docs.blender.org/manual/en/latest/sculpt_paint/sculpting/brushes/slide_relax.html), [Mesh Filter (Relax, Surface Smooth, Sharpen)](https://docs.blender.org/manual/en/latest/sculpt_paint/sculpting/tools/mesh_filter.html).
- [Polycount wiki: Topology](http://wiki.polycount.com/wiki/Topology) (poles on flatter areas, away from deformation). [Support loops and segment spacing](https://polycount.com/discussion/230580/topology-for-subdivide) (FrankPolygon: constrain moves to the surface's edge normals so you don't break a compound curve). [Mouth loops circle the mouth, not a square grid at the corners](https://polycount.com/discussion/87487/edge-loop-and-general-advice).
- [Topology Guides: poles](https://topologyguides.com/manipulating-edge-poles) (E-poles and N-poles, avoid 6+, place by curvature). [VSQUAD face topology](https://vsquad.art/blog/articles/modeling-guide-to-achieving-good-face-topology/) (2–3 concentric mouth loops; a 5-pole at the corner, slightly off the border).
- [Support-loop pinching](https://blender.stackexchange.com/questions/162393/subdivision-surface-dealing-with-edge-support-loops-pinching) (isolate support edges; knife rather than a full loop cut across a curve). [Scale vs shrink/fatten](https://blender.stackexchange.com/questions/26635/whats-the-difference-between-pressing-s-and-alts).

## Detail passes: one region at a time against its reference

2D references are inspiration, not blueprints, but the primary set is one subject: see `mesh-references` ("One subject, one matched set"); every feature target comes from it, and age- or wear-dependent detail is a late layer. Ignore their guide lines and dimensions. Capture every key detail they show, then judge each one by eye.

1. **Isolate.** Make a region with `region_set`: name, center, radius, view (`yaw`, `pitch`), and the `reference` image with the `crop` that shows the same part (fractions `[left, top, right, bottom]`).
2. **Inventory.** Look at the crop and list every detail it shows there as `details`. Name things you can see, not measurements.
3. **Gross form before detail.** Before working on any detail, compare the region's overall size, proportions (width, height, thickness, projection) and silhouette with the reference crop at the same scale:
   - Register the crop's scale on something the mesh already has right, such as the eye spacing on a face or a hull's length on a ship. Don't register it on the feature you're judging: a crop scaled to fit a too-narrow mouth makes the traced mouth too narrow as well.
   - Trace the feature's outline with `outline_trace` and check the red trace over the render.
   - Select the feature's faces honestly with a lasso: `select` `by: outline` with the feature's border traced on the *render* (view coordinates with `yaw`, `pitch`, `center`, or region pixels). Don't size an ellipse or box to the target: that measures the selection, not the feature.
   - Run `outline_fit` with the same `region` and `outline`, on the feature's faces (the selection or a `part`). It replies with `iou` (overlap of the mesh's silhouette and the trace in that view), `width_ratio`, `height_ratio` and `area_ratio` (mesh over reference), and `offset`. `png` draws the trace in red and the mesh outline in cyan.
   - For thickness and projection, run it again in a side region with a side trace.
   - **`iou` is not a form gate.** A smooth blob overlaps a head well while the nose, brow and chin are missing, and an outline cropped to the part that fits hides the part that does not. Gate form with `outline_deviation` on the *whole* contour: `region`, `outline` (traced on the reference, or a silhouette taken from it), `all: true` for a whole model (or a selection or `part`), `tolerance`, `png`. It walks the reference outline and finds the mesh silhouette edge along each outward normal, so each sample is a signed distance (positive: the mesh reaches beyond the reference; negative: it falls short). `worst_spans` is ranked and reads like `chin: mesh 14.0 mm low, outside`; `p95` and `max` are over the whole contour. Name spans with landmarks: name points on the reference with `landmark_set` (in the image's pixels, once per region) and each sample is named for the nearest landmark within `landmark_reach`, so every span sits on its own feature (`nose-tip`, `chin-front`, `nasion`) and the nose is not blamed for the bridge. `spans` (`{name, box}` in view offsets, or `{name, region}`) override that, and without either the report names spans by position round the outline. Each span gives its `extent` (how much of the contour it covers) and its `anchor` (the outline point of its worst sample, where its label is drawn). Nothing is cropped silently: part of the outline that must not count goes in `ignore` boxes, and the reply gives `ignored_arc` against `scored_arc`. A deviation marked `no mesh edge within reach` is a part the mesh lacks (a missing nose, ear or neck). `png` draws the contour thick in saturated signed-error colour (orange to red outside, blue inside, green within tolerance), the mesh edge in white, an arrow at each of the worst spans from the mesh edge to the reference (the way the mesh must move), and a label `rank name mm` joined to its anchor by a thin line, in the built-in bitmap font at 1024 px per panel by default (`size`; labels are spread so none overlap, clamped on the panel) (`bitmap_font`, reusable by other overlays through `focus_png_annotated`). `vertices: true` lists the mesh vertices on each span for `select` `by: ids`, so the fix is aimed at them.
   - If a ratio is off by more than about 10%, or the worst spans of `outline_deviation` are beyond tolerance, fix the gross form first with large mesh ops (`select_scale`, `select_move` with `proportional` wide enough that the edges blend into the neighbours, and `follow: true` when the feature sits on a curved surface so the move wraps around the curve instead of standing off it as a shelf). Then measure again.
   - **Never tick a detail `reads` while its region's gross form is off.** Lips with perfect cupid's-bow peaks that are half the reference's width don't read as the subject's lips.
4. **Focus.** `focus` with `region` draws the region alone (faces outside it are dropped, so nothing in front hides it) beside the crop, in one image, and replies with the checklist. It also replies with `mean_edge`: a detail narrower than about two edges can't show, however carefully you move vertices. If the philtrum or a rivet is smaller than that, subdivide the region locally first (`select_subdivide` on the region's faces).
5. **Iterate per detail.** Pick one `todo` or `wrong` detail, make the smallest edit for it, `focus` again, then `region_tick` it `reads` or `wrong` with a note saying what's off. Only tick `reads` when the side-by-side image shows it, judged on the whole region beside the reference at the same scale, not only the one detail. The inventory is saved with the document and survives checkpoint reverts.
6. **No-regression gate, after every pass.** Render the whole region with `focus` at the same framing as the last kept pass, and put the two side by side with the reference. Run `surface_quality` on the region too (`ball` or `selection`, and `exclude_intended: true` once there are feature lines; use the same settings for both passes you compare), and look for faceting, slivers, seams and boxy planes. If the overall look or the surface got worse, revert to the checkpoint, even when one detail improved. Never tick a detail `reads` while the surface around it got worse. A pass that fixes the lip line but stair-steps the upper lip and cheeks is a failed pass.
7. **Retro after the pass.** See `session-retro`. Sort every struggle as: tool too rigid (add parameters), tool missing (add a generic tool), right tool missed (fix this skill's detail-to-tool map), or tool not doing what it claims (add a regression test of the expected effect, then fix it).

Face example, the lips: the region is centred on the mouth, yaw 0 and a second view at yaw 35. The details are full upper lip, cupid's bow peaks, philtrum columns and groove, lip corners tucked in, lower lip fuller than the upper, and the mentolabial fold.

Hard-surface example, a spaceship hatch: the region is the hatch, yaw facing it. The details are panel seam around the hatch, bevelled edge, rivet row along the seam, hinge greeble, recessed handle and warning-stripe panel line.

## Sculpt then retopology (organic forms)

For heads, bodies and anything organic, sculpt the form on a dense even
mesh first and rebuild clean topology over it after; don't grow it vertex by
vertex. Design note: `docs/systems/mesh-sculpt-retopo.md`.

1. Remesh to clay: `voxel_remesh` with `edge` (about 1.5 mm for a head),
   `parts` (the skin parts joined at seams: head, ears, nostrils), `part`
   (the new part's name). Eyes and other separate parts are left alone.
   Open loops are capped. Check `non_manifold_edges` in the reply.
2. Look before every round, from the reference's own views:
   - `render_view` with `shading` `matcap` (form) and `curvature` (bumps,
     ridges and dents in red and blue; banding shows up here first).
   - `reference_overlay` on the region (`head-f`, `head-s`), `mode`
     `edges`, to see the photo's features over the form.
   - `reference_compare` on the region: `iou`, `mesh_only` and
     `photo_only` (mm²) for the outline; give `marks` (landmark name to
     vertex id or point) to get landmark gaps in mm.
3. Even the base first: `select_smooth` `taubin` with a `scale` a bit
   above the banding's wavelength (12 mm for the cranium bands on hd2),
   with `fade`.
4. Big planes with `brush_stroke` (`mirror` `x`, path points on the
   surface; read them with `probe`): `clay` builds up to a plane and fills
   hollows (negative strength cuts, e.g. the temple); `clay_strips` lays a
   square band along the path; `mask` paints protection (strength 1) or
   frees it (−1); `refine` (longest edge) splits coarse faces under the
   path first. Strength for clay is metres per dab: 0.0003 to 0.0007 for a
   head.
5. Follow each group of clay strokes with a `taubin` stroke or a region
   `select_smooth` taubin; clay leaves facet edges where its plane meets a
   curved surface, and strips leave a step along their sides.
6. Save each stage (`save`) as its own file (`sculpt/s0.json`, `s1`, ...).
7. Use `retopo` for a new cage or `retopo_strip` for a strip. Inspect the resulting flow at joints.

### Sculpting at millions of faces

A bake master can hold up to 10 million faces. The ceiling is the `max_faces` setting (default 10,000,000). Read it with `mesh_settings`. Change it with `set_mesh_settings {max_faces}`. `subdivide` and `multires_add` refuse a result over it, and the refusal names the face count and the ceiling.

Measured on the soldier master (207k faces, plus a sphere, `multires_add` levels 2, 5.0 million faces, `genos-mesh-scale`):

- `multires_add` takes about 40 s and peaks at about 6.5 GiB. It also builds the brush index, so the first stroke is not slow.
- A `brush_stroke` (radius 0.03, 3 path points) takes 0.07 s on average. Its time follows the vertices under the brush, not the mesh size: about 1 µs per vertex per dab. The slowest strokes in dense regions (the face, the hands) move about 400k vertex-dabs and take about 0.45 s. Use a smaller radius there.
- Undo of a stroke takes about 0.01 s and is exact. The undo step keeps only the vertices the stroke moved.
- `save` to `.gmesh` takes about 1.5 s for a 736 MB file, with no extra memory.
- Under a live mirror (turned on before `multires_add`), a stroke takes 0.09 s on average and at most about 0.5 s, and its undo is exact. 200 mirrored strokes keep the peak at 6.6 GiB.
- A `select` takes about 3 s at 5 million faces (it walks every vertex and face) and copies nothing.
- A dab far from the surface (a stroke off a thin limb or a finger) is answered from the brush index; no whole-level triangle BVH is built. At 5 million faces on the test mannequin (`--master assets/test/meshes/test_mannequin.json --subdivide 1`) strokes stay under 0.15 s (mirrored under 0.31 s), peak 4.5 GiB. Strokes in very dense regions that move about 400,000 vertices can still take 0.5 to 0.7 s.

Rules at this size:

- Keep the sculpt level at about 5 million faces. Memory is about 1.3 to 1.5 GiB per million faces.
- Light edits keep only what they change: `brush_stroke` without `refine` (also under a group lock, a mirrored group, a live mirror or `within`), `select`, `select_mode`, `selection_save`, `selection_load`, `save`, `multires_info` and `mesh_settings`. Sculpt with a live mirror or a group lock freely.
- Every other edit copies the whole document for its undo step: about 3.4 GiB and a few seconds at 5 million faces. These are a stroke with `refine`, the other selection commands (`select_skin`, `select_outline`, `select_outline_loop`, `select_loop_profile`, `select_smooth_curve`, `region_set`), every edit of the selected vertices (`select_move`, `select_smooth` and the rest), every topology edit, `group` edits, `multires_add` and `multires_level`. Batch those, and do them on the low level (`multires_level low`) when you can.
- Turn the live mirror on before `multires_add`, on the low mesh. The sculpt level then is the exact mirror on both halves. The reply says `live_mirror: snapped` when the ids stay, or `rebuilt` when the halves did not match one to one (overlapping or duplicate vertices) and the derived half was made again. `group op live_mirror` on a dense level is a whole-copy edit, and its copy stays in the undo history.
- The live mirror clips a stroke at the plane: a kept vertex does not reach or cross the plane, and a seam vertex stays on it (the reply's `live_mirror_clipped` counts them). Other edits under the live mirror still weld and split at the plane. If a reply says `live_mirror_rebuilt: true`, two vertices share a mirrored position; that stroke copied the whole document.
- On a mirrored group (`group op mirror`), each stroke still finds the partners over every vertex (`mirror_partners`). Use the live mirror on a dense level.
- `lock` and `only` on a stroke walk every vertex once. Paint a mask instead.
- Keep stroke paths on or near the surface. A dab far off the surface searches outward for the nearest face, and its cost grows with the distance.

### Starting from a primitive blockout

Remeshing an old head carries its flaws into the clay. Start a head from
primitives instead, then blend them before you add any features:

1. Primitives through `add_primitive` (staged away from the model, then
   `select_scale` / `select_move`): cranium ellipsoid, jaw block, mouth
   barrel, nose wedge, cheekbones, neck, and a **maxilla ellipsoid** to fill
   the midface. Without the maxilla, the face between cheeks and jaw stays
   a hollow 15 mm deep. Place them by the Loomis thirds and the landmarks.
2. `voxel_remesh` with `union: true` at about 3 mm. Each solid is tested
   for inside on its own, so overlaps stay solid.
3. Blend the primitives first: a whole-skin `select_smooth` `laplacian`
   (scale about 20 mm) takes the steps out. Then `conform_warp` to both
   outlines puts the silhouette back. Give it `ripple_tolerance` (3);
   otherwise the ripple gate undoes every round after a smooth.
   Don't use laplacian on a sphere selection: it presses a flat disc
   with a rim.
4. Smooth strokes for local steps (crest, groove, shelf): give `strength`
   above 1 (that many passes per dab, e.g. 4 to 8). One pass per dab barely
   moves a form wider than a few edges.
5. `landmark_marks` on each region after the warp. Outline landmarks snap
   to the silhouette (`snapped`). `reference_compare` then reports landmark
   gaps as drift from placement.
6. Eyes: keep the eyeballs as their own parts and pass `only: "skin"` on
   every stroke. Cut the fissure with `clay` at negative strength along
   inner corner to outer corner until probes across the opening hit the eye
   part. Then lids as `clay_strips` just outside the opening, smoothed, and
   a `crease` about 7 mm above. Nostrils: `clay` cut projected from
   below-front (`project` `{yaw: 0, pitch: -45}`). From straight below,
   the upper lip blocks the ray.
7. Add soft tissue before you call a face done; bone landmarks alone read
   as a skull. Use broad clay from 3/4 (`project` `{yaw: 45}`) for the
   malar and buccal fat and the masseter, so the cheek runs straight to
   the jaw. Add fuller lips and a chin pad, then smooth at 4 to 6 passes
   per dab.
8. A big `flatten` leaves a plateau with hard edges. Follow it with a
   heavy smooth over and past its border.
9. `conform_warp` `tolerance` is in metres (default 0.004). Give 0.0015 to
   pull a 3 mm outline in. A warp in one view only can raise a crest
   along the other view's silhouette (crown, forehead). Smooth it after.
10. Ears go on as separate dense parts (`voxel_remesh` on the part at
    0.8 mm), not unioned into the head. Strokes at an ear's silhouette
    tear into fins, and a concha cut deeper than the blockout goes through
    it. Block the ear thick and cupped, and keep rim strokes inside the
    edge.

### Realistic heads: how character artists build them

Game-quality faces need a tighter accuracy bar than props: right shape is
not enough. Character artists build a head in layers and finish each level
before the next, so a pore pass on a wrong primary form only looks busy.
Asaro planes give the value breaks to aim for. The six key planes are
forehead, temple, cheek (the top of the zygoma), jaw side, nose sides and
chin.

1. **Skull planes (primary forms).**
   - Cranium, brow bar, zygoma plane, temple plane (the temporal line),
     jaw side plane, chin plane, nose-bridge planes.
   - Block them with primitives and a union remesh. Carve the planes with
     clay, crease and flatten, then smooth only enough to level bumps.
   - Use Loomis proportions and the photo landmarks.
2. **Muscle masses.**
   - Masseter (cheek-to-jaw straight, not caved), temporalis filling the
     temple, orbicularis around the eye and mouth (the barrel),
     sternocleidomastoid.
   - Use broad, low clay from 3/4.
3. **Fat and skin (secondary forms).**
   - Malar and buccal fat, the under-eye, superior temporal fat, the chin
     pad, the lips (a thin upper lip with a cupid's bow, a fuller lower
     lip), lids covering the top of the eyeball, and a soft nasolabial
     fold.
   - Then smooth until every form reads rounded and fleshy. Leave sharp
     lines only at the lid creases, the mouth line and the nostrils.
4. **Tertiary.** Wrinkles and pores come last, usually from maps in
   texturing.
5. **Compare feature by feature at every stage, not by outline score.**
   - Render the mesh and the photo through the same region camera with
     `reference_overlay` (`mode: blend`, `opacity` 0 for the mesh and 1
     for the photo, `size` 1536).
   - Crop eyes, nose, mouth, jaw, profile and ear from both, and set each
     pair side by side. Use the same crop coordinates for each pair.
   - Judge the opening shape, lid cover, nose width and tip, lip
     thickness, jaw width and ear size in the pairs.
6. **Use more landmarks: aim for 40 to 60 across both views.** Cover lid
   margins, the alar crease, the columella, the cupid's bow, the
   mentolabial sulcus, the jaw angle, the tragus and the helix top.
   Place them with `landmark_marks`; `reference_compare` reports the gaps.
7. **Ears.**
   - Make them their own dense parts. Bring an earlier ear over with
     `import_parts` {path, parts} from a saved document, or block one
     thick and cupped.
   - Rim strokes now stay on their own side of the part and skip grazing
     dabs. Still keep them inside the edge.

### Building live

Use one undo step for one decision. Inspect the result before the next change.
For a trial, save the document and the reference framing together.
See [Repeatable shapes](#repeatable-shapes) for the offline path.

- The image reader caches by path: render to a new file name each look.
- A command can outrun its wait: pass `timeout_s` on `mesh.doc_command`.
  A command still running then replies `{job, status: running}`. Collect
  the reply with `job_status {job, wait_s}`.
- `feature_compare` ranks features by `shape_mm` (recess masks). It
  responds to an eye opening's height, a nose moved up or down, and mouth
  width. It is weak for a small sideways nose shift and a mouth moved
  down: confirm those with the crop sheet and the landmark gaps. On
  silhouette regions (jaw, temples, profile) use the outline numbers.
- A `voxel_remesh` drops part membership: re-add `skin` before strokes
  that pass `only: "skin"`, or they touch nothing.
- An `ignore` list on a `conform_warp` view replaces the region's stored
  ignore box. Repeat it (head-f: `[-1,-1,1,-0.0715]`) next to the ear boxes.
- Build a free-standing flap (an ear) as its own sheet: `add_primitive`
  (half uv_sphere for concentric rings), `loop_to_outline` with `relax` onto
  the reference outline, `select_shear` for flare, `select_solidify` for
  thickness, then delete a root patch on its back and a matching patch on
  the head and `loop_bridge` them. Never cap a plate onto a full ring cut on
  the head: that fuses the whole rim (the old blob ears).
- Save a numbered stage every few edits, so a server restart loses
  little: `mesh.doc_command` with `{"command":"save","path":"/workspace/ge-live/sculpt/b6e.json"}`
  (see `crates/meshkernel/tests/save.rs`). It writes the history next to it.
- A whole-head `conform_warp` can regrow a crown spike or crest you
  already smoothed. Look at the crown after every warp, and smooth it again
  with a wide box `select_smooth` (laplacian, `fade`) if it's back.
- Front-projected brushes on a 2 mm mesh can't make a crease narrower than
  about 3 mm cleanly: a `crease` for a lip line or a pitched clay cut for a
  nostril leaves a ragged or pitted strip. Lids moved with `select_move`
  plus `proportional` read cleaner than clay strips over the eyeball.

## Parameter scale rules

- **Give heights, not strengths.** `brush_stroke` `strength` is per dab, and dabs stack: at the default spacing 0.25 the centre line rises about 3.5 × strength, and halving the spacing doubles it. For draw and inflate, pass `height` (the world rise) instead.
- **Stroke rows at most 0.7 × radius apart.** Wider rows leave valleys between them: bands that later read as ripples. Better still, cover an area with a mesh op or one broad stroke, not rows.
- **Smooth to a scale, not a repeat count.** `select_smooth` with `scale` (the world wavelength to remove) and `mode: taubin` takes bands out and keeps the form. Taubin by `repeat` keeps any wave longer than about nine edges, relax removes no relief, and plain Laplacian shrinks the volume.
- **Give shape values relative to the feature.** A millimetre guessed for one feature is wrong for the next: ear profile widths of 1 to 4 mm on a 47 mm ear barely showed. Where a tool takes `relative: true` (`select_loop_profile`), give heights, widths and falloff as fractions of the rim's span (the reply reports it). For example, a lobe is about 0.15 of the ear's span and a helix rim about 0.05. Elsewhere, read the feature's bounds first and work out world values from fractions, not from habit.
- **Shape a rim, not a blob.** To vary an edge around a feature (a helix, an arch lip, a leaf edge), use `select_loop_profile`. To shape one opening inside a patch, `select_outline_loop` with a point inside it first, so only that rim moves. When you smooth a patch, give `fade` so its edge doesn't leave a seam.
- **Radii in object units.** Size brush and proportional radii from the current bounds: an eye-region edit on a 0.09-radius head is 0.01 to 0.02, not 0.05. Read the bounds before choosing a number.
- **Proportional moves stay on the connected surface** (`connected` defaults to true), so a socket edit leaves the eyeball part alone. Masked vertices hold.
- **Inset patches with `select_inset` `region: true`.** Without `region`, `select_inset` insets every face on its own; deleting after it leaves a grid of holes.

## Edits that damaged the surface before

- **Don't smooth a shelf or crease first.** When a scale or move leaves a feature standing off a curved surface (lips widened in the front view, a badge on a sleeve, a hatch on a hull), the crease is the step back onto the curve. Laplacian `select_smooth`, or a wide smooth, only rounds that fold and often makes it worse. Put the form back on the curve first: `follow` on the transform, or `select_shrinkwrap` onto the pre-edit surface with falloff, or a depth move / `select_shrink_fatten` with a wide proportional radius, constrained along the surface's normals. Even the spacing with `select_smooth` `relax` (keeps volume). Only then a light `taubin` with `fade`, compared with the checkpoint; revert if it's worse.
- **Don't smooth a region that holds a second layer.** A sphere or box selection around a mouth, eye or vent also takes the inner walls behind the opening. Smoothing pulls the two layers toward each other and tears the rim. Smooth only the outer surface: intersect the region with `select by normal` facing out, and give `fade`.
- **Front-only smoothing leaves a step.** Smoothing one side of a feature but not its neighbours makes flat, boxy planes that end in a crease. Use `fade` wide enough to cover a few edges, and check the result at the same framing before you go on.
- **An outline corner over an old pocket goes deep.** An outline corner traced over the corner of an old slot takes that slot's depth, and the corner comes out as a sharp flap. Probe the corners after `outline_patch`. Pull a deep corner forward with `select_move` and `proportional`, then smooth with `relax` and `taubin`. Plain Laplacian there flattened the corner into facets.
- **Widening a feature over a curved surface leaves a shelf, and `follow` isn't the cure near relief.** Scaling lips 1.5× wide with falloff kept their depth, so the corners and the lower lip's underside stood off the cheeks as a ledge; smoothing (relax, taubin up to scale 0.016) lowered the surface numbers but didn't remove it. `follow: true` mangled the mouth. Measured on the saved docs: the ellipsoid selection took 205 wall vertices and 47 parting vertices of 467 (it had no normal filter), `follow` then snapped 2339 vertices (467 selected plus 1872 in the falloff), 375 of them (16%) to a face with another normal or beyond 8 rings (inner layer pulled onto the outer skin, 39 across the parting). Fixing that with local `follow` and a skin-only selection did not repair the render (max angle 20° and 16° against 9.8° before), because the nearest-point snap itself pulls the spread back: mean |x| of the selection grew 5.2 mm without `follow` and 4.0 mm with it, the vertical span grew 7.4 mm and 4.2 mm. Select skin only (`select by normal` ∩ the region) before any such move, and use `select_shrink_fatten` / `select_shrinkwrap` for depth.
- **A selection that includes inner layers drags them with the skin.** A box or sphere around a mouth, eye or vent takes the walls, the floor and the far side too (H1's selection was 44% wall vertices). After the box or sphere, run `select_skin` (`direction` toward the viewer, `angle`, `max_turn`, `min_share`): it keeps faces seen first along the view, plus faces reaching them through turns of at most `max_turn` degrees, and drops small patches seen through an opening (a pocket's floor). It needs the opening's rim to turn sharply (default 50° between neighbours); a very soft opening needs a smaller `max_turn`.\n- **Subdivide whole areas, not strips.** A narrow subdivided strip has more edge than inside. Subdivide the whole region, then smooth across its edge with `fade`.
- **Keep `load` in a batch of its own.** `mesh.doc_undo` undoes a whole batch, so undoing a batch that started with `load` empties the document.

## Clothing layers, rig and clips

For a humanoid character, load the `humanoid` skill first: its [MESH.md](../humanoid/MESH.md) has the bare-body workflow and gate to pass before any clothing slot, bone or clip, [RIG.md](../humanoid/RIG.md) the standard skeleton, weights, the root and the weapon bone, and [ANIMATION.md](../humanoid/ANIMATION.md) the clip rules. The notes below are for any character's clothing and kit.

- **A garment is an offset shell.** Select the body faces it covers, `select_duplicate`, `select_separate` (give the garment its own root name), then `select_shrink_fatten` out by the cloth thickness (trousers 11 mm, blouse 18 mm, boots 16 mm, gloves 5 mm). Give hard kit (a vest, a helmet) real thickness with `select_extrude`.
- **Keep clothing outside the skin subtree.** Both `evaluate` and `render_view` include children. A separate coat under `body` added a second skin island to the bare check. Use a slot to control visibility.
- **Shrinkwrap the shell, then smooth it, then push it back out.** `select_subdivide` the separated faces, `select_shrinkwrap {target: body, offset}` (it lands on the body at the offset, unlike a normal offset in a concavity), `select_smooth {mode: taubin, scale: 0.06}` so the cloth bridges the muscle forms, then measure each gap with `cargo run -q -p genos-character --bin layer-gaps --` and push the cloth out where it is short (`--fix`, falloff 0.05 to 0.09 m: a 2 cm falloff left a bump over the clavicle ridge that read as a nipple). `layer_check` does not measure a gap; `layer-gaps` does, with the same ray rule.
- **Small and hard parts are not offset shells.** A shell of the cage faces has a stair-step rim on a part a few faces wide (a sleeve pocket, a shoulder pad, a helmet rim, eyewear). Lay a grid of rays on the surface instead (`soldier-s2-patches`), or generate the part (a quad-sphere dome fitted over the hair for a helmet, a wrapped lens, rounded boxes with lid slabs for pouches) and `import_document` it. On a shell you keep, straighten the rim with `select_smooth_curve {boundary: true}` before `select_solidify`.
- **No poke-through is not contact. Measure the contact.** On the soldier, 0 of 190 pairs failed while every pouch stood 5 to 8 mm off the carrier (median), and the user saw it at once. `soldier-s2-contact` judges each mounted item: the share of its mounting face within 2 mm of the mount, the largest gap, and the smallest (under 0.5 mm the item cuts its mount). It must fail on the old floating kit before you trust it.
- **Bend kit onto its mount; do not place a flat box.** A box set at a radius over a curved helmet hovers at its ends and cuts the shell at its middle. Map each vertex of the item's local box onto the mount: the back face at the mount plus 1.5 mm, the rest of the item at its own depth above that (`soldier-s2-helmet` `wrapped`; `soldier-s2-conform` for pouches). Lay the back's rounded rim flat on the mount too, or the rim reads as a cushion edge 3 to 5 mm off. Then move any stray back-face vertex onto the mount (`soldier-s2-contact --fix`).
- **Cast a mount from just in front of the item.** A ray from 5 cm out met the arm beside a side pouch, and the pouch's lid was pulled out to the sleeve. A strap cast from 25 cm out landed on the sleeve over the hip.
- **Move a stray vertex toward the nearest point on its mount, not along its normal.** At a rim curl the normal looks past the mount: the soldier's cummerbund fix along the normal moved its side 22 to 29 mm off the coat; toward the nearest point, two passes brought it into its 8 to 12 mm window.
- **A strap round a limb is a section of the cloth, not a ring of vertex radii.** Cut the faces with the strap's plane at each edge row and take the largest radius within a bin, over cos(half a bin), so the chord passes over a corner (vertex radii stood the soldier's leg strap 15 mm off; fixed-angle rays missed a cargo pocket's corner by 3 mm). Do not pass over a box on the limb (a pocket, a holster's face): end the strap at the box's edges, or move it over the box's top, as real straps do.
- **Route a chin strap to the front of the chin, and cast each ribbon edge on its own ray.** Through the chin-neck crease it cut 30 mm into the neck; one height for the ribbon's middle put an edge under the skin in the jaw's hollow.
- **A smallest principal axis is not always the depth.** A holster bent round the thigh is as wide as it is deep, so its SVD axis turned 90 degrees. Keep the item's placement axis when the SVD axis is more than 30 degrees from it.
- **Cut a helmet rim from rings, not from a dome's own quads.** Quads kept by "3 of 4 corners above the rim" left a sawtooth rim. Take the upper half of a quad sphere (its rows are closed rings), stretch each meridian so the bottom ring meets the rim, and cast it onto the fitted dome.
- **Gloves fold in the finger webs.** A normal offset of curled fingers crosses itself where two fingers are closer than two glove thicknesses, and the web skin comes out through the glove. Place each glove vertex on its own skin vertex's normal and shrink the offset around a web that pokes through (`soldier-s2-glove-fit`). Move a glove vertex a hair off that normal: a ray along the normal meets the vertex exactly, and whether it hits its corner triangles is luck.
- **One type document, many slots.** `import_document` names the root part for the slot, but two imports of a document that has its own parts clash on the child names. Keep a pouch type document part-less and import it once a slot with `part` and `at`; `set_part_material` after.
- **`mesh_do` takes at most 1024 commands a call, and `save` keeps the document's name** (`save {path}` refuses another stem; copy the document to the asset's name first).
- **Order the slots inside to outside, then check.** `set_slot` once per layer with a distinct `order`. Where two layers overlap, the one with the larger offset is the outer one: a glove under an 18 mm sleeve is inside it. Run `push_inside` then `layer_check` after every new layer.
- **`auto_weights` weights each layer on its own.** A vest vertex and the blouse vertex under it can follow different bones, so the layers part when the body moves. Give rigid kit and the cloth under it one shared weight function (a helmet to `head` alone, a vest from pelvis to chest by height) with `set_weights`.
- **`layer_check` judges your clips too.** Besides the one-bone sweep it poses every clip at each key time and names the worst as `worst_clip_frame` (`walk@0.825`). Read that field first: a sweep failure may be a pose no clip uses. `layer_check {poses: clips, summary: true}` judges only the clip frames and replies with one line per failing pair. In a pose it only judges inner vertices the outer covers at rest, so a sleeve lying against the vest's side is not a failure.
- **Look at a pose before you keep it.** `render_view {clip, time}` draws a clip's frame. Draw each key of a new clip, or the hands and the weapon can be metres apart without a warning.
- **A part name includes its child parts.** `push_inside {inner: gloves}` also moves `glove_l` when that part has `parent: gloves`; the tool refuses a pair where one part nests in the other. Name leaf parts. If a push crumples a cuff (watch `backfacing` in `render_view`), undo it and shape the ring with a scale instead.
- **Mirror with `select_mirror`, not a negative scale.** `select_mirror {axis: x}` (or `normal` and `point`) copies the selected faces across the plane and turns them to face out; a negative `select_scale` turns them inside out. Then `select_separate` the copy into its own part.
- **`select_subdivide` on a selection is linear.** A subdivided box is still a box. Round it with `select_smooth {mode: relax}`.
- **Work in the limb's own frame.** `select_scale {axes: [limb direction], factor: [1, 0.8, 0.8]}` thins a diagonal limb across its length; `select_taper {axis, from, to}` narrows it toward one end in one call. Do not rotate to upright, scale and rotate back.
- **Measure a limb before you detail its end.** Bucket the ring vertices along the limb axis (width and thickness per band). A wrist 16–20 cm wide only showed once the new hand sat in it.

- **Colour the parts so the placed mesh reads.** `set_part_color {name, color: [r, g, b]}` (linear, 0 to 1). A child part with no colour takes its parent's. The document saves the colour, and a placed document draws it. Colour the top part of each layer (body, trousers, blouse, vest, helmet, weapon), then give a child a colour only where it differs. For baked PBR maps, give each part a material too (`set_part_material`, `skills/pbr-materials/SKILL.md`).
- **Texture a character as one atlas.** `unwrap_uvs` (it cuts islands until they are within the stretch limits) and `pack_uvs` on the whole document, bake a base-colour image through those UVs, then `set_texture`. A placed document draws the image only when every face has UVs, so run them again after an edit that adds faces. Paint fine repeats (MOLLE rows, stitching, camouflage) into the texture; modelled, they were finer than the mesh could hold.
- **Keep the bare body intact under removable slots.** Only cull covered body faces on a permanently fused, non-removable outfit. When a character exposes removable slots in the viewer or game, keep the full bare body clean underneath, match clothing weights via `transfer_weights` + rest clearance, and re-check the bare body with `render_view {part: "body"}` and `evaluate {body: "body", separate: [...]}` after any `push_inside` or `subdivide` pass.
- **`layer_check` skips a vertex that sees the outer layer through its own part.** A vertex is through only when the outer layer lies behind it within `reach` and no surface of the inner part lies between (since 2026-12-09). Before that, the back of an eye behind the lens, the inner face of a vest behind its pouches and a hand looking through itself at the hip were all reported (14 of 190 pairs on the soldier). It can still miss a hand hovering over another limb's sleeve with nothing of the hand between: before you move a pose for a glove failure, count surface crossings (inner edges through outer triangles); zero crossings is a false positive.
- **Score poses with the check's own rule.** A box proxy of the vest missed the sleeve cutting it in aim. Skinning the real vertices and casting the same rays as `layer_check` costs about 0.1 s a pose and matches the engine's counts.
- **Give cloth the body's skin.** `transfer_weights {from: body, to: blouse}` copies the weights at the nearest body point to each cloth vertex, so layers bend together. `set_weights` without `vertices` weights the selection.
- **`layer_check` judges the clip sets too.** It reads the clips of the document's clip sets and of each slot's active option (paths from the working directory, so run it from the repository root). Read `poses` and `clip_sets` in the reply: `poses: 0` means no clip was judged. `problems` names a clip set that did not read. Before this, a character whose clips are all in clip sets (the soldier) passed `poses: clips` with no clip judged.
- **Put a character's own clips in the document.** `set_clip` each clip that no clip set holds, so `layer_check` judges it and a person can play it in the mesh viewer's Clips drawer.
- **Show the person the asset.** The mesh viewer (the toolbar's Meshes button, or `open_file` / `open_viewer`) draws the document's texture and part colours, hides or swaps clothing slots and plays clips. Over MCP, `editor_viewer` (`editor.viewer`) runs one viewer action (`do: open_file`, `do: viewer_view` with `clip`, `time`, `wear`, `hide_slots`, `checkpoint`) and replies with what the person sees. Check it after each round that changes what they would look at.
- **Do not `undo` after `load`.** Undo steps into the file's saved history and can revert an older edit. Use `checkpoint_revert` or `load` the file again.
- **Long id lists come as ranges.** A change reply over 64 ids gives `{count, ranges}` (`[first, last]` runs). Select new geometry by those ranges with `select by ids`, not by box. `checkpoint` replies with the new checkpoint only; `checkpoint_list` shows them all.

## Nanite-ready geometry (7 Essential Rules)

Follow these seven rules on every mesh targeting `genos-mesh-build --mode virtual` (the default) and check them with `genos-meshcheck --nanite --asset-role <hero|prop|architecture|foliage>`:

1. **Match the asset-role density tier.** Author triangle density for the asset's role (`hero`, `prop`, `architecture`, or `foliage`). Avoid wasteful uniform subdivision on flat or distant surfaces.
2. **Avoid long, thin sliver triangles.** Keep triangles well-shaped with healthy aspect ratios and interior angles so cluster simplification and rasterization stay clean. Use `junk_report`, `region_remesh`, or edge splits to fix slivers.
3. **Remove hidden and overlapping internal geometry.** Delete occluded interior faces, coplanar duplicates, and unneeded self-intersections that waste cluster area and cause overdraw.
4. **Author at real-world metre scale with unit instance scale.** Build in true metres and place instances at uniform `1.0` scale. Avoid non-uniform scale or extreme instance scales (`< 0.25x` or `> 4.0x`) that distort error projection and raster routing.
5. **Split large objects into modular parts.** Break monolithic props or architecture (for example, exceeding a 16 m bounding diagonal) into modular sub-parts so frustum culling, occlusion culling, and page streaming work at fine granularity.
6. **Keep clean UVs for Lerp UV simplification.** Unwrap and pack with clean chart seams and low distortion so cook-time simplification interpolates UVs cleanly across edge collapses while locking chart seams.
7. **Decouple simple collision.** Never use the high-poly render mesh as a physics collider or load it on the headless server. Ship explicit simple collision shapes (box, sphere, capsule, convex hull, or a `<= 256`-triangle proxy) in the `Sim` subset; `genos-mesh-build --mode virtual` generates a lightweight proxy when none is authored.

## Batching and undo

- `command` takes a list of up to 1024 commands, applied as one transaction. A failure rejects the whole batch and names the failing command, so check the reply before you score.
- Mark the commands whose replies you will not read `quiet: true` (a `selection_load` before each ring op, a whole-mesh `subdivide`). They run as usual and reply `{}`.
- `mesh.doc_undo` undoes one edit: a whole batch. Batch one intent at a time (for example, "flare the neck base") so one undo takes back exactly that intent. A batch that only changes the selection is journaled but is not an undo step, so selecting or deselecting around a render never uses up an undo. `steps` undoes several edits; `redo: true` steps forward again until the next edit.
- Pass `expect_revision` when the next edit depends on what you just read.
- `save` the document to a file after each kept round. A server restart loses open documents; `mesh.doc_open` with `native: {}`, then `load`, brings it back with its references and multires levels.

## Repeatable shapes

Use live selections and sculpt strokes while you search for the shape.
For repeated geometry, a source build can express the relationship directly.
For example, sample the placed vest at each webbing vertex. Give its inner
face a measured clearance. Rebuild after a change to the vest.

- Keep the source, inputs, units, part names and rebuild command together.
- Start with one part in scratch space. Compare it in clay and wireframe.
- Reopen the saved native document. Measure the actual mounted parts,
  including the worst gap and how many vertices the check used.
- Compare the lit result at the same pose, camera and texture resolution.
  Reject a change that hides a visible fault with paint.
- Keep one editable source. Transfer a successful live correction to the
  builder before rebuilding. Test the rebuild in a different folder first.
  A generated document cannot preserve subsequent edits by itself.

## End the session

Run `session-retro`.
