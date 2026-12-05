# Mesh and sculpt tool catalogue

When to reach for each native `mesh.doc_command`, when not to, and which overlapping tool to use instead. Field schemas live in `mesh_commands`; this file is the map of *jobs*. A new tool has to match something in Blender's standard set, or replace a run of awkward calls, or be an agent-native shortcut (precise numeric, measured-against-photo, or a batch) that is justified below. Do not pile up one-off commands.

Inventory on `mesh-sculpt` at the time of this catalogue: **157** native document commands, plus **23** MCP `mesh_*` wrappers. After this pass: **158** command names (new alias `inflate_part` for `thicken_part`; no live command culled). The dead `add_primitive` arm that still accepted only `position` was removed; `position` is now an alias for `at` on the live command.

## Overlap decisions

| Cluster | Tools | Decision | Why |
|---|---|---|---|
| Inflate vs fatten vs solidify | `thicken_part` / `inflate_part`, `select_shrink_fatten`, `select_solidify` | **Keep all three; rename in place.** `inflate_part` is now the name to use; `thicken_part` stays as the older name. Do not fold into fatten. Do not treat any of them as a shell except `select_solidify`. | Artists use Alt+S (shrink/fatten) on a selection in world units, and Solidify to give a sheet a back and a rim. `inflate_part` is agent-native: a whole named part, including linked mirrors, by a fraction of its mean radius. It never added a shell; the old name was wrong. Folding it into fatten would drop relative units and linked-part behaviour. |
| Clay strip vs clay-strips brush | `layer_along`, `brush_stroke` `clay` / `clay_strips` | **Keep both.** | `layer_along` is a measured strip (height/width in mm, flat top, known reach). That is an agent-native, CAD-like deposit along a polyline. `clay` / `clay_strips` are Blender sculpt brushes: a path of dabs with falloff, spacing and jitter, for building mass by feel. Use the measured strip when the roll has a size; use the brush when laying clay. |
| Smooth vs fit-relax | `select_smooth` (`laplacian` / `relax` / `taubin`), `select_smooth_curve`, `select_band_smooth`, `brush_stroke` `smooth` / `relax` / `taubin`, `loop_to_outline` `relax` | **Keep all.** `loop_to_outline`'s `relax` is not a second smoother. | Artists have Smooth Vertices, a curve smooth on a rim, a band-limited polish, and a smooth *brush*. `loop_to_outline` `relax` is a post-fit step: the rim is held and only the interior is evened so a concave outline does not fold. Reaching for `select_smooth` after the fit is the general tool; the parameter just saves that step at the boundary. Sharing internals later is a proposal, not a user-facing merge. |
| Outline pipeline | `outline_snap`, `outline_trace`, `outline_extract`, `outline_fit`, `outline_deviation`, `outline_patch`, `loop_to_outline`, `outline_snap` (points), `conform_warp` | **Keep all; they are stages, not duplicates.** | Snap and extract *get* a 2d outline. Trace polishes a drawn one. Fit and deviation *measure*. Patch *builds* faces. `loop_to_outline` *moves an existing ring* onto the silhouette. `conform_warp` is the multi-view, whole-form warp. See [Warp and fit](#warp-and-fit). |
| ID commands vs select ops | `delete_faces`, `extrude_faces`, `inset_faces`, `loop_cut`, `bevel_edges`, `subdivide`, `weld`, `translate_vertices` vs the `select_*` ops | **Keep both for now.** Prefer `select_*` in a live session. | Artists work from a selection. The ID forms are the older script interface (`faces`, `vertices`, `edge` in the command). They are not accidental copies, but they overlap. Culling the ID forms is a later proposal: they still appear in docs, the `mesh_doc_command` blurb, and tests. |
| Dab vs stroke | `brush`, `brush_stroke` | **Keep both.** | `brush` is one dab at a centre (a click). `brush_stroke` is a path of dabs (a stroke), with spacing, height, mirror, project, refine. Same kinds. Use the stroke almost always; the dab is for a single, placed hit. |
| Inset / extrude / loop-cut variants | `select_inset` vs `select_inset_region`; `select_extrude` vs `select_extrude_individual` vs `select_extrude_steps`; `select_loop_cut` vs `select_loop_cuts` vs `select_offset_loop_cut` | **Keep all; distinct Blender ops.** | Region inset, individual face extrude, and a stepped extrusion are different jobs. Offset loop cut is support loops; `select_loop_cuts` is several cuts at once. |
| Remesh | `region_remesh`, `voxel_remesh`, `select_subdivide` / `subdivide`, `multires_*` | **Keep all.** | Subdivide/multires *add* level on existing topology. `region_remesh` remeshes a patch with a fixed border (isotropic triangles, then quads). `voxel_remesh` rebuilds from a volume (boolean-like unions, even triangles). |
| Evaluate | `check`, `evaluate`, `reference_*`, `outline_fit` / `outline_deviation`, `surface_quality`, `junk_report`, `loop_report`, `pole_report`, `ripple_report`, `seam_check`, `layer_check`, `render_view`, `probe`, `selection_inspect` | **Keep all.** | Each answers a different question (export checks, rig/clothing, photo match, local damage, a picture). Do not use a silhouette IoU as a topology gate, or a render as a substitute for `junk_report`. |
| MCP runtimes | `mesh_doc_command` vs `mesh_command` / `mesh_edit` | **Keep both.** | `mesh_doc_*` is the native kernel document this skill uses. `mesh_command`, `mesh_edit` and the `mesh_object` family talk to the linked mesh-workbench workspace in the editor. They are not two names for one dispatcher. |
| `mirror` vs `symmetrize` | both | **Keep both.** | `mirror` duplicates the whole mesh across an axis and welds. `symmetrize` copies the selection across a mid-plane, in place. |

### Left as proposals (not done in this pass)

- Cull the ID-based edit commands once callers and the `mesh_doc_command` description move to `select_*`.
- Drop the `thicken_part` name after agents have switched to `inflate_part`.
- Share Laplacian internals between `select_smooth` `relax` and `loop_to_outline` `relax` (no user-facing change).
- Whether `brush` (single dab) can become `brush_stroke` with a one-point path, if every dab parameter is representable on a stroke.

---

## Documents

Session, undo, help, and which MCP tool actually runs a command.

### MCP wrappers

- **`mesh_docs`** — list open documents (name, revision, kind). Use when checking what is already open. Don't use it as a command catalogue (`mesh_commands`). Blender: no direct equivalent (editor file list). Params: none.
- **`mesh_doc_open`** — hold a document under a name: `workspace`, `native` (empty, primitive, or import) or `asset`. Use to start a native modelling session. Don't reopen a name that is already open. Prefer `add_primitive` on an open doc to drop a second starter into the same mesh. Blender: File → Open / add primitive to the scene, but the document is in-memory. Params: `name` (required), one of `workspace` / `native` / `asset`.
- **`mesh_doc_close`** — close the named document (journal goes; files stay). Use when finished or to free a name. Don't close to undo (`mesh_doc_undo` or `checkpoint_revert`).
- **`mesh_doc_journal`** — edits since open. Use to see what landed. Don't use it as undo.
- **`mesh_doc_command`** — run one native command, or a list of up to 1024, on the named document. **This is the tool the rest of this catalogue is about.** Use it for every select / inspect / act / evaluate call. Don't send workbench-only commands here. Params: `name`, `command`, optional `author`, `expect_revision`, `timeout_s` (a still-running command replies `{job, status: running}`; collect with `job_status`).
- **`mesh_doc_undo`** — step the document journal back (`steps`) or forward (`redo`). Use after a rejected edit. Don't send `{"command":"undo"}` to `mesh_doc_command` (it is refused and points here). Blender: Ctrl+Z / Shift+Ctrl+Z.
- **`mesh_doc_place`** — draw the open mesh in the scene at a transform. Use to look at it in the engine view. Don't use it to edit.
- **`mesh_commands`** — help: list commands and fields, or one command's schema. Use instead of guessing fields. Don't confuse with `mesh_docs` (open documents) or `mesh_command` (runs a workbench command).
- **`mesh_help`**, **`mesh_context`** — editor-side help and current context. Use when working in the mesh scene. Don't use them as a substitute for this catalogue's "use when".
- **`mesh_preview`** — try a list of commands on a copy; `commit` or `discard`. Use to preview a risky batch as one undo step. Don't preview instead of a checkpoint when you may want to hop back later.
- **`mesh_command`**, **`mesh_edit`**, **`mesh_object`**, **`mesh_select`**, **`mesh_material`**, **`mesh_rig`**, **`mesh_animation`**, **`mesh_query`**, **`mesh_document`**, **`mesh_view`**, **`mesh_selection`**, **`mesh_pick`** — mesh-workbench and the in-engine mesh viewer, not the native `mesh_doc_command` dispatcher. Use when the session is a workbench workspace in `genos-mesh`. Don't use them for a native ear / head sculpt document; that is `mesh_doc_*`.

### Native document I/O and bookkeeping

- **`describe`** — counts, part count, topology failures. Use as a cheap health check. Don't use it as a photo-fit score (`outline_fit`, `reference_score`).
- **`read`** — every id and position. Use when you need ids. Don't dump this every round (huge). Prefer `selection_inspect` and `part`.
- **`save`**, **`load`** — write or resume the native document. Use before a server restart (documents live in memory). Don't `load` over uncommitted work you still want.
- **`checkpoint`**, **`checkpoint_list`**, **`checkpoint_revert`**, **`checkpoint_prune`** — named restore points with a note and optional score. Use before a risky pass and to hop back. Don't confuse with `mesh_doc_undo` (journal steps) or `save` (file). Agent-native (Blender has no first-class scored checkpoints). Params: `name`, `note`, `score`.
- **`add_primitive`** — build a cuboid, cylinder, uv_sphere or grid *into the open document*, optionally `rotate` (degrees, x then y then z), `at` (world position), and `part` (new part; also becomes the selection). Use this to drop a starter into the current mesh. Don't open a new document for each primitive. `position` is the older name for `at`; don't give both. Blender: Add → Mesh, but placed into the same object. Params: `primitive`, `at`/`position`, `rotate`, `part`.
- **`add_feature`** — low-poly starter part: `eyeball`, `lid_shell`, `nostril` or `ear`. Use to block a feature before sculpting. Don't use it as the finished feature; retopo or sculpt on top. Agent-native starters. Params: `kind`, `name`, `center`, `size`, `facing`.
- **`undo`** / **`redo`** as commands — **not** document commands; the dispatcher refuses them. Use `mesh_doc_undo`.

### Parts, slots and seams

- **`add_part`**, **`part_add_verts`**, **`rename_part`**, **`set_part_parent`**, **`set_part_relation`**, **`remove_part`**, **`parts`**, **`part`** — named vertex sets (nestable; unique, mirrored or instance). Use to keep an ear, lid or panel addressable. `part` is the summary (`vertices: true` for ids). Don't thicken a part when you meant to select it (`select` `by: part`).
- **`inflate_part`** (older name **`thicken_part`**) — move the part's verts along normals by `amount` × mean radius; linked mirrors and instances follow. Use to puff or shrink a *closed* part as a whole (a forearm, a closed eyeball). **Don't use it to give a sheet a thickness or a rim** — that is `select_solidify`. Don't use it for a local Alt+S of a selection — that is `select_shrink_fatten` (world units, optional falloff). Blender: no exact equivalent (a part-wide shrink/fatten with a relative amount); agent-native. Params: `name`, `amount`.
- **`seam_add`**, **`seam_remove`**, **`seam_select`**, **`seam_check`** — part-to-part seams. Use when joining or checking a clothing or panel join. Don't use `mark_seams` (UV seams) for a construction seam.
- **`set_slot`**, **`set_active`**, **`slots`**, **`layer_check`**, **`push_inside`**, **`layer_along`** is under sculpt; **`layer_check`** checks clothing poke-through. Use `layer_check` after dressing. Don't use it as a generic intersection test.

---

## Selection

- **`select_mode`** — `vertex`, `edge` or `face`. Set this first. Faces flush their vertices and edges as in Blender.
- **`select`** — pick by `all`, `none`, `ids`, `part`, `object`, `material`, `box`, `sphere` (or ellipsoid), `normal`, `loop`, `ring`, `uv_island`, `bone`, `mirror`, `boundary`, `non_manifold`, `path`, `outline` (lasso in a view), plus steps `grow`, `shrink`, `linked`. Combine with `op`: set, add, subtract, intersect. Use this for almost every selection. Don't use a lone `by: normal` on a body (it catches more than the region); intersect with a box or sphere. Invert is `op: subtract` from `all` (two calls; there is no one-shot invert). Blender: the Select menu, B/C, L, Ctrl+Num+, loop/ring. Params: `by`, `op`, and the by-kind fields (`center`, `radius`, `direction`, `angle`, `edge`, …).
- **`select_skin`** — keep the outer skin, drop pocket floors. Use when a box also grabbed inner layers. Don't use it as a general shrink. Params: `direction`, `angle`, `max_turn`, `min_share`.
- **`select_boundary`** — open borders of the selection. Use for a rim, a hole, a sheet edge. Don't use it to pick a silhouette (`select_outline` / `select_outline_loop`).
- **`select_outline`**, **`select_outline_loop`** — the outline of a face patch, or the nearest outline loop. Use to grab a feature's rim after a patch or opening. Don't confuse with `select` `by: outline` (a lasso) or `outline_trace` (a 2d reference curve).
- **`selection_save`**, **`selection_load`**, **`selection_inspect`** — store a selection, recall it, or report counts / bounds / centroid / components, with optional `png` (front, side, top, selection tinted). Use inspect *before* acting when counts surprise you. Don't use the png as a photo-fit (`render_view` + `reference_score` / `outline_fit`). **`selection_load` only restores the component for the current `select_mode`.** A loop saved in edge mode loads as empty in face mode; the reply then includes `warning` and `saved_mode` telling you to switch to the saved mode and load again. Set `select_mode` to the mode you saved in before loading. Params: `name`, `op` (default set).
- **`focus`** — frame a region or feature for a close-up. Use with `render_view` or a region's crop. Don't use it as a transform.
- **`mask_paint`**, **`mask_selection`**, **`mask_invert`**, **`mask_blur`**, **`mask_clear`**, **`mask_info`** — sculpt masks (hold or isolate). Use with brushes (`lock` / `only`) and to protect a rim. Don't use a mask when a saved selection would do for a mesh op. Blender: masking in sculpt mode.
- **Region helpers** — `region_set`, `region_list`, `region_tick`: named regions with a reference, crop, and tick status. Use to register a photo to a feature. Don't fit an outline against faces you just lassoed from that same outline (`outline_fit` will say `circular`).

---

## Transform

- **`select_move`**, **`select_scale`**, **`select_rotate`** — the everyday transforms, with `pivot` (median, bounds, or a point) and optional `proportional` (`radius`, `falloff`, `connected`) and `follow` (wrap a spread or slide around the pre-move surface; not for pushing mass out). Use these for structure and proportion. Don't use a brush to move more than about 5% of the object's size. Blender: G/S/R with proportional editing. A crease after a scale on a curve: use `follow`, or shrinkwrap, then smooth last.
- **`translate_vertices`** — move explicit vertex ids by `delta`. Use only when you already have ids and no need of a selection or falloff. Prefer `select_move`. Blender: the same move, scripted by index.
- **`select_shear`**, **`select_randomize`** — shear along an axis; jitter verts. Use sparingly (hard-surface taper, bark noise). Don't randomize a face you still need smooth.
- **`select_shrink_fatten`** — move the selection along normals by a world `distance`, optional `proportional`. Use for thickness and projection (Alt+S), and for a local puff of a region. Don't use it to add a back side (`select_solidify`). Don't use it for width/height in the surface's plane (`select_scale`, with `follow` only on plain skin). Don't use `inflate_part` when you have a selection and a millimetre amount. Blender: Shrink/Fatten (Alt+S).
- **`select_push_toward`** — close a rim or edge onto a part (lid onto a ball) with `offset`. Use after an extrude when a gap needs to meet a part. Don't use shrinkwrap when the target is a named part and you want a uniform offset; don't use fatten (that ignores the target).
- **`select_shrinkwrap`** — project verts onto another surface, with falloff and optional project direction. Use for retopo, a feature onto a head, clothes, a spread back onto a curve. Don't use nearest-point in a tight concavity (project along normals). Blender: Shrinkwrap modifier as a one-shot.
- **`select_to_sphere`**, **`select_to_cylinder`** — pull the selection toward a sphere or cylinder. Use in block-out for a ball, a lid, a limb, a barrel. Don't use them to place a feature (`add_feature` / `outline_patch`).
- **`select_slide`** — slide verts/edges along adjacent edges, on the surface. Use to place a crease or to move a pole onto a flatter area. Don't use a free move when the surface must stay (slide keeps it). Blender: G G edge slide. Topology-slide / Slide Relax is still only partial.
- **`select_array`** — repeat the selection in a straight line. Use for a row of vents or treads. Don't use it for rivets on a curve (array along a curve is missing).
- **`symmetrize`** — copy one side of the selection across a mid-plane. Use throughout block-out and cleanup on a symmetric subject. Don't use `mirror` (that duplicates the whole mesh). Blender: Mesh → Symmetrize.
- **`mirror`** — duplicate the mesh across `axis` and weld. Use when building one half then mirroring into a new half. Don't use it to tidy an already-mirrored mesh (`symmetrize`). Params: `axis`, `weld_distance`.
- **`select_loop_profile`** — vary height and width around a selected loop (`relative`, `toward`). Use for a helix, an arch lip, a leaf edge, a rim that is not a constant roll. Don't use a constant fatten or a single `layer_along` when the profile changes around the loop.

---

## Topology

- **`select_extrude`**, **`select_extrude_individual`**, **`select_extrude_steps`**, **`extrude_faces`** — extrude a region (together), each face on its own, or a stepped pull (`select_extrude_steps`). `round_outline` rounds the new rim. Use for lobes, necks, lips pulled from skin, any new mass that needs faces. Don't extrude and then scale a tube's end to flare it (pull back, extrude a short segment, scale that). Prefer the `select_*` forms. Blender: E, extrude individual, several E in a row. Params: `distance` / step counts; see `mesh_commands`.
- **`select_inset`**, **`select_inset_region`**, **`inset_faces`** — inset faces, or inset a region as one (Blender's region inset). Use to cut a rim around an opening or a panel. Don't inset when you needed an extrude (inset stays in the surface). Prefer `select_inset_region` for a socket or a vent.
- **`select_bevel`**, **`bevel_edges`** — bevel edges (`width`, `segments`, `profile`). Use for hard-surface edges and rounded rims. Don't bevel a loop you only wanted to cut (`select_loop_cut`). Blender: Ctrl+B.
- **`select_loop_cut`**, **`select_loop_cuts`**, **`select_offset_loop_cut`**, **`loop_cut`** — one cut across a quad ring, several at once, or a support loop on each side of an edge (`offset` or `distance`). Use to add flow and to hold a sharp edge (closer support loops = sharper). Don't use subdivide-all when only one ring needs a cut. Blender: Ctrl+R, Offset Edge Loop Cut.
- **`select_bridge`**, **`loop_bridge`** — bridge two closed loops of the same count; or two boundary chains (open or closed, any counts; the shorter is split; `segments` rows; refuses a twist). Use to join a neck to a jaw, an ear root to the head, a strip into a rim. The selection becomes the new strip, ready to smooth. Don't weld two rims that should stay a tube (`select_bridge` / `loop_bridge` first). Blender: Bridge Edge Loops; `loop_bridge` is the more forgiving, agent-native variant.
- **`select_fill`**, **`select_grid_fill`** — fill a hole, or grid-fill a rectangular hole so quads continue the flow. Use grid-fill when the hole is a quad boundary; fill for a simple cap. Don't fill an ear hole so the rim fuses all the way around to the head (join only at the root; leave a gap behind the free rim).
- **`select_delete`**, **`delete_faces`**, **`select_dissolve_faces`**, **`select_dissolve_edges`**, **`select_merge`**, **`select_weld`**, **`weld`** — delete, dissolve (keep the surrounding surface), merge, or weld by distance. Use dissolve for cleanup after cuts; weld/merge for coincident verts; delete when the faces should go. Don't weld two parts that still need a bridge (you will crush the join into a blob). Limited dissolve and selection-only merge-by-distance are still partial.
- **`select_duplicate`**, **`select_separate`** — duplicate in place, or separate faces into a new part (Blender P). Use to start clothing from body faces. Don't duplicate when you meant to extrude (duplicate does not connect).
- **`select_solidify`** — give a *sheet* a thickness: copy the selected faces back along their own normals, and add rim faces at the open border. Use for an ear flap, a fender, a panel, a lid. Don't use `inflate_part` / `thicken_part` for this (those only move existing verts). Don't solidify a closed volume (you already have two sides). Blender: Solidify modifier as a one-shot. Params: `thickness` (world units, above zero). Select the sheet's faces first.
- **`select_knife`**, **`select_knife_project`**, **`select_bisect`** — cut a path on the surface (`depth` and `width` for a groove), project a 2d outline along a view (or a region's reference; `spacing` is the step), or bisect with a plane. Use knife for a parting line or panel seam; knife project for a drawn shape; bisect for a hard plane. Don't use nostril_cut for a long panel line. Blender: K, Knife Project, Bisect.
- **`select_triangulate`**, **`select_tris_to_quads`**, **`recalculate_normals`**, **`flip_faces`** — triangulation, tris-to-quads (use after `region_remesh`), and normal repair. Recalc or flip before any tool that follows normals (fatten, shrinkwrap, inset, solidify).
- **`select_subdivide`**, **`subdivide`** — local or whole-mesh Catmull-Clark (`levels`, optional creases). Use to add resolution *where the next detail needs it*, then fade-smooth the edge. Don't subdivide the whole head to fix one rim. Check `mean_edge` first. Blender: Subdivide / Subdivision Surface as a one-shot.
- **`nostril_cut`** — cut a small blind oval opening into the surface, inset a rim, push the floor in; refuses an oval that runs onto a face pointing the wrong way. Use for a nostril, a small vent, a screw hole. Don't use it for an eye or mouth (those need a traced opening and a part). Params: `center`, optional `facing`, `width_mm`, `length_mm`, `depth_mm`.
- **`lid_open`** — shape a lid opening against an eyeball part (`ball`, `width`, `height`, …). Use after a lid shell or a skin opening around an eye. Don't use it as the first block-out of the lids (`add_feature` `lid_shell` or `outline_patch`).
- **`rim_rings`** — add rings around a rim. Use when a hole or a flap needs supporting loops. Don't use offset loop cut when you already have a named opening and want even rings around it.
- **`feature_mark`** — mark an intended crease so `surface_quality` / `junk_report` can skip it. Use only for a crease the reference actually shows. Don't mark a fold to hide bad topology. Partial: it is not yet a subdivision crease.

---

## Sculpt brushes

Prefer mesh ops for structure. Brushes are for surface detail. If a stroke moves more than about 5% of the object, stop and use a transform.

Kinds on both `brush` and `brush_stroke`: `draw`, `inflate`, `flatten`, `pinch`, `grab`, `crease`, `smooth`, `relax`, `taubin`, `clay`, `clay_strips`, `mask`.

- **`brush`** — one dab at `center` with `radius`, `strength`, optional `delta`, `falloff` / `curve`, `feather`, `lock`, `only`. Use for a single placed hit. Don't use a ring of dabs to go along a path (`brush_stroke`). Blender: a click with a sculpt brush.
- **`brush_stroke`** — a path of dabs. Use this for almost every sculpt stroke. Params: `kind`, `path`, `radius`, `strength` or `height` (prefer a height in world units for `draw`), `spacing`, `jitter`, `seed`, `on_surface`, `delta`, `mirror`, `project` `{yaw, pitch}`, falloff/curve/feather, `lock` / `only`, `refine` (split long edges under the stroke). Blender: a sculpt stroke.
  - `draw` — add or carve a soft bump; detail, not structure.
  - `inflate` — move along normals to fatten a form already in place (local Alt+S under the brush, not `select_shrink_fatten`).
  - `flatten` — push toward a plane; stand-in for scrape / fill.
  - `pinch` — tighten a crease or a lid line.
  - `grab` — pull a mass; mid-sculpt form, not the first block-out.
  - `crease` — sharpen a fold. Draw sharp (thinner, harder) is still missing.
  - `smooth` / `relax` / `taubin` — local polish under the brush. Same caution as `select_smooth`: prefer `relax` / `taubin`, always a small radius, never as the first fix for a shelf.
  - `clay` / `clay_strips` — build mass in soft layers; strips use a square-ish tip along the stroke. Use when laying clay by feel. Don't use them when the roll has a measured height and width — that is `layer_along`.
  - `mask` — paint the mask; do not also pass `lock` / `only`.
- **`layer_along`** — a flat-topped strip along a 3d polyline. Use for a muscle, a lip roll, a brow, a vermilion, any *measured* soft mass. Give millimetres: `height_mm` (negative lowers), `width_mm` (the whole flat top), `shoulder_mm` (ease to nothing; default the width). Reply: `peak_mm`, `reach_mm`. Two strips closer than their reaches stack. The older `height`, `width` (half-width) and `soft` are world units; don't mix the two unit systems. Don't use this as a general clay brush (`brush_stroke` `clay_strips`). Agent-native measured clay-strips; artists would stroke clay strips by eye. Params: `points`, plus the mm or world size fields.

---

## Smoothing

- **`select_smooth`** — the general vertex smoother on the selection. Modes: `relax` (even spacing, keep volume — default reach after a scale, stretch, or retopo), `taubin` (remove waves of a given length, keep the form; stand-in for Surface Smooth; give `scale` in world units), `laplacian` (rounds and shrinks volume — last resort for tiny noise, never the first move on a shelf, pinch or lump). Give `factor`+`repeat` *or* `scale`, not both. Always give `fade` (world units) so the selection edge does not leave a seam. `strict` refuses a `scale` under two local edges (subdivide first). Don't use this to hold a rim and relax only the interior of a just-fitted loop — `loop_to_outline` `relax` does that in one step; or select the interior and `select_smooth` `relax` yourself. Blender: Smooth Vertices; Relax; Taubin / Surface Smooth (partial). Params: `mode`, `factor`, `repeat`, `scale`, `fade`, `strict`.
- **`select_smooth_curve`** — relax an *edge chain or rim* into a smooth curve. `boundary: true` follows open edges only (a rim vertex with a spoke still moves). `carry` lets nearby skin follow. Use to clean a jagged opening or a hairpin that is meant to be a curve. Don't use it to polish a surface patch (`select_smooth`). A true hairpin that reverses in one step will fold: recut the chain. Blender: a curve smooth / relax on a loop, closer to a boundary brush than to Smooth Vertices. Params: `factor`, `repeat`, `boundary`, `carry`.
- **`select_band_smooth`** — remove wavelengths between `low` and `high` (world units), with `repeat`, `strength`, `keep`, optional `fade`. Use to knock back a ripple of a known size without flattening the form. Don't use it as everyday polish (`select_smooth` `taubin` with `scale` is the usual tool). Agent-native band-limited filter, in the spirit of a surface-smooth cutoff. Params: `low`, `high`, `repeat`, `strength`, `keep`, `fade`.
- Brush smoothers — see `brush_stroke` `smooth` / `relax` / `taubin`. Use when the polish should stay under a tip. Don't use a stroke when the whole selection should move evenly (`select_smooth`).

---

## Remesh

- **`region_remesh`** — remesh the selected faces: split, collapse, flip toward valence six, relax toward one edge `length` (0 = the region's mean). The region's *border never moves*. `protect` names saved selections whose faces stay out. `project: false` also smooths spikes; default keeps the surface. Refuses a result with flat triangles. Triangles out; `select_tris_to_quads` after. Use for folds, spikes or a zipper of notches after many local edits, and to even a patch without moving its join. Don't use it to union two parts (`voxel_remesh` `union`, or a boolean — boolean is still missing). Don't remesh a rim you still need as a loop (`protect` it, or don't include it). Blender: a local remesh / quadriflow-like pass with a pinned border; agent-friendly. Params: `length`, `iterations`, `project`, `protect`.
- **`voxel_remesh`** — rebuild faces in scope from a voxel volume. Use after a union, a heavy sculpt, or when topology is past saving and the border can change. `cap` (default on) caps open loops; `relax` evens the result; `union` fuses the scope; `edge` is the target size; `parts` / `exclude_parts` / `selection` / `part` set the scope. Don't use it on a finished loop layout you still need (it rebuilds topology). Don't use `region_remesh` when you wanted a volume union. Blender: Voxel Remesh. Params: `edge`, `parts`, `exclude_parts`, `selection`, `cap`, `relax`, `part`, `union`.
- **`multires_add`**, **`multires_level`**, **`multires_info`**, **`multires_apply`** — subdivision / sculpt levels. Use after the block-out is scored, to sculpt at a higher level and bake down. Don't add levels to hide a wrong silhouette. Creases that hold a sharp edge under subdivision are still missing. Blender: Multiresolution. Params: `levels` / `level`.
- **`select_subdivide`** / **`subdivide`** — see [Topology](#topology). Use when you want to *keep* the loops and just go denser.

---

## Warp and fit

A feature against a reference is a pipeline, not one tool: register the region → get an outline → (optional) build or move topology → measure → only then sculpt.

- **`outline_snap`** — snap rough image points to the strongest luminance edge (`search` in pixels, `closed`, `png` to check). Use as the first cleanup of clicked points. Don't feed unsapped guesses to a patch when an edge is visible. Agent-native. Params: `region`, `points`, `search`, `closed`, `png`.
- **`outline_trace`** — build a clean 2d outline from points on a region's reference (`mirror` for a symmetric feature, `png` to check). Use after snap, before patch / fit / lasso. Don't use it to move the mesh (it only traces). Agent-native drawing helper. Params: `region`, points in the image's pixels, `mirror`, `png`.
- **`outline_extract`** — pull a silhouette from an image (`path` or a region's reference) by threshold / blur / open / simplify, with optional crop, seed, erase, add, and `store`. Use when the outline can be taken from contrast instead of clicked. Don't extract a soft, low-contrast feature and trust it blindly — check the png and fall back to `outline_trace`. Agent-native. Params: `path` / `region`, `threshold`, `blur`, `open`, `simplify`, `seed`, `crop`, `store`, …
- **`outline_patch`** — *build* faces from a traced outline in a region: `parting` (rings close onto a sunk line; `taper: false` for a groove), `open` (an opening), or a centre (a dome). `depth` limits how far back old faces go. Use to re-block a feature whose shape is wrong (lips, lid, panel, ear plate). Don't patch on top of a silhouette you have not registered (`region_set` `crop` first). Don't use it merely to score a fit (`outline_fit`). Agent-native "draw the feature in". Params: `region`, the same points as the trace, `parting` / `open` / centre, `depth`, `taper`.
- **`loop_to_outline`** — *move* a selected closed boundary loop onto a drawn reference outline in the region's view, then optionally `relax` the interior (the loop is held; Laplacian rounds on the faces it bounds) so a concave outline does not leave folded faces. Use when the ring already exists (an ear outline, a lid margin, a hole) and should take the photo's silhouette. Don't use `outline_patch` (that rebuilds faces) or `conform_warp` (that warps a whole region in several views) for a single ring. Don't use `select_smooth` instead of the `relax` parameter unless you need a different mode or a fade; they are not the same selection (interior vs the loop). Agent-native (an artist would snap the loop by eye, then relax the fill). Params: `region`, outline points, `relax`.
- **`conform_warp`** — warp verts so the mesh's silhouette matches one or more view outlines, with pins, locks, ripple guards and optional detail pull. Use for gross form across front and side (or more) once the topology is in place. Don't use it to cut a feature (`outline_patch`) or to lay one ring (`loop_to_outline`). Don't leave it running on a region that should stay put (`locked` / `locked_part`). Agent-native, in the spirit of a multi-view lattice / shrinkwrap. Params: `views` `[{region, outline, …}]`, `pins`, `rounds`, `strength`, `locked`, `ripple_box`, `spans`, `scope`, …
- **`outline_fit`** — *measure* how well a part or faces match a traced outline (IoU, width/height/area ratios, offset). Optional `png` overlay, `visible` to count only what shows, `strict` to refuse a circular lasso. Use as a gate on gross form. Don't use the number as a topology or crease check. Don't lasso with the same outline you then fit (`circular`). Agent-native evaluator. Params: `region`, `outline`, `part` / faces, `visible`, `strict`, `png`, …
- **`outline_deviation`** — a finer silhouette / landmark / span deviation against a reference (with ignore boxes, tolerances, units, optional `png`). Use when you need millimetre error on named spans, not just a single IoU. Don't use it as the first block-out score (`outline_fit` is cheaper). Agent-native. Params: `region`, `outline`, `spans`, `landmarks`, `tolerance`, `unit`, `png`, …
- **Landmarks and subject** — `landmark_set` / `get` / `clear`, `landmark_marks`, `add_landmarks`, `pixel_to_world`, `world_to_pixel`, `subject_set` / `subject_get`. Use to name points on the reference and in the world, and to record the subject (age, build, primary ref). Don't move a feature by a detector delta you have not checked against the photos.

---

## Evaluation and inspection

- **`render_view`** — a deterministic render of the mesh. Use every round as the picture you actually look at, next to the photo. Params: `yaw`, `pitch`, `center`, `extent`, `frame` (`all`, `selection`, `feature`), `size`, `png`, `light` (`studio` or `headlight`), `shading`, `light_dir` (key light from the photo's direction), `wire` (wireframe on top — use this when checking topology, an ear root, or a free rim), plus normals / radius / curvature when needed. Don't guess a field (`mesh_commands`). Don't treat a pretty render as a passed gate. Blender: a viewport render; `light_dir` + `wire` are there so an agent can match a photo's lighting and read topology in one shot (agent-native convenience on a standard view).
- **`probe`** — pick the surface under a view ray. Use to read a point. Don't pick an opening's faces with a front probe (you often hit the wrong side of a corner); use `select` `by: normal` intersected with a region, and read the reply's `normal`.
- **`check`** — the full `genos-meshcheck` report (topology, UV, skin, pose, budget). Use before export or as a hard topology gate. Optional `triangle_budget`, `texture_size`. Don't use it as a likeness score.
- **`evaluate`** — rig fit, deformation, optional clothing poke-through (`inner`, `outer`), optional face/head part, plus the checks. Changes nothing. Use when a character has a rig or clothes. Don't use it as a sculpt likeness gate.
- **`reference_set`**, **`reference_check`**, **`reference_detail`**, **`reference_score`**, **`reference_compare`**, **`reference_overlay`**, **`feature_compare`**, **`import_parts`** — register photo references, score / overlay / compare the mesh (or named features) against them. Use `reference_score` and overlays after a block-out, and `feature_compare` for a named part. Don't skip a visual check of the render: a score can be green on a still-wrong form. Agent-native photo gates.
- **`surface_quality`** — roughness / crease damage on the surface; `exclude_intended: true` skips `feature_mark`ed creases. Use after sculpt or a warp. Don't chase every crease you meant to have (mark it first).
- **`junk_report`** — degenerate faces, slivers, folds. Scope with a selection, `part`, or `all: true`. Use after re-cut openings and at corners a ripple average can hide. `skip_intended: true` is opt-in. Don't use ripple or a silhouette score in its place. Params: `sliver_deg`, `fold_deg`, `top`, `skip_intended`.
- **`loop_report`** — rim smoothness: signed turn and jag along a loop, and bend across nearby rings. Use on an opening or a roll that looks jagged even when `junk_report` is clean. `smooth` is true when both limits pass. Don't chase a deliberate hairpin (check `worst`). Params: `rings`, `exclude_parts`, `jag_limit`, `band_limit`, `top`.
- **`pole_report`** — poles (valence ≠ 4) in scope. Use when placing or hunting poles; poles should sit on flatter areas. Don't "fix" a required five-pole at a feature.
- **`ripple_report`** — a mid-frequency ripple measure. Use as a lump/wave gate. Don't trust it alone around a millimetre-wide spike (`junk_report`).
- **`selection_inspect`** — see [Selection](#selection). Use before and after an edit to confirm what moved.

### UVs and skin (after the mesh is stable)

- **`project_uvs`**, **`mark_seams`**, **`seams`**, **`islands`**, **`unwrap_uvs`**, **`pack_uvs`** — UV layout. Use only once the form and topology have settled. Don't unwrap mid-sculpt.
- **`add_bone`**, **`set_weights`**, **`auto_weights`** — a simple rig. Use after the mesh is a character, not during an ear benchmark.

---

## Cross-check against coverage notes

`docs/systems/mesh-tool-coverage.md` still lists some operators as missing or partial that now have commands, notably clay / clay strips (`brush_stroke`), voxel remesh (`voxel_remesh`), Offset Edge Loop Cut (`select_offset_loop_cut`), Knife Project (`select_knife_project`), and Solidify (`select_solidify`). This catalogue follows the dispatcher, not the older totals. The coverage note remains the map of *expert jobs we still lack* (boolean, dyntopo, scrape/fill as a first-class brush, snake hook, lattice, spin/screw, and a true Surface Smooth).
