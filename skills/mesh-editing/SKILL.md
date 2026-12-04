---
name: mesh-editing
description: Load before any genos-engine mesh session (mesh.doc_open, mesh.doc_command, mesh.doc_undo). Covers the select, inspect, act and evaluate loop, selection pitfalls, batching and undo, and the rule that you edit live with tool calls, never with scripts that build the model.
---

# Editing meshes through the genos MCP tools

The mesh tools are a deterministic modelling kit. You work the way an artist works in Blender's edit mode: look, select, change, then check. Each command is journaled, so a session can be replayed and undone.

## Start a session

- Load all the mesh skills before the first call: this one, `mesh-hill-climb`, `mesh-critique` and `mesh-references`. Skipping one costs calls: in head rerun 2, `mesh-critique` wasn't loaded and a `render_view` call guessed a field that doesn't exist.
- Run the server headless: `genos-mesh --headless --mcp-port PORT --out DIR`. Call `initialize` and send its `Mcp-Session-Id` header on every later call. A restart gives a new session id and loses open documents, because documents live in memory.
- `mesh.doc_open` with `native.primitive` (cuboid, cylinder, uv_sphere, grid) or `native.import`. Start with the resolution you will need. A 24 by 16 sphere has three or four vertices across a nose. Sculpting needs 64 by 48 or a subdivided level.
- Ask `mesh_commands` for a command's fields rather than guessing. The `mesh.doc_command` tool description lists every command.

## The loop: select, inspect, act, evaluate

1. **Select.** `select` with `by` (box, sphere, normal, part, loop, ring, bone, mirror, grow, shrink, linked) and `op` (set, add, subtract, intersect). Set `select_mode` first: vertex, edge or face. Faces flush their vertices and edges the way Blender's do.
2. **Inspect.** Read the reply's counts, bounds, centroid, normal and components before you act. `selection_inspect` with `png` draws front, side and top views with the selection tinted. Look at the image when the counts surprise you.
3. **Act.** Use an op on the selection: move, scale, rotate (pivot, proportional radius and falloff), extrude, inset, bevel, loop cut, bridge, fill, symmetrize, shrink or fatten, smooth, or the deforms and `brush`.
4. **Evaluate.** Rescore (see `mesh-hill-climb`), render, critique (see `mesh-critique`), then keep the change or undo it.

## Selection pitfalls seen in live sessions

- **Selecting by normal catches more than you meant.** "Faces facing up" on a body also takes the tops of the arms and shoulders. Intersect the normal selection with a box around the region you meant: `op: intersect`.
- **An extruded cap is a dome, not a flat ring.** After `select_extrude` on a sphere's cap, a box just under the cut picks only the inner vertices. Inspect the bounds, then widen the box to the whole moved cap.
- **Scaling the end of a tube tapers the whole tube.** Flaring a neck base by scaling the bottom cap slopes every wall up to the next ring. Pull the cap back first, then extrude a short new segment and scale that, so the flare stays at the end.
- **Box limits are in world units.** Read the current bounds from the last reply. Don't reuse numbers from a mesh at another scale.
- **The selection persists between calls.** A `brush` with a selection only touches the selection. Use `select by none` before free strokes.

## Structure first, surface last

Head round 9's retro (`docs/systems/mesh-kernel.md` and the r9 root-cause list) found that tool calls diverged from intent mostly because structure was sculpted rather than modelled. The rules:

