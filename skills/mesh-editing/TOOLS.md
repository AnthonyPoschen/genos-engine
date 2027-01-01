# Mesh and sculpt tool catalogue

When to reach for each native `mesh.doc_command`, when not to, and which overlapping tool to use instead. Read the native `mesh.doc_command` description for native edits. This file maps jobs to commands. A new tool has to match something in Blender's standard set, or replace a run of awkward calls, or be an agent-native shortcut (precise numeric, measured-against-photo, or a batch) that is justified below. Do not pile up one-off commands.

Command sets differ by build and document kind. Check the running server
before using an example. `position` is an alias for `at` on `add_primitive`.

## Overlap decisions

| Cluster | Tools | Decision | Why |
|---|---|---|---|
| Inflate vs fatten vs solidify | `inflate_part`, `select_shrink_fatten`, `select_solidify` | **Keep all three.** The old `thicken_part` name is gone. | Artists use Alt+S (shrink/fatten) on a selection in world units, and Solidify to give a sheet a back and a rim. `inflate_part` is agent-native: a whole named part, including linked mirrors, by a fraction of its mean radius. It never added a shell; the old name was wrong. Folding it into fatten would drop relative units and linked-part behaviour. |
| Clay strip vs clay-strips brush | `layer_along`, `brush_stroke` `clay` / `clay_strips` | **Keep both.** | `layer_along` is a measured strip (height/width in mm, flat top, known reach). That is an agent-native, CAD-like deposit along a polyline. `clay` / `clay_strips` are Blender sculpt brushes: a path of dabs with falloff, spacing and jitter, for building mass by feel. Use the measured strip when the roll has a size; use the brush when laying clay. |
| Smooth vs fit-relax | `select_smooth` (`laplacian` / `relax` / `taubin` / `band`), `select_smooth_curve`, `brush_stroke` `smooth` / `relax` / `taubin`, `loop_to_outline` `relax` | **Keep the commands; share the Laplacian.** Band smoothing is `select_smooth` with `mode: band`. | Artists have Smooth Vertices, a curve smooth on a rim, a band-limited polish, and a smooth *brush*. `loop_to_outline` `relax` is a post-fit step: the rim is held and only the interior is evened so a concave outline does not fold. That interior pass is the same Laplacian as `select_smooth` (mask and open borders included). |
| Outline pipeline | `outline_snap`, `outline_trace`, `outline_extract`, `outline_fit`, `outline_deviation`, `outline_patch`, `loop_to_outline`, `conform_warp` | **Keep all; they are stages, not duplicates.** | Snap and extract *get* a 2d outline. Trace polishes a drawn one. Fit and deviation *measure*. Patch *builds* faces. `loop_to_outline` *moves an existing ring* onto the silhouette. `conform_warp` is the multi-view, whole-form warp. See [Warp and fit](#warp-and-fit). |
| ID commands vs select ops | the old `delete_faces`, `extrude_faces`, `inset_faces`, `loop_cut`, `bevel_edges`, `weld`, `translate_vertices`, `mirror` vs `select_*` / `symmetrize` | **Culled.** Prefer `select_*`. `flip_faces` and `subdivide` stay. | Artists work from a selection. The ID forms were the older script interface and had a `select_*` equivalent (or `symmetrize` for `mirror`). `flip_faces` has no select form. `subdivide` is Catmull-Clark on the whole mesh or a nonempty `parts` array of detached components including descendants. Include both sides of a shared seam. For example, `{"command":"subdivide","parts":["trim"],"levels":2,"crease_angle":50,"sharpness":0.7}` softens the flagged edges during the first level. An explicit `creases` entry is `[vertex,vertex,sharpness]` in the current mesh. Check IDs again after a topology edit. Use creases; `select_subdivide` is a local split. |
| Dab vs stroke | `brush`, `brush_stroke` | **Folded.** A one-point `brush_stroke` path is one dab. | Same kinds and tip. `on_surface` defaults to true, so a placed hit at a given centre needs `on_surface: false`. Kind `mask` takes `value` (0 to 1) so a fractional target is not lost. |
| Inset / extrude / loop-cut variants | `select_inset`, `select_extrude`, `select_loop_cut` | **Merged** into those three, with parameters. | `region: true` is a region inset. `segments` / `taper` is a stepped extrude; `individual: true` is one wall per face. `cuts` spaces several loop cuts; `offset` / `distance` is a support loop each side. |
| Fill, weld, dissolve, cast, band, boundary, bridge | see Why | **Merged** where a parameter covers the special case. | `select_fill` `grid: true` is grid fill. `select_weld` `at: center` is merge-at-centre. `select_dissolve` `what` is faces or edges (or the select mode). `select_cast` `shape` is sphere or cylinder. `select_smooth` `mode: band` is the band filter. `select by boundary` replaces `select_boundary`. `loop_bridge` covers two equal closed loops and unequal or open chains; `select_bridge` is gone. `mask_paint` is `brush_stroke` kind `mask`. |
| Remesh | `region_remesh`, `voxel_remesh`, `select_subdivide` / `subdivide`, `multires_*` | **Keep all.** | Subdivide/multires *add* level on existing topology. `region_remesh` remeshes a patch with a fixed border (isotropic triangles, then quads). `voxel_remesh` rebuilds from a volume (boolean-like unions, even triangles). |
| Evaluate | `check`, `evaluate`, `reference_*`, `outline_fit` / `outline_deviation`, `surface_quality`, `junk_report`, `loop_report`, `pole_report`, `ripple_report`, `seam_check`, `layer_check`, `render_view`, `probe`, `selection_inspect` | **Keep all.** | Each answers a different question (export checks, rig/clothing, photo match, local damage, a picture). Do not use a silhouette IoU as a topology gate, or a render as a substitute for `junk_report`. |
| MCP runtimes | `mesh_doc_command` vs `mesh_command` / `mesh_edit` | **Keep both.** | `mesh_doc_*` is the native kernel document this skill uses. `mesh_command`, `mesh_edit` and the `mesh_object` family talk to the linked mesh-workbench workspace in the editor. They are not two names for one dispatcher. |
| `mirror` vs `symmetrize` | `symmetrize` kept | **Culled `mirror`.** | `symmetrize` deletes the far side and mirrors the kept side, which is the usual one-shot job. Live mirror and symmetric editing (see Groups) keep two sides exact *while* you edit; they do not replace `symmetrize`. |
| Groups vs mask vs parts vs `selection_save` | `group`, `mask_*`, parts, `selection_save` | **Keep all.** | Groups are named, overlapping, weighted 0..1, saved with the doc, and kernel-enforced (locked vertices stay bit-identical or the edit is refused). A mask is one per-vertex scalar for sculpt hold; a part is a nested exclusive named set; `selection_save` is session-only and restores only the current select mode. Use groups to declare what an edit may touch. Blender: vertex groups + mask + hide. |

### Kept ID commands, and why

- **`flip_faces`** — no `select_*` equivalent; faces are named by id.
- **`subdivide`** — Catmull-Clark on the whole mesh or a nonempty `parts` array of detached components including descendants. Include both sides of a shared seam. For example, `{"command":"subdivide","parts":["trim"],"levels":2,"crease_angle":50,"sharpness":0.7}` softens the flagged edges during the first level. An explicit `creases` entry is `[vertex,vertex,sharpness]` in the current mesh. Check IDs again after a topology edit. Without `sharpness`, edges over `crease_angle` stay sharp through every requested level. Use `select_subdivide` to add topology on the old surface.
- **UV, seam, skin and part commands** (`project_uvs`, `mark_seams`, `add_bone`, `set_weights`, `add_part`, `inflate_part`, and the rest of those families) — they address named objects, not the current selection.
- **`mask_selection`**, **`mask_invert`**, **`mask_blur`**, **`mask_clear`**, **`mask_info`** — verbs on the paint mask, not a second paint dab (that dab is `brush_stroke` kind `mask`).
- **`multires_*`**, **`landmark_*`**, **`reference_*`**, **`selection_save` / `selection_load`**, **`select_push_toward`**, **`select_shrinkwrap`** — separate jobs, not a parameter of another command.

---

## Documents

Session, undo, help, and which MCP tool actually runs a command.

### MCP wrappers

- **`mesh_docs`** — list open documents (name, revision, kind). Use when checking what is already open. Don't use it as a command catalogue (`mesh_commands`). Blender: no direct equivalent (editor file list). Params: none.
- **`mesh_doc_open`** — hold a document under a name: `workspace`, `native` (empty, primitive, or import) or `asset`. Use to start a native modelling session. Don't reopen a name that is already open. Prefer `add_primitive` on an open doc to drop a second starter into the same mesh. Blender: File → Open / add primitive to the scene, but the document is in-memory. Params: `name` (required), one of `workspace` / `native` / `asset`.
- **`mesh_doc_close`** — close the named document (journal goes; files stay). Use when finished or to free a name. Don't close to undo (`mesh_doc_undo` or `checkpoint_revert`).
- **`mesh_doc_journal`** — edits since open. Use to see what landed. Don't use it as undo.
- **`mesh_doc_command`** — run one native command, or a list of up to 1024, on the named document. **This is the tool the rest of this catalogue is about.** Use it for every select / inspect / act / evaluate call. Don't send workbench-only commands here. Mark commands whose replies you will not read `quiet: true` so they run as usual and reply `{}`. Params: `name`, `command`, optional `author`, `expect_revision`, `timeout_s` (a still-running command replies `{job, status: running}`; collect with `job_status`).
- **`editor_asset_tree`** — the person's docked Assets panel: set `kind`, `search` (fuzzy), `expand`/`collapse` folders or `select` an asset to show it to them; the reply lists the rows they see.
- **`editor_viewer`** — run one mesh-viewer action (`do`: `open_viewer`, `close_viewer`, `viewer_view` with `drawer`, `hide_slots`, `show_slots`, `wear`, `clip`, `time`, `play`, `checkpoint`, `open_browser`, `open_file`, `viewer_step`) and reply with what the person sees.
- **`mesh_doc_undo`** — step the document journal back (`steps`) or forward (`redo`). Use after a rejected edit. Don't send `{"command":"undo"}` to `mesh_doc_command` (it is refused and points here). Blender: Ctrl+Z / Shift+Ctrl+Z.
- **`mesh_doc_place`** — draw the open mesh in the scene at a transform. Use to look at it in the engine view. Don't use it to edit.
- **`mesh_commands`** — list workbench commands and fields. For a native mesh, use `mesh_doc_command`. Don't confuse with `mesh_docs` (open documents) or `mesh_command` (runs a workbench command).
- **`mesh_help`**, **`mesh_context`** — editor-side help and current context. Use when working in the mesh scene. Don't use them as a substitute for this catalogue's "use when".
- **`mesh_preview`** — try a list of commands on a copy; `commit` or `discard`. Use to preview a risky batch as one undo step. Don't preview instead of a checkpoint when you may want to hop back later.
- **`mesh_command`**, **`mesh_edit`**, **`mesh_object`**, **`mesh_select`**, **`mesh_material`**, **`mesh_rig`**, **`mesh_animation`**, **`mesh_query`**, **`mesh_document`**, **`mesh_view`**, **`mesh_selection`**, **`mesh_pick`** — mesh-workbench and the in-engine mesh viewer, not the native `mesh_doc_command` dispatcher. Use when the session is a workbench workspace in `genos-mesh`. Don't use them for a native ear / head sculpt document; that is `mesh_doc_*`.

### Native document I/O and bookkeeping

- **`mesh_settings`**, **`set_mesh_settings`** — Read or change the face limit with `max_faces`.
- **`add_template`** — Insert a template by `kind`. Choose its `side`, `part`, position `at` and `scale`.
- **`describe`** — counts, part count, topology failures. Use as a cheap health check. Don't use it as a photo-fit score (`outline_fit`, `reference_score`).
- **`read`** — every id and position. Use when you need ids. Don't dump this every round (huge). Prefer `selection_inspect` and `part`.
- **`save`**, **`load`** — write or resume the native document. `save` writes to `<document>.gmesh` (binary) or `<document>.json` (text) (one file per asset; keep versions as checkpoints) and creates parent directories. Use before a server restart (documents live in memory). Don't `load` over uncommitted work you still want.
- **`import_document`** — copy a saved document into the open one as a named part (preserving nested parts and part colours), rigid on `bone` or keeping weights where this rig has the bones, and selected for placement. Use for a weapon or prop into a rigged character; use `import_parts` when copying only specific raw parts from another file. `socket` puts the imported origin at a socket of this document (an attachment at its mount); `at` puts it at a point.
- **`set_texture`** — point the document at a PNG or JPEG base-colour image (decoded immediately, or `null` to clear). Drawn through UVs when every face has UVs. If you overwrite the image file at the same path on disk, call `set_texture {path: null}` in one MCP call and `set_texture {path}` in the next so the document revision bumps and the Mesh Viewer reloads the updated pixels.
- **`checkpoint`**, **`checkpoint_list`**, **`checkpoint_revert`**, **`checkpoint_prune`** — named restore points with a note and optional score. Use before a risky pass and to hop back. Don't confuse with `mesh_doc_undo` (journal steps) or `save` (file). Agent-native (Blender has no first-class scored checkpoints). Params: `name`, `note`, `score`.
- **`add_primitive`** — build a cuboid, cylinder, uv_sphere, grid, lathe, loft, strip or prism *into the open document*, optionally `rotate` (degrees, x then y then z), `at` (world position), and `part` (new part; also becomes the selection). Use this to drop a starter into the current mesh. Don't open a new document for each primitive. `position` is the older name for `at`; don't give both. Blender: Add → Mesh, but placed into the same object. Params: `primitive`, `at`/`position`, `rotate`, `part`. For a curved or tapered part, use `{"command":"add_primitive","part":"neck","primitive":{"kind":"loft","segments":8,"sections":[[0,0,0,1,0.5],[1,0,0.1,0.6,0.4],[2,0,0,0.8,0.5]]}}`. Each row gives `[height, center_x, center_z, radius_x, radius_z]` in local space. Use at least 2 rows with increasing height and positive radii. Each horizontal ellipse has the same segment count (minimum 3, default 24). The loft caps both ends. For an all-quad cap on a lathe or loft, put `"caps":"grid"` in the primitive. Use an even segment count of 4 or more. For a lathe use an open profile with positive radii and omit poles. Check both caps before and after smoothing. For a flat curved band use `{"command":"add_primitive","part":"trim","primitive":{"kind":"strip","sections":[[0,0,0,1],[2,0,2,1],[4,1,3.5,2]],"depth":0.6}}`. Each row pairs points on two rails as `[ax, ay, bx, by]`. Walk both rails in the same direction. Keep every cell convex. Depth runs along z. Set `bevel` inside the strip for a chamfer along each of the four rails. It must be less than half the depth and half the narrowest row. A positive bevel adds eight quads per interval and three per end. Check the shortest row and the longest interval for slivers. For a long prism or lathe, put `"min_angle_deg":10,"triangle_budget":500` inside `primitive` to refine thin faces. Set both values together. Use the part’s triangle allocation. Refinement can replace quads with triangles. Inspect the wireframe before choosing a subdivision cage. For hard surfaces: `lathe` (`profile` of `[radius, height]` points about y, `segments`, `closed` for a ring or a tube with its bore; Blender: Spin/Screw) and `prism` (`outline` of `[x, y]` points extruded `depth` along z, `bevel` width and `segments` to round the cap edges; Blender: a filled curve with extrude and bevel). Turn a lathe onto z with `rotate: [90, 0, 0]`; stand a side-profile prism on the yz plane with `rotate: [0, -90, 0]` (outline x becomes z). See the `hard-surface-weapons` skill.
- **`add_feature`** — low-poly starter part: `eyeball`, `lid_shell`, `nostril` or `ear`. Use to block a feature before sculpting. Don't use it as the finished feature; retopo or sculpt on top. Agent-native starters. Params: `kind`, `name`, `center`, `size`, `facing`.
- `undo` / `redo` as commands — **not** document commands; the dispatcher refuses them. Use `mesh_doc_undo`.

### Parts, slots and seams

- **`set_socket`**, **`remove_socket`**, **`sockets`** — Attach a named socket to a bone or surface, remove it, or inspect positions for a pose.
- **`set_anim`** — Link the animation asset with `anim`.
- **`set_option_effects`**, **`worn`** — Set what a slot option hides and which shapes and sockets it changes. Inspect the resulting outfit with `worn`.
- **`fit_to_layer`**, **`contact_check`** — Fit clothing or equipment over other parts and measure contact. Use `parts`, `under` and `reach`.
- **`add_part`**, **`part_add_verts`**, **`rename_part`**, **`set_part_parent`**, **`set_part_relation`**, **`set_part_color`**, **`set_part_material`**, **`remove_part`**, **`parts`**, **`part`** — named vertex sets (nestable; unique, mirrored or instance, with optional linear `[r, g, b]` colour and a material, both inherited by children; materials: `skills/pbr-materials/SKILL.md`). Use to keep an ear, lid or panel addressable. `part` is the summary (`vertices: true` for ids). Don't inflate a part when you meant to select it (`select` `by: part`).
- **`inflate_part`** — move the part's verts along normals by `amount` × mean radius; linked mirrors and instances follow. Use to puff or shrink a *closed* part as a whole (a forearm, a closed eyeball). **Don't use it to give a sheet a thickness or a rim** — that is `select_solidify`. Don't use it for a local Alt+S of a selection — that is `select_shrink_fatten` (world units, optional falloff). Blender: no exact equivalent (a part-wide shrink/fatten with a relative amount); agent-native. Params: `name`, `amount`.
- **`seam_add`**, **`seam_remove`**, **`seam_select`**, **`seam_check`** — part-to-part seams. Use when joining or checking a clothing or panel join. Don't use `mark_seams` (UV seams) for a construction seam.
- **`set_slot`** (`options`: each `parts`, `mesh` or `material`, with `clip_sets`; `optional`, `default`), **`set_active`** (`option`, or `none` when optional), **`remove_slot`**, **`slots`**, **`layer_check`**, **`push_inside`**, **`layer_along`** is under sculpt; **`layer_check`** checks clothing poke-through at rest, stress poses, and clip keys (`poses`: `all`, `clips`, `rest`; the clips include the document's clip sets and its active options' clip sets; the reply's `poses` counts the poses judged; `summary: true` for one line per failing pair; `reach` > 0). Use `layer_check` after dressing. Don't use it as a generic intersection test.
- **`links`**, **`set_skeleton`**, **`set_clip_sets`**, **`set_action`**, **`remove_action`**: the document's references (ADR 0047). Point the mesh at a shared `.skeleton` and opt in to `.clips` clip sets instead of copying bones and clips. A variant's `clip` names a clip of this document, or with `from` a clip of that clip set. Read the result with `editor_asset_actions` and the graph with `editor_asset_refs`; run `editor_asset_check` after a move.

---

## Selection

- **`select_mode`** — `vertex`, `edge` or `face`. Set this first. Faces flush their vertices and edges as in Blender.
- **`select`** — pick by `all`, `none`, `ids`, `part`, `group`, `hidden_by`, `object`, `material`, `box`, `sphere` (or ellipsoid), `normal`, `loop`, `ring`, `uv_island`, `bone`, `mirror`, `boundary`, `non_manifold`, `path`, `outline` (lasso in a view), plus steps `grow`, `shrink`, `linked`. Combine with `op`: set, add, subtract, intersect. Use this for almost every selection. Don't use a lone `by: normal` on a body (it catches more than the region); intersect with a box or sphere. Invert is `op: subtract` from `all` (two calls; there is no one-shot invert). `by: group` takes a group's vertices (weight above 0). `by: hidden_by` takes the skin faces a closed `name` part swallows (ray parity) or covers along the face normal within `reach` — use it after placing a separate part, then delete and join at a clean root. Blender: the Select menu, B/C, L, Ctrl+Num+, loop/ring; Select Inside for `hidden_by`. Params: `by`, `op`, and the by-kind fields (`center`, `radius`, `direction`, `angle`, `edge`, `name`, `reach`, …).
- **`select_skin`** — keep the outer skin, drop pocket floors. Use when a box also grabbed inner layers. Don't use it as a general shrink. Params: `direction`, `angle`, `max_turn`, `min_share`.
- **`select` `by: boundary`** — open borders of the selection. Use for a rim, a hole, a sheet edge. Don't use it to pick a silhouette (`select_outline` / `select_outline_loop`).
- **`select_outline`**, **`select_outline_loop`** — the outline of a face patch, or the nearest outline loop. Use to grab a feature's rim after a patch or opening. Don't confuse with `select` `by: outline` (a lasso) or `outline_trace` (a 2d reference curve).
- **`selection_save`**, **`selection_load`**, **`selection_inspect`** — store a selection, recall it, or report counts / bounds / centroid / components, with optional `png` (front, side, top, selection tinted). Use inspect *before* acting when counts surprise you. Don't use the png as a photo-fit (`render_view` + `reference_score` / `outline_fit`). **`selection_load` only restores the component for the current `select_mode`.** A loop saved in edge mode loads as empty in face mode; the reply then includes `warning` and `saved_mode` telling you to switch to the saved mode and load again. Set `select_mode` to the mode you saved in before loading. Params: `name`, `op` (default set).
- **`focus`** — frame a region or feature for a close-up. Use with `render_view` or a region's crop. Don't use it as a transform.
- **`mask_selection`**, **`mask_invert`**, **`mask_blur`**, **`mask_clear`**, **`mask_info`** — sculpt masks (hold or isolate). Paint a dab with `brush_stroke` kind `mask` (`value` is the target, 0 to 1; a stroke without `value` paints toward 1 or 0 by the sign of `strength`). Use with brushes (`lock` / `only`) and to protect a rim. Don't use a mask when a saved selection would do for a mesh op. Blender: masking in sculpt mode.
- **`region_set`**, **`region_list`**, **`region_tick`** — named regions with a reference, crop, and tick status. Use to register a photo to a feature. Don't fit an outline against faces you just lassoed from that same outline (`outline_fit` will say `circular`).

---

## Groups

Named, overlapping, weighted vertex sets, saved with the document. Define whatever groups the current edit needs; there is no required anatomy taxonomy. The kernel, not convention, enforces the lock.

- **`group`** — one command, many ops. `set` / `add` / `subtract` / `intersect` define or combine from `from` (selection, part, group, geodesic seed+distance, inside_loop, sphere, box, ids). `grow` / `shrink` / `soften` (rings, optional `outward`) change the membership or fade the border. `cleanup` drops islands under `min_vertices`. `info` / `list` / `of` / `rename` / `delete` inspect and manage; `info` reports size, bbox, border length and jaggedness, face aspect (p50/p95), quad-corner skew from 90° (p50/p95/max), interior inside-offset from a smooth quadratic fit of the border plus a near 1-ring of neighbouring surface (p95/max, world units; outliers off the border plane are dropped), overlaps, components and islands (centroid, distance from the main piece) — islands are flagged, not refused. `lock` / `unlock` set the doc-level active set (union, largest weight wins). `stitch` is a tangential relax of the border strip (`rings`, `factor`, `repeat`): use it after an edit inside a connected feature to re-even spacing at the join without flattening the form. `mirror` flags a group to stand for both sides (symmetric editing); `live_mirror` / `apply` are the modifier-style derived half (see below). Use this instead of hoping a box or a falloff stays inside the feature. Don't use a mask or a saved selection when you need a lock that every command honours. Blender: vertex groups + mask + hide. Params: `op`, `name` / `names`, `from`, `weight`, `rings`, and the op's own fields.
- `within` — a group name or a list of names on any mutating command, limiting that one call (intersected with the active lock if one is set). Don't pass an object here: `unwrap_uvs` already uses `within` as an object of stretch / density limits (or `false` for a plain unwrap); the kernel leaves those values on the command.
- **`group op: live_mirror`** — like Blender's Mirror modifier: one half is authored, the other is derived, locked during the edit and rebuilt after any command that changed geometry, so it stays exact. `axis` is x, y, z or `off`; `keep` is `+` or `−`; `weld` is the mid-plane tolerance. `group op: apply` makes both halves ordinary. Use for block-out and topology. Don't use it for a one-shot copy (`symmetrize`).
- **`group op: mirror`** — symmetric editing on real geometry: the group includes both sides and a position edit is copied to the partner. If a moved vertex has no partner, a partner is locked, or both sides moved differently, the *whole* edit is refused, nothing applied, and the vertices are listed. Topology edits through a mirrored group are also refused. Use for detail. Add asymmetry last, after `apply` or with `axis: off`. `info` then reports pair-match max and p95 instead of islands.

---

## Transform

- **`select_move`**, **`select_scale`**, **`select_rotate`** — move with `delta`, scale with `factor` or rotate, with `pivot` (median, bounds, or a point) and optional `proportional` (`radius`, `falloff`, `connected`) and `follow` (wrap a spread or slide around the pre-move surface; not for pushing mass out). `select_scale` also takes `axes` (one to three directions made orthonormal in order) to scale in a limb or prop's own frame. Use these for structure and proportion. Don't use a brush to move more than about 5% of the object's size. Blender: G/S/R with proportional editing. A crease after a scale on a curve: use `follow`, or shrinkwrap, then smooth last.
- **`select_taper`**, **`select_mirror`** — taper scales across `axis` from `from` at the selection's low end to `to` at its high end; `select_mirror` copies (or moves with `copy: false`) selected faces across an arbitrary plane (`axis` or `normal`, `point`) and flips winding outward.
- **`select_shear`**, **`select_randomize`** — shear along an axis; jitter verts. Use sparingly (hard-surface taper, bark noise). Don't randomize a face you still need smooth.
- **`select_shrink_fatten`** — move the selection along normals by a world `distance`, optional `proportional`. Use for thickness and projection (Alt+S), and for a local puff of a region. Don't use it to add a back side (`select_solidify`). Don't use it for width/height in the surface's plane (`select_scale`, with `follow` only on plain skin). Don't use `inflate_part` when you have a selection and a millimetre amount. Blender: Shrink/Fatten (Alt+S).
- **`select_push_toward`** — close a rim or edge onto a part (lid onto a ball) with `offset`. Use after an extrude when a gap needs to meet a part. Don't use shrinkwrap when the target is a named part and you want a uniform offset; don't use fatten (that ignores the target).
- **`select_shrinkwrap`** — project verts onto another surface, with falloff and optional project direction. Use for retopo, a feature onto a head, clothes, a spread back onto a curve. Don't use nearest-point in a tight concavity (project along normals). Blender: Shrinkwrap modifier as a one-shot.
- **`select_cast`** — pull the selection toward a `shape` (`sphere` or `cylinder`). A cylinder takes `axis` (default `[0, 1, 0]`) and optional `radius` (default the mean distance). Use in block-out for a ball, a lid, a limb, a barrel. Don't use it to place a feature (`add_feature` / `outline_patch`).
- **`select_slide`** — slide verts/edges along adjacent edges, on the surface. Use to place a crease or to move a pole onto a flatter area. Don't use a free move when the surface must stay (slide keeps it). Blender: G G edge slide. Topology-slide / Slide Relax is still only partial.
- **`select_array`** — repeat the selection in a straight line. Use for a row of vents or treads. Don't use it for rivets on a curve (array along a curve is missing).
- **`symmetrize`** — delete the far side and copy the kept side across a mid-plane (`axis`, `keep` + or −, `weld`). Use as a one-shot on a symmetric subject. For a live derived half during block-out, or for edits that must apply to both sides, use `group op: live_mirror` or `group op: mirror` (see Groups). Blender: Mesh → Symmetrize.
- **`select_loop_profile`** — vary height and width around a selected loop (`relative`, `toward`). Use for a helix, an arch lip, a leaf edge, a rim that is not a constant roll. Don't use a constant fatten or a single `layer_along` when the profile changes around the loop.

---

## Topology

- **`select_extrude`** — extrude a region. `distance` along the normal, or a `direction` (with `distance`, the direction only says which way). On an edge loop the direction defaults to the averaged normal; a zero-length extrude needs none. A tube ring with a real distance whose normals cancel still asks for a direction. `round_outline` rounds the new rim first. `segments` and `taper` make a stepped run along `direction`. `individual: true` gives each face its own walls by `distance`. Use for lobes, necks, lips pulled from skin, any new mass that needs faces. Don't extrude and then scale a tube's end to flare it (pull back, extrude a short segment, scale that). Blender: E, extrude individual, several E in a row.
- **`select_inset`** — inset faces, or with `region: true` inset a patch as one (Blender's region inset; `round_outline` applies to a region). Use to cut a rim around an opening or a panel. For individual faces `thickness` is a fraction between zero and one. For a region it is a mesh distance. Optional signed `relief` moves the inset along its inner normals in mesh units. Use a negative value for a recess. The ring connects directly to the offset surface. A collapsed or reversed rim edge is refused. Check for other folds and collisions separately. Prefer `region: true` for a socket or a vent.
  - For an outward-facing circular wall, add `"cylinder":{"origin":[0,0,0],"axis":[0,0,1]}` to a region inset. Set the axis and a point on it in mesh coordinates. Width follows the unrolled wall. Relief changes the radius. Select one radius only and skip caps. To soften corners, add support rows along the wall and try `round_outline: 1` (0 to 8). The operation rounds the existing outer loop on the cylinder before it cuts the rim. It can shrink the panel. Compare the neighbouring faces, rim width and corner turns after subdivision.
- **`select_bevel`** — bevel the selected edges (`width`, `segments`, `profile`). Use for hard-surface edges and rounded rims. Don't bevel a loop you only wanted to cut (`select_loop_cut`). Blender: Ctrl+B.
- **`select_loop_cut`** — one cut across a quad ring (`position`), several at once (`cuts`), or a support loop on each side of an edge (`offset` or `distance`). Use to add flow and to hold a sharp edge (closer support loops = sharper). Don't use subdivide-all when only one ring needs a cut. Blender: Ctrl+R, Offset Edge Loop Cut.
- **`loop_bridge`** — bridge two boundary chains (open or closed, any counts; the shorter is split; `segments` rows; refuses a twist). Two equal closed loops work too. Use to join a neck to a jaw, an ear root to the head, a strip into a rim. The selection becomes the new strip, ready to smooth. Don't weld two rims that should stay a tube (bridge first). Blender: Bridge Edge Loops; `loop_bridge` also takes unequal or open chains.
- **`select_fill`** — fill a hole, or with `grid: true` (and `span`, `offset`, `smooth`) grid-fill a rectangular hole so quads continue the flow. Use grid fill when the hole is a quad boundary; a plain fill for a simple cap. Don't fill an ear hole so the rim fuses all the way around to the head (join only at the root; leave a gap behind the free rim).
- **`select_delete`**, **`select_dissolve`**, **`select_weld`** — delete; dissolve (`what`: `faces` or `edges`, or from the select mode) to keep the surrounding surface; weld by `distance`, or `at: center` to merge at the centre. Use dissolve for cleanup after cuts; weld for coincident verts; delete when the faces should go. Don't weld two parts that still need a bridge (you will crush the join into a blob). Limited dissolve is still partial.
- **`select_duplicate`**, **`select_separate`** — duplicate in place, or separate faces into a new part (Blender P). Use to start clothing from body faces. Don't duplicate when you meant to extrude (duplicate does not connect).
- **`select_solidify`** — give a *sheet* a thickness: copy the selected faces back along their own normals, and add rim faces at the open border. Use for an ear flap, a fender, a panel, a lid. Don't use `inflate_part` for this (that only moves existing verts). Don't solidify a closed volume (you already have two sides). Blender: Solidify modifier as a one-shot. Params: `thickness` (world units, above zero). Select the sheet's faces first.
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

Kinds on `brush_stroke`: `draw`, `inflate`, `flatten`, `pinch`, `grab`, `crease`, `smooth`, `relax`, `taubin`, `clay`, `clay_strips`, `mask`. A one-point `path` is one dab; set `on_surface: false` to dab at that point instead of snapping to the nearest surface.

- **`brush_stroke`** — a path of dabs. Use this for every sculpt stroke, including a single placed hit. Params: `kind`, `path`, `radius`, `strength` or `height` (prefer a height in world units for `draw`), `spacing`, `jitter`, `seed`, `on_surface`, `delta`, `mirror`, `project` `{yaw, pitch}`, falloff/curve/feather, `lock` / `only`, `refine` (split long edges under the stroke), and `value` for kind `mask`. Blender: a sculpt stroke.
  - `draw` — add or carve a soft bump; detail, not structure.
  - `inflate` — move along normals to fatten a form already in place (local Alt+S under the brush, not `select_shrink_fatten`).
  - `flatten` — push toward a plane; stand-in for scrape / fill.
  - `pinch` — tighten a crease or a lid line.
  - `grab` — pull a mass; mid-sculpt form, not the first block-out.
  - `crease` — sharpen a fold. Draw sharp (thinner, harder) is still missing.
  - `smooth` / `relax` / `taubin` — local polish under the brush. Same caution as `select_smooth`: prefer `relax` / `taubin`, always a small radius, never as the first fix for a shelf.
  - `clay` / `clay_strips` — build mass in soft layers; strips use a square-ish tip along the stroke. Use when laying clay by feel. Don't use them when the roll has a measured height and width — that is `layer_along`.
  - `mask` — paint the mask; `value` (0 to 1) is the target (without it, a positive strength paints toward 1 and a negative one toward 0). Do not also pass `lock` / `only`.
- **`layer_along`** — a flat-topped strip along a 3d polyline. Use for a muscle, a lip roll, a brow, a vermilion, any *measured* soft mass. Give millimetres: `height_mm` (negative lowers), `width_mm` (the whole flat top), `shoulder_mm` (ease to nothing; default the width). Reply: `peak_mm`, `reach_mm`. Two strips closer than their reaches stack. The older `height`, `width` (half-width) and `soft` are world units; don't mix the two unit systems. Don't use this as a general clay brush (`brush_stroke` `clay_strips`). Agent-native measured clay-strips; artists would stroke clay strips by eye. Params: `points`, plus the mm or world size fields.

---

## Smoothing

- **`select_smooth`** — the general vertex smoother on the selection. Modes: `relax` (even spacing, keep volume — default reach after a scale, stretch, or retopo), `taubin` (remove waves of a given length, keep the form; stand-in for Surface Smooth; give `scale` in world units), `laplacian` (rounds and shrinks volume — last resort for tiny noise, never the first move on a shelf, pinch or lump). Give `factor`+`repeat` *or* `scale`, not both. Always give `fade` (world units) so the selection edge does not leave a seam. `strict` refuses a `scale` under two local edges (subdivide first). `mode: band` takes `low` and `high` (world units) and optional `repeat`, `strength`, `keep`, `fade`: it removes wavelengths in that band and keeps both the form and the fine detail; use it for streaks, not as everyday polish (`taubin` with `scale` is the usual tool). `tangential: true` slides each selected vertex toward the neighbour mean with the normal part of the move removed, so spacing evens out and the shape (a crease, a cup) holds; open-border vertices stay fixed. Use it to restore grid spacing on skin after a nearby edit, and prefer it to laplacian / taubin when the form must not flatten. `group stitch` is this relax on only the group's border strip. Don't use this to hold a rim and relax only the interior of a just-fitted loop — `loop_to_outline` `relax` does that in one step (same Laplacian internals); or select the interior and `select_smooth` `relax` yourself. Blender: Smooth Vertices; Relax; Taubin / Surface Smooth (partial); Relax for `tangential`. Params: `mode`, `factor`, `repeat`, `scale`, `fade`, `strict`, `tangential`, and for `band`: `low`, `high`, `strength`, `keep`.
- **`select_smooth_curve`** — relax an *edge chain or rim* into a smooth curve. `boundary: true` follows open edges only (a rim vertex with a spoke still moves). `carry` lets nearby skin follow. Use to clean a jagged opening or a hairpin that is meant to be a curve. Don't use it to polish a surface patch (`select_smooth`). A true hairpin that reverses in one step will fold: recut the chain. Blender: a curve smooth / relax on a loop, closer to a boundary brush than to Smooth Vertices. Params: `factor`, `repeat`, `boundary`, `carry`.
- Brush smoothers — see `brush_stroke` `smooth` / `relax` / `taubin`. Use when the polish should stay under a tip. Don't use a stroke when the whole selection should move evenly (`select_smooth`).

---

## Remesh

- **`retopo`**, **`retopo_strip`** — Rebuild topology to a target face count or lay a strip of quads along a guide.
- **`project_all`** — Project a part onto another surface from `target_doc` or `target_path`. Limit travel with `max_distance`.
- **`polish_features`** — Smooth a part or selection while preserving creases and seams. Adjust `steps`, `strength` and `crease_angle_deg`.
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
- **`landmark_set`**, **`landmark_get`**, **`landmark_clear`**, **`landmark_marks`**, **`add_landmarks`**, **`pixel_to_world`**, **`world_to_pixel`**, **`subject_set`**, **`subject_get`** — `landmark_set` / `get` / `clear`, `landmark_marks`, `add_landmarks`, `pixel_to_world`, `world_to_pixel`, `subject_set` / `subject_get`. Use to name points on the reference and in the world, and to record the subject (age, build, primary ref). Don't move a feature by a detector delta you have not checked against the photos.

---

## Evaluation and inspection

- **`render_view`** — a deterministic render of the mesh. Use every round as the picture you actually look at, next to the photo. Params: `yaw`, `pitch`, `center`, `extent`, `frame` (`all`, `selection`, `feature`), `size`, `png`, `light` (`studio` or `headlight`), `shading`, `light_dir` (key light from the photo's direction), `wire` (wireframe on top — use this when checking topology, joint continuity, an ear root, or a free rim), `clip` and `time` (render a posed animation frame without editing the mesh), `part` (part name or list of part names) and `hide_slots` (list of slot names) to inspect the bare body or one layer without editing the mesh, `worn` (true: leave out the faces the equipped options hide, as the viewer draws them; slots in `hide_slots` hide nothing), `hard_edges` (degrees) to shade a hard-surface model with crisp corners, `bones` (true, or a list of bone names: the bones drawn over the render through the skin, posed by `clip`; `_l` blue, `_r` red, the rest yellow — use it to check joint placement and a pose), plus normals / radius / curvature when needed. Don't guess a field (`mesh_commands`). Don't treat a pretty render as a passed gate. Blender: a viewport render; `light_dir` + `wire` + `part`/`hide_slots` let an agent match a photo's lighting, read topology, and strip clothing slots in one shot.
- **`probe`** — pick the surface under a view ray. Use to read a point. Don't pick an opening's faces with a front probe (you often hit the wrong side of a corner); use `select` `by: normal` intersected with a region, and read the reply's `normal`.
- **`check`** — the full `genos-meshcheck` report (topology, UV, skin, pose, budget). Use before export or as a hard topology gate. Optional `triangle_budget`, `texture_size`. Don't use it as a likeness score.
- **`evaluate`** — rig fit, deformation, optional clothing poke-through (`inner`, `outer`), optional face/head part (`face`), optional bare-body skin integrity gate (`body`: root skin part name; `separate`: list of intentionally separate child parts such as eyeballs or hair — fails if skin has > 1 disconnected island, degenerate faces, folded edges > 100°, or > 2% slivers, and reports reference/region/seam counts), plus the checks. Changes nothing. Use before dressing a bare body and when a character has a rig or clothes. Don't use it as a sculpt likeness gate.
- **`reference_set`**, **`reference_check`**, **`reference_detail`**, **`reference_score`**, **`reference_compare`**, **`reference_overlay`**, **`feature_compare`**, **`import_parts`** — register photo references, score / overlay / compare the mesh (or named features) against them. Use `reference_score` and overlays after a block-out, and `feature_compare` for a named part. Don't skip a visual check of the render: a score can be green on a still-wrong form. Agent-native photo gates.
- **`surface_quality`** — roughness / crease damage on the surface; `exclude_intended: true` skips `feature_mark`ed creases. Scope with `part`, `selection`, `ball`, or `group`. With `group`, the reply also includes that group's face aspect, quad-corner skew, and inside-offset (the same figures as `group op:info`). Use after sculpt or a warp. Don't chase every crease you meant to have (mark it first).
- **`junk_report`** — degenerate faces, slivers, folds. Scope with a selection, `part`, or `all: true`. Use after re-cut openings and at corners a ripple average can hide. `skip_intended: true` is opt-in. Don't use ripple or a silhouette score in its place. Use `by_part: true` for `slivers_by_part`, ranked by flagged face count. `top: 0` hides examples but keeps the counts. `slivers` counts a polygon once if any fan triangle fails. `sliver_triangles` counts each failing fan triangle. `min_angle_deg` gives the minimum angle across the tested triangles or null if there were none. Params: `sliver_deg`, `fold_deg`, `top`, `skip_intended`, `by_part`.
- **`loop_report`** — rim smoothness: signed turn and jag along a loop, and bend across nearby rings. Use on an opening or a roll that looks jagged even when `junk_report` is clean. `smooth` is true when both limits pass. Don't chase a deliberate hairpin (check `worst`). Params: `rings`, `exclude_parts`, `jag_limit`, `band_limit`, `top`.
- **`pole_report`** — poles (valence ≠ 4) in scope. The list is capped; the reply has the total, `poles_listed`, and `truncated: true` when the cap hid some, so the cap is not mistaken for the count. Use when placing or hunting poles; poles should sit on flatter areas. Don't "fix" a required five-pole at a feature.
- **`ripple_report`** — a mid-frequency ripple measure. Use as a lump/wave gate. Don't trust it alone around a millimetre-wide spike (`junk_report`).
- **`selection_inspect`** — see [Selection](#selection). Use before and after an edit to confirm what moved.

### UVs, rigging, skin and baking

- **`rename_bone`**, **`add_twist_bones`** — Rename a rig bone from `name` to `to`, or add twist bones.
- **`smooth_weights`**, **`lock_part_bone`** — Smooth skin weights with `steps` and `strength`, or bind a part to a bone.
- **`add_corrective_shape`**, **`record_slot_shape`**, **`correctives`** — Add a deformation correction, record a slot shape or inspect corrective shapes.
- **`bake_maps`**, **`build_game_mesh`** — Bake a high detail surface from `high_doc` or `high_path` onto the open mesh, or build game files from `source_dir`. Choose `out_dir` for the output.
- **`project_uvs`**, **`mark_seams`**, **`seams`**, **`islands`** (`summary: true` for `{faces, first}` per island), **`unwrap_uvs`**, **`pack_uvs`** — UV layout. Use only once the form and topology have settled. Don't unwrap mid-sculpt. For multi-part characters or closed shells without manual seams, prefer `project_uvs {projection: "box", size: 1.0}` followed by `pack_uvs {equalize: true, gap: 0.0005}` instead of `unwrap_uvs` (LSCM on closed seam-less shells can explode UV coordinates and cause `pack_uvs` to collapse islands to zero). The box projection marks a seam wherever two faces take different sides; `equalize` gives every island one texel density. On the M4 body this took the 4096 map from 6% to 71% covered. `project_uvs` takes `part` to project one part.
- **`add_bone`**, **`set_bone_parent`**, **`move_bone`** (reposition an existing bone's rest `position` and optional `tail` without rebuilding weights; place a weapon bone pivot at the grip center so clip rotations never swing the grip out of the hand), **`set_weights`** (uses the selection when `vertices` is omitted), **`transfer_weights`** (copies nearest-surface weights from one part to another), **`auto_weights`**, **`set_clip`** (tracks of keys `{time, rotation, offset?}`: Euler degrees about the bone's head, then an optional move of the head in metres in the parent's frame), **`remove_clip`**, **`clips`**, **`sample_clip`** — rigging and animation clips (saved with the document). Use after the mesh is a character, not during an ear benchmark.

---

## Cross-check against coverage notes

`docs/systems/mesh-tool-coverage.md` is the map of *expert jobs*. Offset Edge Loop Cut is `select_loop_cut` with `offset` or `distance`. Solidify is `select_solidify`. The coverage note remains the map of jobs we still lack (boolean, dyntopo, scrape/fill as a first-class brush, snake hook, lattice, spin/screw, and a true Surface Smooth).

## Registry

Generated from the typed mesh command registry. `lint-mesh-tools` checks this table both ways.

| Command | Kind | Doc |
|---|---|---|
| `group` | edit | Define, combine, grow, lock and stitch named vertex groups. |
| `add_part` | create | Add a named part from vertices, faces, or the selection. |
| `part_add_verts` | edit | Add vertices to a named part. |
| `seam_add` | edit | Record a seam between two parts. |
| `seam_remove` | edit | Remove a recorded part seam. |
| `seam_check` | read | Check recorded part seams. |
| `seam_select` | select | Select the vertices of a recorded part seam. |
| `rename_part` | edit | Rename a part. |
| `set_part_parent` | edit | Set a part's parent. |
| `set_part_relation` | edit | Set a part relation: unique, mirror, or instance. |
| `set_part_color` | edit | Set a part colour, or null to take the parent. |
| `set_part_material` | edit | Set a part material recipe, or null to take the parent. |
| `remove_part` | edit | Remove a named part. |
| `parts` | read | List part names. |
| `part` | read | Summarise one part. |
| `inflate_part` | edit | Inflate a named part along its normals. |
| `retopo` | edit | Retopologise the mesh or a part toward a face or edge target. |
| `retopo_strip` | edit | Retopologise a strip of quads along a guide. |
| `bake_maps` | read | Bake normal, AO and curvature maps from a high mesh. |
| `build_game_mesh` | read | Write the game mesh and its maps. |
| `add_bone` | create | Add a bone at rest. |
| `set_bone_parent` | edit | Give a bone a new parent. |
| `move_bone` | edit | Move a bone's rest position or tail. |
| `rename_bone` | edit | Rename a bone and keep its weights. |
| `set_weights` | edit | Set explicit skin weights. |
| `transfer_weights` | edit | Transfer weights from one part to another. |
| `auto_weights` | edit | Compute automatic skin weights. |
| `smooth_weights` | edit | Smooth skin weights. |
| `lock_part_bone` | edit | Lock a part to one bone. |
| `add_twist_bones` | create | Add humanoid twist bones. |
| `add_corrective_shape` | edit | Add a corrective shape. |
| `record_slot_shape` | edit | Record a slot shape from a sculpt. |
| `correctives` | read | List corrective shapes and their drivers. |
| `sockets` | read | List resolved sockets, optionally posed by a clip. |
| `fit_to_layer` | edit | Fit named parts to a worn layer. |
| `contact_check` | read | Measure contact between parts and a layer. |
| `project_all` | edit | Project a part onto a target mesh. |
| `polish_features` | edit | Polish feature edges while keeping creases. |
| `reference_overlay` | read | Write a photo overlay of a region. |
| `reference_compare` | read | Compare a region against its photo. |
| `import_parts` | create | Copy named parts from a saved document. |
| `add_landmarks` | edit | Add landmarks on a region. |
| `feature_compare` | read | Compare feature measurements. |
| `landmark_marks` | edit | Cast landmark marks onto the mesh. |
| `voxel_remesh` | edit | Remesh a scope onto a voxel grid. |
| `select_mode` | select | select mode. |
| `select` | select | select. |
| `select_skin` | select | select skin. |
| `region_set` | create | region set. |
| `landmark_set` | edit | landmark set. |
| `landmark_get` | read | landmark get. |
| `landmark_clear` | edit | landmark clear. |
| `pixel_to_world` | read | pixel to world. |
| `world_to_pixel` | read | world to pixel. |
| `subject_set` | edit | subject set. |
| `subject_get` | read | subject get. |
| `region_tick` | edit | region tick. |
| `region_list` | read | region list. |
| `focus` | read | focus. |
| `select_outline_loop` | select | select outline loop. |
| `select_loop_profile` | read | select loop profile. |
| `select_smooth_curve` | edit | select smooth curve. |
| `checkpoint` | edit | checkpoint. |
| `checkpoint_revert` | edit | checkpoint revert. |
| `checkpoint_prune` | edit | checkpoint prune. |
| `checkpoint_list` | read | checkpoint list. |
| `select_outline` | select | select outline. |
| `selection_save` | select | selection save. |
| `selection_load` | select | selection load. |
| `selection_inspect` | read | selection inspect. |
| `select_move` | edit | select move. |
| `select_scale` | edit | select scale. |
| `select_taper` | edit | select taper. |
| `select_mirror` | edit | select mirror. |
| `select_rotate` | edit | select rotate. |
| `select_extrude` | create | select extrude. |
| `select_inset` | edit | select inset. |
| `select_bevel` | edit | select bevel. |
| `select_loop_cut` | edit | select loop cut. |
| `select_fill` | edit | select fill. |
| `select_delete` | edit | select delete. |
| `symmetrize` | edit | symmetrize. |
| `select_duplicate` | create | select duplicate. |
| `select_separate` | create | select separate. |
| `select_shrink_fatten` | edit | select shrink fatten. |
| `select_smooth` | edit | select smooth. |
| `lid_open` | create | lid open. |
| `select_push_toward` | edit | select push toward. |
| `rim_rings` | edit | rim rings. |
| `loop_bridge` | edit | loop bridge. |
| `region_remesh` | edit | region remesh. |
| `loop_report` | read | loop report. |
| `junk_report` | read | junk report. |
| `select_subdivide` | edit | select subdivide. |
| `select_weld` | edit | select weld. |
| `select_dissolve` | edit | select dissolve. |
| `recalculate_normals` | edit | recalculate normals. |
| `select_triangulate` | edit | select triangulate. |
| `select_tris_to_quads` | edit | select tris to quads. |
| `outline_patch` | create | outline patch. |
| `loop_to_outline` | create | loop to outline. |
| `outline_trace` | read | outline trace. |
| `outline_fit` | read | outline fit. |
| `outline_deviation` | read | outline deviation. |
| `outline_extract` | read | outline extract. |
| `conform_warp` | edit | conform warp. |
| `ripple_report` | read | ripple report. |
| `outline_snap` | read | outline snap. |
| `pole_report` | read | pole report. |
| `feature_mark` | edit | feature mark. |
| `nostril_cut` | create | nostril cut. |
| `layer_along` | create | layer along. |
| `select_slide` | edit | select slide. |
| `select_knife` | edit | select knife. |
| `select_knife_project` | edit | select knife project. |
| `select_bisect` | edit | select bisect. |
| `select_shrinkwrap` | edit | select shrinkwrap. |
| `select_cast` | edit | select cast. |
| `select_solidify` | edit | select solidify. |
| `select_shear` | edit | select shear. |
| `select_randomize` | edit | select randomize. |
| `select_array` | create | select array. |
| `surface_quality` | read | surface quality. |
| `mask_selection` | edit | mask selection. |
| `mask_invert` | edit | mask invert. |
| `mask_blur` | edit | mask blur. |
| `mask_clear` | edit | mask clear. |
| `mask_info` | read | mask info. |
| `reference_set` | edit | reference set. |
| `reference_check` | read | reference check. |
| `reference_detail` | read | reference detail. |
| `reference_score` | read | reference score. |
| `multires_add` | edit | multires add. |
| `multires_level` | edit | multires level. |
| `multires_info` | read | multires info. |
| `multires_apply` | edit | multires apply. |
| `brush_stroke` | edit | brush stroke. |
| `save` | read | save. |
| `import_document` | create | import document. |
| `load` | edit | load. |
| `probe` | read | probe. |
| `render_view` | read | render view. |
| `set_slot` | edit | set slot. |
| `remove_slot` | edit | remove slot. |
| `set_active` | edit | set active. |
| `slots` | read | slots. |
| `set_option_effects` | edit | set option effects. |
| `worn` | read | worn. |
| `layer_check` | read | layer check. |
| `push_inside` | edit | push inside. |
| `links` | read | Read the document's asset links. |
| `set_skeleton` | edit | Set the skeleton asset link. |
| `set_anim` | edit | Set the animation asset link. |
| `set_clip_sets` | edit | Set the clip-set asset links. |
| `set_action` | edit | Add or replace a named action. |
| `remove_action` | edit | Remove a named action. |
| `set_socket` | edit | Add or replace a named socket. |
| `remove_socket` | edit | Remove a named socket. |
| `check` | read | Run topology, UV, skin, pose and budget checks. |
| `evaluate` | read | Score rig fit, deformation, clothing and skin integrity. |
| `project_uvs` | edit | Assign UVs by planar or box projection. |
| `mark_seams` | edit | Mark or clear UV seams on edges or a preset. |
| `seams` | read | List the edges still marked as seams. |
| `islands` | read | Group faces into UV islands cut by seams. |
| `unwrap_uvs` | edit | Unwrap islands; within is false, true, or stretch and density limits. |
| `pack_uvs` | edit | Pack UV islands into the unit square. |
| `set_clip` | edit | Write a named animation clip. |
| `remove_clip` | edit | Remove a named animation clip. |
| `clips` | read | List animation clips. |
| `sample_clip` | read | Sample a clip at a time. |
| `add_primitive` | create | Add a primitive mesh. |
| `add_template` | create | Add a named template mesh. |
| `describe` | read | Describe the open document. |
| `read` | read | Read the document as JSON. |
| `set_texture` | edit | Set the document or part texture. |
| `add_feature` | create | Add a named feature. |
| `flip_faces` | edit | Flip selected or named faces. |
| `subdivide` | edit | Subdivide the mesh or named parts. |
| `mesh_settings` | read | Read mesh settings. |
| `set_mesh_settings` | edit | Write mesh settings. |
| `command_schema` | read | List registered commands, or one command's schema. |
