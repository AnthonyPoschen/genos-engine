# select commands

Part of [mesh kernel](../mesh-kernel.md). Registry rows for this family.

| Command | Kind | Doc |
| --- | --- | --- |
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

## Notes

`import_document` copies a saved document in as a part. Selection: the mesh holds one selection in vertex, edge or face mode, journaled and undone like any edit, and flushed between modes as Blender does (all corners of a face selected selects the face). `select` picks by `all`, `none`, `ids`, `part`, `object`, `box`, `sphere`, `normal`, edge `loop`, edge `ring` (faces crossed are the face loop), `uv_island`, `bone` weight, `mirror`, or steps it with `grow`, `shrink` and `linked`, combined by `op` set, add, subtract or intersect. `selection_inspect` reports counts, bounds, centroid, mean normal, connected components and boundary edges, and with `png` writes a CPU-rendered picture (front, side and top, selection in orange showing through), so the same mesh always gives the same bytes. The ops act on the selection: `select_move`, `select_scale` and `select_rotate` (pivot median, bounds or a point, optional proportional falloff; `select_scale` with `axes`, one to three directions made orthonormal in order, scales by `factor` along each, in the selection's own frame), `select_taper` (`axis`, `from`, `to`: across the axis, `from` at the selection's low end to `to` at its high end), `select_mirror` (`axis` or `normal`, `point`; `copy` default true; mirrored faces are turned so they face out), `select_extrude` (optional `segments`, `taper`, `individual`), `select_inset` (optional `region`), `select_bevel`, `select_loop_cut` (optional `cuts`, `offset` or `distance`), `loop_bridge`, `select_fill` (optional `grid`), `select_delete`, and `symmetrize`. For clothing made from body faces: `select_duplicate` (copies in place, copies selected), `select_separate` (faces move into a new part and leave the old ones), `select_shrink_fatten` (along area-weighted vertex normals) and `select_smooth` (Laplacian toward edge neighbours; open-boundary vertices stay). Slots ([ADR 0047](../../adr/0047-asset-references-are-paths-with-a-key-fallback.md)): `set_slot` names a layer with its order inside to outside, `optional`, a `default`, and `options`, each showing `parts` of this document, another `mesh`, or a `material`, with optional `clip_sets` and `sockets` (a worn option gives the character those sockets or puts them in place of its own of the same name; `layers::resolved_sockets` takes the outermost worn layer's, `tests/socket_overrides.rs`); the older `alternatives` (part names) and `active` still read. `set_active` swaps (`option`, or `none` for an optional slot); `remove_slot` drops one and keeps its parts. The layer check judges the parts of the active options. An option also takes `hides` (regions: parts of this document it hides while equipped) and `shapes` (slot shape name to weight 0 to 1); `set_option_effects` sets them on one option, `record_slot_shape` (`name`, `base` checkpoint) records a slot shape from a sculpt and puts the rest pose back, `add_corrective_shape` with `driver: "slots"` takes explicit offsets, and with a bone driver (`bone`, `axis`, `trigger_deg`, `falloff_deg`) takes `deltas` or `base` (a checkpoint: it records the offsets of a sculpt since that checkpoint in the rest frame of the driver bone's parent, and puts the rest pose back), `correctives` lists every corrective shape and its driver, and `worn` (optional `wear`: slot to option) reports the hidden faces per region and each shape's weight. The layer check, `sample_clip` and the viewer judge and draw the mesh as the equipped options wear it ([slot hides and shapes](../slot-hides-and-shapes.md)); `layer_check` replies with that `worn` state. `layer_check` checks every active inner and outer pair, at rest, in sampled poses (each parented bone turned half the stress angle each way about each axis) and at every key time of every clip (named `clip@time`), the clips of its clip sets and of its active slot options' clip sets included (read from the working directory; the reply's `poses` counts what was judged, `clip_sets` the sets read, `problems` what did not read). An inner vertex counts only where the outer layer lies within `reach` along its normal, so partial cover (a shirt around a vest) is fine. In a pose only the inner vertices the outer layer covers at rest are judged: a sleeve outside the vest at rest lies against the vest's side when the arm comes down, which is the outfit worn, not the sleeve through the vest. A limb driven into an outer layer it was clear of at rest is therefore not this check's to find; count surface crossings for that. `poses` picks what is judged besides rest: `all` (default: the stress poses and every clip key), `clips` (the frames a player sees) or `rest`. `summary: true` replies with `checked`, `failing` and one line per failing pair (rest count, `worst_frame`, its count and depth). It fails when an inner vertex is outside the outer surface, and reports the count and max depth per pair, the worst pose (`worst_pose`, `worst`) and the worst clip frame (`worst_clip_frame`, `worst_clip`). Inner faces covered on every corner are listed for culling. `push_inside` moves those vertices back along the normal to `gap` under the outer surface. It refuses an inner part that is the outer part or nests in it (either way round): a part name includes its children, so the push would move a layer into itself. `reach` must be above 0 in both commands. Cleanup: `select_weld` with `at: center` merges the selection at its centre, keeping the lowest id. `select_dissolve` with `what: faces` joins each connected group of faces into one face along its outline; `what: edges` joins the faces on both sides of each selected edge. `recalculate_normals` makes winding agree, then turns each piece outward by signed volume. `select_triangulate` uses the shorter diagonal for quads and a fan for n-gons. `select_tris_to_quads` pairs the flattest triangles first, within `angle`. `select` also takes `non_manifold`, and `path` with `from` and `to` (shortest by length, ties to the lower id). Detail: `select_bisect` cuts the selected faces along a plane. Neighbouring faces get the same new vertices, so no T-junctions are left, and the cut edges are selected. Deform and sculpt: `select_shrinkwrap` puts each selected vertex on the nearest surface point of a part, plus `offset` along that face's normal. `select_cast` (shape `sphere` or `cylinder`), `select_shear`, `select_randomize` (SplitMix64 seeded, in id order) and `select_array` follow Blender. `brush_stroke` is a path of dabs (a one-point path is one dab; `on_surface: false` keeps the given centre): inflate along vertex normals, draw along the mean normal, flatten to the mean plane, pinch to the centre, grab by `delta`, crease (pinch plus press in), smooth toward edge neighbours, clay, clay strips, and mask (`value` is the target, 0 to 1). Every op is deterministic: sets are ordered by id and every walk starts at the lowest id. `tests/select.rs` checks each against Blender's behaviour. A list is one edit: the first refusal puts the mesh back and says which command (`command 2 (select_delete): nothing is selected; nothing changed`). `checkpoint` replies with the checkpoint it made and the count; `checkpoint_list` gives them all. `save` makes the folders its path needs.