- **Block out with mesh ops, not brushes.** Masses, proportions, sockets, the jaw angle, the neck and feature placement are `select_move`, `select_scale`, `select_rotate` with `proportional`, `select_extrude`, `select_inset_region`, `select_to_cylinder`, `select_shrinkwrap` and loop cuts on a low mesh with edge loops where the features go. Brushes are for surface detail only. If a brush moves anything by more than about 5% of the object's size, it is doing structure: stop and use a mesh op.
- **Features are parts or cut-and-bridged openings, not bumps.** An eye is an eyeball part plus a skin opening whose rim (`select_boundary`, saved with `selection_save`) is shaped and shrinkwrapped onto it with `falloff`. A mouth is a line cut into the skin with the lips pulled from the skin around it. Don't add floating spheres or blocks for features the skin should form.
- **Check the block-out before any multires.** Front, side and 3/4 renders against photo references (`mesh-references`), plus `reference_score` overlays. A silhouette that doesn't read as the subject won't be rescued by sculpting.
- **Structure before openings.** An opening (a nostril, a vent, an exhaust, a knot hole, a socket) sits on a surface that already faces the way the opening points. Build that surface first as structure: a downward-facing underside, a flat end cap, a rear panel. If the profile only has a long slope there, an opening cut into it faces the wrong way, whatever the tool.
- **Pick an opening's faces by normal, not by a probe.** A front `probe` returns the surface facing the camera, which is often the wrong side of a corner. Select with `by: normal`, `direction` set to the opening direction and `angle` about 35, then `op: intersect` with a sphere or box around the region. Read the reply's `normal` before you inset: if it doesn't point the opening's way, the structure is missing. Fix that first.
- **Check an opening from its own side.** Take a feature close-up looking into the opening, plus one from the main view. An opening meant to face down shouldn't read as a hole from the front.
- **Verify automatic landmarks before acting on them.** A detector's landmark delta is a hint. Compare it with the photos and the subject's standard proportions before moving a feature by it.
- **Block a feature out from its outline first, then sculpt.** When a feature's shape is wrong (lips that are a boxy slot, a hard philtrum bar, a flat brow, a square eye), moving points by a millimetre won't fix it. Re-block it:
  1. Register the region's reference so it lines up with the mesh: `region_set` `crop` until the feature sits where the mesh's does in `focus`. Anchor the scale on neighbours the mesh already has right, not on the wrong feature itself.
  2. Trace the outline on the reference with `outline_trace` (`region`, points in the image's own pixels, `mirror` for a symmetric feature, `png` to check the red trace over the render and the reference).
  3. Lay it with `outline_patch` (`region`, the same points): `parting` for lips, lids or a panel split (rings close onto a sunk line; `taper: false` for a groove such as a philtrum), `open` for an opening, or a centre for a dome. Give `depth` so only the old faces just behind the outline go.
  4. Smooth the new patch with `select_smooth` (`relax`, then `taubin`, with `fade`), then gate it.
  5. Only then sculpt the details on the new loops (`layer_along`, `select_slide`, `select_loop_profile`).
  The parting line is saved as a feature line, so gate with `surface_quality` `exclude_intended: true`. Mark other deliberate creases with `feature_mark` so the check doesn't score them as damage. Lines you mark yourself count as intended, so mark only creases the reference shows.
- **Save before restarting the server.** Documents live in memory. `save` first, then `load` the saved file after the restart. That resumes the same document; it isn't rebuilding it.
- **Subdivide where detail goes.** Before cutting a feature, `select_subdivide` the patch around it, so the rim has enough vertices to take the shape (an eye opening needs about 16 rim vertices).

## Detail type to tool

`docs/systems/mesh-tool-coverage.md` lists the operators humans use to solve modelling problems, with what we have. Its section "What the missing and partial tools solve" says what each missing tool is for and which of our struggles it would have eased. Find the detail or problem below, use the tools we have, and when the right tool is one we lack, log it in the retro rather than faking the detail with many small moves.

| Detail or problem | Use now | Would help (missing or partial) |
|---|---|---|
| Feature whose block-out is wrong (lips, eye, brow, vent, hatch) | `outline_trace` on the region's reference, then `outline_patch` (`parting`, `open` or centre) | |
| Opening (eye, mouth, nostril, vent) | `outline_patch` `open` from a traced outline; or `select` by normal ∩ region, `select_inset_region`, `select_extrude` (`round_outline`), `select_outline_loop` + `select_loop_profile` for its rim | |
| Parting line (closed lips, lid line, panel gap) | `outline_patch` `parting` when re-blocking; `select_knife` with `points` along the line, and `depth` and `width` for a groove on existing faces; `select by path` with `snap` and `corridor` to pick a line | rip / edge split |
| Rim that varies (helix, lip border, arch lip, leaf edge) | `select` `by: loop` (or `select_outline_loop`), then `select_loop_profile` (`relative`, `toward`); `select_slide` to place a border or crease along the surface | directional select by path |
| Ridge, fold or crease (brow ridge, lid crease, philtrum) | `outline_patch` `parting` with `taper: false` for a groove between two ridges; `select_loop_profile` height on a loop, `brush_stroke` crease; `feature_mark` an intended crease; `select_smooth` with `fade` after | draw sharp; crease in shading and subdivision |
| Full soft mass or a rolled border (upper lip, vermilion roll, brow ridge, muscle) | `layer_along` (points, height, width, soft) for a strip along a line; `select_move` with `proportional` for a blob | clay |
| Long protrusion (lobe, horn, toe, branch) | `select_extrude_steps`, `select_move` with `proportional` | snake hook, skin, curve to mesh |
| Gross form of a feature against its reference (too narrow, thin, wide) | `outline_fit` (overlap and ratios against the traced outline, `png` overlay), then `select_scale` / `select_move` with `proportional` | |
| Mass and proportion | `select_move` / `select_scale` / `select_rotate` with `proportional`, `select_shrinkwrap` | lattice / cage deform |
| Detail smaller than the faces (philtrum, rivet, pore) | check `focus`'s `mean_edge`, then `select_subdivide` the region | dyntopo, stamp / alpha |
| Faceting or stretched faces | `select_smooth` (`scale`, `fade`), `select_subdivide` | remesh, mark sharp / crease with subdivision surface, grid fill |
| Joining two parts (neck to jaw, ear to head) | `select_bridge`, `weld` | boolean union, merge by distance on a selection |
| Panel seam, rivet row, greeble | `select_knife` (`depth`, `width`) for the seam; stopgap `select_array` for rivets | rivets along a path, array along a curve, greeble scatter |
| Hard-surface edges | `select_bevel` | select sharp edges, weighted normals, bevel vertices |
| Round part from a profile (hub, wheel, barrel) | primitives + `select_loop_cuts` | spin / screw |

## Detail passes: one region at a time against its reference

2D references are inspiration, not blueprints. Ignore their guide lines and dimensions. Capture every key detail they show, then judge each one by eye.

1. **Isolate.** Make a region with `region_set`: name, center, radius, view (`yaw`, `pitch`), and the `reference` image with the `crop` that shows the same part (fractions `[left, top, right, bottom]`).
2. **Inventory.** Look at the crop and list every detail it shows there as `details`. Name things you can see, not measurements.
3. **Gross form before detail.** Before working on any detail, compare the region's overall size, proportions (width, height, thickness, projection) and silhouette with the reference crop at the same scale:
   - Register the crop's scale on something the mesh already has right, such as the eye spacing on a face or a hull's length on a ship. Don't register it on the feature you're judging: a crop scaled to fit a too-narrow mouth makes the traced mouth too narrow as well.
   - Trace the feature's outline with `outline_trace` and check the red trace over the render.
   - Run `outline_fit` with the same `region` and `outline`, on the feature's faces (the selection or a `part`). It replies with `iou` (overlap of the mesh's silhouette and the trace in that view), `width_ratio`, `height_ratio` and `area_ratio` (mesh over reference), and `offset`. `png` draws the trace in red and the mesh outline in cyan.
   - For thickness and projection, run it again in a side region with a side trace.
   - If a ratio is off by more than about 10%, or `iou` is under about 0.8, fix the gross form first with large mesh ops (`select_scale`, `select_move` with `proportional` wide enough that the edges blend into the neighbours). Then measure again.
   - **Never tick a detail `reads` while its region's gross form is off.** Lips with perfect cupid's-bow peaks that are half the reference's width don't read as the subject's lips.
4. **Focus.** `focus` with `region` draws the region alone (faces outside it are dropped, so nothing in front hides it) beside the crop, in one image, and replies with the checklist. It also replies with `mean_edge`: a detail narrower than about two edges can't show, however carefully you move vertices. If the philtrum or a rivet is smaller than that, subdivide the region locally first (`select_subdivide` on the region's faces).
5. **Iterate per detail.** Pick one `todo` or `wrong` detail, make the smallest edit for it, `focus` again, then `region_tick` it `reads` or `wrong` with a note saying what's off. Only tick `reads` when the side-by-side image shows it, judged on the whole region beside the reference at the same scale, not only the one detail. The inventory is saved with the document and survives checkpoint reverts.
6. **No-regression gate, after every pass.** Render the whole region with `focus` at the same framing as the last kept pass, and put the two side by side with the reference. Run `surface_quality` on the region too (`ball` or `selection`, and `exclude_intended: true` once there are feature lines; use the same settings for both passes you compare), and look for faceting, slivers, seams and boxy planes. If the overall look or the surface got worse, revert to the checkpoint, even when one detail improved. Never tick a detail `reads` while the surface around it got worse. A pass that fixes the lip line but stair-steps the upper lip and cheeks is a failed pass.
7. **Retro after the pass.** See `session-retro`. Sort every struggle as: tool too rigid (add parameters), tool missing (add a generic tool), right tool missed (fix this skill's detail-to-tool map), or tool not doing what it claims (add a regression test of the expected effect, then fix it).

Face example, the lips: the region is centred on the mouth, yaw 0 and a second view at yaw 35. The details are full upper lip, cupid's bow peaks, philtrum columns and groove, lip corners tucked in, lower lip fuller than the upper, and the mentolabial fold.

Hard-surface example, a spaceship hatch: the region is the hatch, yaw facing it. The details are panel seam around the hatch, bevelled edge, rivet row along the seam, hinge greeble, recessed handle and warning-stripe panel line.

## Parameter scale rules

- **Give heights, not strengths.** `brush_stroke` `strength` is per dab, and dabs stack: at the default spacing 0.25 the centre line rises about 3.5 × strength, and halving the spacing doubles it. For draw and inflate, pass `height` (the world rise) instead.
- **Stroke rows at most 0.7 × radius apart.** Wider rows leave valleys between them: bands that later read as ripples. Better still, cover an area with a mesh op or one broad stroke, not rows.
- **Smooth to a scale, not a repeat count.** `select_smooth` with `scale` (the world wavelength to remove) and `mode: taubin` takes bands out and keeps the form. Taubin by `repeat` keeps any wave longer than about nine edges, relax removes no relief, and plain Laplacian shrinks the volume.
- **Give shape values relative to the feature.** A millimetre guessed for one feature is wrong for the next: ear profile widths of 1 to 4 mm on a 47 mm ear barely showed. Where a tool takes `relative: true` (`select_loop_profile`), give heights, widths and falloff as fractions of the rim's span (the reply reports it). For example, a lobe is about 0.15 of the ear's span and a helix rim about 0.05. Elsewhere, read the feature's bounds first and work out world values from fractions, not from habit.
- **Shape a rim, not a blob.** To vary an edge around a feature (a helix, an arch lip, a leaf edge), use `select_loop_profile`. To shape one opening inside a patch, `select_outline_loop` with a point inside it first, so only that rim moves. When you smooth a patch, give `fade` so its edge doesn't leave a seam.
- **Radii in object units.** Size brush and proportional radii from the current bounds: an eye-region edit on a 0.09-radius head is 0.01 to 0.02, not 0.05. Read the bounds before choosing a number.
- **Proportional moves stay on the connected surface** (`connected` defaults to true), so a socket edit leaves the eyeball part alone. Masked vertices hold.
- **Inset patches with `select_inset_region`.** `select_inset` insets every face on its own; deleting after it leaves a grid of holes.

## Edits that damaged the surface before

- **Don't smooth a region that holds a second layer.** A sphere or box selection around a mouth, eye or vent also takes the inner walls behind the opening. Smoothing pulls the two layers toward each other and tears the rim. Smooth only the outer surface: intersect the region with `select by normal` facing out, and give `fade`.
- **Front-only smoothing leaves a step.** Smoothing one side of a feature but not its neighbours makes flat, boxy planes that end in a crease. Use `fade` wide enough to cover a few edges, and check the result at the same framing before you go on.
- **An outline corner over an old pocket goes deep.** An outline corner traced over the corner of an old slot takes that slot's depth, and the corner comes out as a sharp flap. Probe the corners after `outline_patch`. Pull a deep corner forward with `select_move` and `proportional`, then smooth with `relax` and `taubin`. Plain Laplacian there flattened the corner into facets.
- **Subdivide whole areas, not strips.** A narrow subdivided strip has more edge than inside. Subdivide the whole region, then smooth across its edge with `fade`.
- **Keep `load` in a batch of its own.** `mesh.doc_undo` undoes a whole batch, so undoing a batch that started with `load` empties the document.

## Batching and undo

- `command` takes a list of up to 1024 commands, applied as one transaction. A failure rejects the whole batch and names the failing command, so check the reply before you score.
- `mesh.doc_undo` undoes one edit: a whole batch. Batch one intent at a time (for example, "flare the neck base") so one undo takes back exactly that intent. A batch that only changes the selection is journaled but is not an undo step, so selecting or deselecting around a render never uses up an undo. `steps` undoes several edits; `redo: true` steps forward again until the next edit.
- Pass `expect_revision` when the next edit depends on what you just read.
- `save` the document to a file after each kept round. A server restart loses open documents; `mesh.doc_open` with `native: {}`, then `load`, brings it back with its references and multires levels.

## No scripts that build the model

Every edit is a live tool call that you chose after looking at the previous result. Don't write a program that emits the mesh or a long precomputed command list for a figure. Small shell helpers are allowed: a curl wrapper, a server restart, a scorer that prints one line. Replaying a recorded session is allowed too. Whatever a session learned goes into the skills and the tools, not into a script.

## End the session

Run `session-retro`.
