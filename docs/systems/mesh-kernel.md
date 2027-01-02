# Mesh kernel

Status: the first set is built as a library (`crates/meshkernel`, `genos-meshkernel`): primitives and the operations that need no solver. It is reachable over MCP as a native kind of open document (`mesh_doc_open` with `native`), beside the mesh-workbench documents, which stay the ones that edit a workspace. Native documents live in memory; there is no save to a workspace yet.

This is stage 7 of the native mesh authoring plan. A `Mesh` is the checks' `Model` (vertices, faces, UVs, objects, bones, weights, all by id) plus counters that hand out ids and never reuse one. An id an agent or a journal holds names the same vertex or face for the life of the mesh.

## What is built

| Part | What it does |
| --- | --- |
| `primitives::cuboid`, `cylinder`, `uv_sphere` | Closed meshes, wound counter-clockwise from outside. |
| `primitives::grid` | A flat open grid facing +y. |
| `primitives::lathe` | A solid of revolution about y from a `profile` of `[radius, height]` points and `segments` steps. A radius of 0 is a pole; an open profile is capped at each end off the axis; `closed: true` joins the last point to the first (a ring, or a tube with its bore). Barrels, muzzle devices, scope tubes, castle nuts. |
| `primitives::tube` | A capped round sweep through centers and forward tangents. See [the section controls](#place-sections-then-join-them). |
| `primitives::strip` | Extrude an open band of paired XY rails by a positive `depth` centered on z = 0. Give at least two `sections` of `[ax, ay, bx, by]`. With `bevel` omitted or zero, each interval adds four quads and each end adds one. A positive bevel cuts the four longitudinal corners along the section and z by the supplied distance. It must be less than half the depth and half every row width. Each interval then adds eight quads and each flat end adds three. The default depth is 1. The kernel checks adjacent cells for consistent winding and convexity, so inspect distant rows for overlap. See the [command example](../../skills/mesh-editing/TOOLS.md). |
| `primitives::loft` | Join horizontal ellipses with quad strips and cap both ends. Each row of `sections` gives `[height, center_x, center_z, radius_x, radius_z]` in local space. Use at least 2 finite rows in strictly increasing y order with positive radii. `segments` defaults to 24 and must be at least 3. The first vertex lies on the +x side of each ellipse. |
| `primitives::prism` | A polygon `outline` (`[x, y]` points, either winding) extruded `depth` along z. A concave outline is capped with ear-clipped triangles. `bevel` (a width under half the depth) rounds the cap edges in `segments` steps by insetting the outline (mitred corners). Receivers, grips, stocks, sight bases, magazines from a side photograph. |
| `delete_faces` | Removes faces and the vertices only they used. |
| `flip_faces` | Reverses winding. |
| `translate_vertices` | Moves vertices. |
| `weld` | Joins vertices within a distance into the lowest id. A face left with under three corners goes. |
| `mirror` | Adds the mirror image across an axis plane, wound to face out. Vertices on the plane are shared. |
| `extrude_faces` | Pushes a region along its normals, with a wall of quads along its boundary. Faces keep their ids. |
| `inset_faces` | Shrinks faces toward their centres with a ring of quads. |
| `loop_cut` | A new edge loop across a ring of quads, from one edge, at a position along it. Each quad becomes two; UVs are split with it. It refuses a ring that meets a triangle or an edge with more than two faces. |
| `bevel_edges` | A chamfer along chosen edges (`edges`: pairs of vertex ids; `width` across the faces), flat with one segment or rounded with `segments` (1 to 64) along a `profile` (0 up to but not including 1: 0 is the flat chamfer, 0.5 a circular arc where the two sides are as far from the corner as each other, near 1 a square corner). Each strip is cut into rows that follow a rational quadratic curve from one sector vertex to the other with the original vertex as its control point, so it leaves each face along the face; two strips that meet at a vertex share the curve. A cap over three or more strips is one flat polygon over every row's end, not a curved patch. The reply carries the topology check of the result (`failures`, `boundary_edges`, `non_manifold_edges`, `degenerate_faces`, `faces`). Each vertex the edges touch splits into one vertex per sector of faces between beveled edges; a quad joins each beveled edge's two sides and a vertex with three or more beveled edges gets a cap face. Face ids stay; strips and caps are new and carry no UVs. It refuses an edge without exactly two faces, a vertex on the surface's edge or with a single beveled edge (a bevel must continue along another), faces that fold back at a vertex, and a width of half the shortest edge it touches or more. It also refuses a result the topology check names when the mesh was clean. |
| `subdivide` | Catmull-Clark subdivision of the whole mesh or detached `parts`, `levels` 1 to 4, with optional semi-sharp `creases` (`[vertex, vertex, sharpness]`; De Rose, Kass and Truong 1998). Old vertices keep their ids; edge and face points are new vertices; each affected face is replaced by quads. A crease of sharpness `s` is sharp for `s` levels (a fractional part blends the smooth and sharp rules); a boundary edge is always sharp, so an open outline holds. A vertex with two sharp edges follows the crease rule and with three or more, or only two edges, is held in place. UVs are subdivided linearly at the corners, skin weights are averaged onto the new vertices (four influences at most), seams split with their edges, and a new vertex joins an object when its parents all do. It refuses an edge with three or more faces, a crease that is not an edge or has a bad sharpness, a result over the `max_faces` setting, and a result the topology check names when the mesh was clean. The `max_faces` setting is 10,000,000 by default. `mesh_settings` reads it and `set_mesh_settings {max_faces}` changes it for the open document. The setting is not saved in the file. Creases are given with the command, not stored on the mesh. `crease_angle` (degrees) adds a crease on every edge whose two faces turn by more than that angle, of `sharpness` (default: the level count, so it stays sharp through every level): a hard-surface master's corners hold while its bevels and curves smooth (`Mesh::sharp_edges`). The reply carries the topology check. |
| `project_uvs` | UVs by projection: `planar` along an axis, or `box` (each face along its dominant axis, turned so none is mirrored), `size` mesh units to one UV unit. Replaces the chosen faces' UVs; none chosen means all; `part` chooses a part's faces (its child parts' too). A box projection marks a seam on every edge between two faces that take different sides, so each side is its own island: before, a closed shell stayed one island whose sides overlapped, and a pack placed them on top of each other. |
| `mark_seams`, `seams` | Mark edges (`edges`: pairs of vertex ids) as seams, or clear them with `seam: false`; `seams` lists those still on a face. A seam is an edge the surface is cut along for unwrapping. They are kept with the mesh and undone with it, but are not in `project.json`. |
| `islands` | Groups of faces that meet across an edge that is not a seam (the edge of a chosen set counts as a cut). Replies with `count` and each island's face ids (as `{count, ranges}` past 64 ids); `summary: true` gives each island as `{faces, first}`. |
| `unwrap_uvs` | Flatten each island: first by least squares conformal maps (Lévy et al. 2002) with two vertices pinned, then an area pass of 30 or fewer local/global steps (as-rigid-as-possible, Liu et al. 2008) with a rigid weight of 0.4, which pulls the conformal map's blown-up areas back (a sphere's texel density ratio goes from 9.6 to 2.8). An island comes out at the size of the surface it covers (a UV unit is a mesh unit), turned to the smallest bounding box. Replies with the UV stretch (mean, p95, max) and the texel density ratio from the UV check. By default (`within` left out or `true` for the plan's limits, stretch p95 2 and density ratio 3, or `{stretch, density_ratio}`) an island over a limit is cut across its longest direction (the cut edges become seams) and unwrapped again, up to four rounds; the reply gives `cuts` as `{count, sample}` (the first 16 edge pairs; `seams` lists them all) and `unmet` (islands still over). A sphere with one seam gets stretch p95 2.3 and ratio 2.8, so one seam meets the ratio and not the stretch; the default cuts it into two hemispheres at p95 1.25 and ratio 1.25, and a closed mesh with no seams at all gets its first cut that way. `within: false` is the plain unwrap, with no cuts and no `cuts` or `unmet` in the reply. Islands lie on top of each other until packed. |
| `pack_uvs` | Place every island of the mapped faces in the unit square at one scale (so the density ratio between them is kept), tallest first on shelves with a `gap` (a share of the square) all round. `equalize: true` first scales each island so its UV area per square metre of surface is the median (`Mesh::equalize_uv_density`: an unwrap gives each island its own scale, measured at a 60 to 1 spread on the M4 body) and lays a tall island on its side so shelves stay low. Replies with the scale, the share of the square used and, with `equalize`, the largest scale change. |
| `import_document` | Copy a saved document in as part `part` (default the file name), under `parent` when given. Its parts come along nested under `part`, with their colours. Its origin goes to `at`, or to this document's socket `socket` (an attachment placed at its mount). With `bone` every new vertex follows that bone alone (a rigid prop); otherwise its weights are kept where this rig has their bones, and the reply counts `unweighted` vertices. The new faces are selected, so `select_move` and `select_rotate` put it in place. A part name the document already has is refused. |
| `add_bone`, `set_bone_parent`, `set_weights`, `auto_weights` | A bone at rest (head, optional tail, optional parent). `set_bone_parent` gives a bone a new parent (or `null` for a root) and keeps its rest position; it refuses a cycle. `set_weights` without `vertices` weights the selection. `transfer_weights` (`from`, `to` part names) gives each vertex of `to` the weights at the nearest point of `from`'s surface, blended across that triangle's corners, so a garment bends with the body under it. Explicit weights (1 to 4 influences, non-negative, summing to 1). Automatic weights to the 1 to 4 nearest bone segments, by one over the squared distance (`method: distance`), or by bone heat (the default). Bone heat cuts each quad along its shorter diagonal (not from its first corner), and drops bones tied at the 4-influence cut, so a mirrored mesh gets mirrored weights within 1e-6 (`tests/bone_heat_mirror.rs`). |
| `set_clip`, `remove_clip`, `clips`, `sample_clip` | A named clip of euler-degree keyframes (`tracks`: `{bone, keys: [{time, rotation}]}`) on the open document, kept and undone with it, not written into the rest mesh. `duration` 0 is the last key's time. `sample_clip` (`name`, `time`, optional `loop`) skins with the same matrices as the pose check (X then Y then Z about the rest pivot) and replies with each bone's posed head and tail and each vertex's posed position. Time is held in `0..duration`, or wraps when `loop` is true. A bone with no track stays at rest. |
| `append` | Copies another mesh in with fresh ids. |

Every operation reports a `Change` (vertices and faces added and removed, by id), which is what a journal entry needs. An operation that fails says why and leaves the mesh as it was.

### Prevent thin faces in a prism or lathe

`junk_report` counts a face once if any of its fan triangles falls below `sliver_deg`. The `sliver_triangles` field counts individual failing fan triangles. The `min_angle_deg` field reports the least angle across all fan triangles of nondegenerate faces in scope, or null for no samples. Set `by_part: true` to rank `slivers_by_part` by count. The smallest direct part containing all corners owns the face. Ties use the name. Unassigned faces use `null`. The `top` limit applies only to examples. Run the same query before and after an edit.

For a new lathe or prism, set both `min_angle_deg` (above 0 through 60) and `triangle_budget` (positive integer) inside `primitive`. The limit applies to this primitive. The remaining document face budget also caps the triangle count. Without these options the construction stays unchanged.

The lathe spaces extra rings along constant-radius spans according to the chord and angle. The kernel checks the same fan triangles as `junk_report`. It flips a diagonal only within a flat patch when both new angles improve the previous minimum. It bisects long edges on both sides together, favoring creases over similar-length diagonals. It keeps polygons whose original fan survived. Refined regions can become triangles. Keep the source cage for later subdivision.

The kernel refuses degenerate input, exhausted budgets and a target it cannot reach in 20 rounds. Each round allows 16 passes over diagonals. The method cannot guarantee a solution for every outline. No partial edit enters the document. Check folds, silhouette, shading and total triangles separately.

The [debug example](../../debug/mesh-kernel/README.md#test-thin-faces) shows the input and checks. The [revolver study](../plans/on-mars-3d-revolver.md#sliver-repair) records the tradeoffs.

### Loft a curved part

Use `mesh.doc_open` with `native.primitive` for a new shape. Use `add_primitive` for one selected, undoable part in an existing document. The usual `at` and `rotate` apply to the whole loft. Sections stay parallel even when their centers follow a curve.

With default caps a loft adds `(rows - 1) × segments + 2` faces. The kernel checks the remaining `max_faces` budget before building the rings. The default ceiling applies on open. Bad rows report their index. A refusal leaves the document unchanged. Check the result with `describe` and `junk_report` on the named part. Uneven spacing can leave slivers even when the mesh is closed.

The [mesh debug binary](../../debug/mesh-kernel/README.md#test-a-native-loft) accepts a primitive object in a file ending in `.primitive.json` through `--master PATH`. This exercises subdivision, selection, mirror and undo on the same primitive as the document commands.

### Space a cage before adding support loops

`select_space` redistributes selected edge chains by sampled cubic arc length. The optional `factor` is greater than zero and at most 1 (default 1). An open chain keeps both ends. A closed chain pins the lowest vertex ID. Branches fail. On a loft with aligned stations use `axis` x, y or z to omit in-plane edges and reconcile shared station heights. Compare `ratio_before`, `ratio_after` and `max_move`. A free pass warped a previously planar section by 5.2 mm. Check section shape separately. Run `cargo test -p genos-meshkernel --test curve_smooth`.

### Place sections, then join them

Use [tube](../../skills/mesh-editing/ASSEMBLIES.md#bend-a-round-rail-or-cable) with `add_primitive` or a starting primitive. Give a positive `radius`, `segments` around the circumference (default 16), `sections` of [x,y,z,tx,ty,tz] and `cuts` per span. The tangent indicates forward direction. A span with zero cuts directly joins its end rings. The capped solid sweep checks local geometry. Distant spans can still intersect. Compare the end normal and chord. Run `cargo test -p genos-meshkernel --test tube`.

A `lathe` accepts `flats` and `flat_radius` together. See [the profile limits](../../skills/mesh-editing/TOOLS.md#turn-flats-and-a-round-bore) and [the replay batch](../../skills/mesh-editing/flange.json). A doubled profile row on a 96-segment plug previously created 96 degenerate faces. Duplicate consecutive rows now fail, including the join on closed profiles. Run `cargo test -p genos-meshkernel --test flats` for this fault and the hex-to-circle transition.

### Repeat selected faces or a part tree

`select_array` accepts `count` additional copies (1–256). Use `offset` for linear steps. For equal angles around a circle give both `axis` and `pivot` as three numbers each. The axis must have length. The pivot is a world point. Mixing both modes fails before duplication. Each copy rotates directly from the source. The copies form the new selection. One undo removes the array.

Without `part`, copies retain UVs and vertex memberships. With `part`, the named root and its descendants supply the faces. Give the root of a complete assembly. Each new tree has unique parts with suffixes `_2`, `_3` and so on. Existing target names fail. The reply lists the new roots in `copies`. Each new root shares the source parent. Children follow their own new root. Colors, materials and part texture paths carry over. Reused UVs can overlap. No later edit propagates across copies.

Run `cargo test -p genos-meshkernel --test documents a_radial` for an off-center hub, invalid requests and undo. Run `cargo test -p genos-meshkernel --test parts a_repeated` for independent movement. See [the array example](../../skills/mesh-editing/TOOLS.md#repeat-a-station).

### Orient a graphic

`project_uvs` accepts `flip_v` (default false). It replaces V with 1 − V on projected faces. Check the [sampled graphic](../../skills/pbr-materials/SKILL.md#upright-graphics-on-a-panel) after projection. UV bounds alone missed an inverted dial. Run `cargo test -p genos-meshkernel --test project_uvs` to verify the coordinate change and scope.

## The gate

After each operation a closed mesh is still closed and consistently wound. The tests run `genos-meshcheck`'s topology check on the result, and the signed volume says whether the faces still point out. Extruding a face of a 2 by 2 by 2 box by 1 adds exactly 4 of volume, and an inset then a 0.25 extrude adds exactly 0.25.

## Choices

- Skin weights follow a vertex to its copy (extrude, inset, mirror). A loop cut blends the two ends of each crossed edge at the cut. A mirror copies the weights as they are: it does not swap `_L` and `_R` bones, so a mirrored rig needs its other side's bones and weights set after. Objects are not extended: a new vertex is in no named set until something puts it in one.
- The walls of an extrude and the rings of an inset carry no UVs. A mesh that has UVs reports them incomplete until `project_uvs` (or the unwrap of the UV stage) maps them. That is the honest answer, not a bug. A projection gives a stretch of 1 on a box or a flat grid; it is not an unwrap, so it overlaps and cuts nothing on a curved mesh.
- An inset is one face at a time. Two neighbours each get their own ring.
- Ids come from counters held in the `Mesh`. Loading a model starts after its highest id.

The table above names the library methods. The document commands for the same edit jobs are the `select_*` forms (and `symmetrize`, `inflate_part`, `brush_stroke`); see `skills/mesh-editing/TOOLS.md`.

## Open documents

Native `mesh_doc_command` names go through the typed registry in `crates/meshkernel/src/document/registry.rs`. Each registered command declares its name, params, kind (`read`, `select`, `edit`, `create`), lock rule and one-line doc next to its handler. A culled name errors `culled; use X`. The group-scope key declared here is `in_groups` (draft #556); runtime still reads `within` until that rename lands. `group` is lock-subject only for `op: stitch`. Surface and UV commands (`check`, `evaluate`, `project_uvs`, `mark_seams`, `seams`, `islands`, `unwrap_uvs`, `pack_uvs`) are registered too; `unwrap_uvs` `within` is typed `any` because it is an object or a bool. Every live command is registered. Dispatch looks the name up in the registry; the old dispatcher chain and the LIGHT, SELECTING and lock-exempt name lists are gone. `save` and `load` declare history Save or Load. Light edits declare `light`.

Replicated state: none; a native document is a local authoring store. Authority: the process that holds the document. Prediction / rollback: none. Determinism: command replies are deterministic for the same mesh and command. Headless server: the same document commands run with no window.

`mesh_doc_open` takes `workspace` (a mesh-workbench workspace) or `native`: `{}` for an empty mesh, `{"primitive": {"kind": "cuboid", "size": [2, 2, 2]}}` (kinds `cuboid`, `cylinder`, `uv_sphere`, `grid`), or `{"import": "dir or project.json"}` to read a mesh-workbench project into a native mesh (read only; the project is not written back). One list, `mesh_docs`, shows both kinds, and a name is held by one kind only.

`mesh_doc_command` takes one command object or a list of up to 1024: `describe` (counts, part count, and the topology failures), `read` (every id and position), `add_primitive` (with `at`, or the older name `position`), `flip_faces` (without `faces`, the selected faces), `subdivide`, `project_uvs`, `mark_seams`, `seams`, `islands` (with `summary: true` for `{faces, first}` per island), `unwrap_uvs`, `pack_uvs`, `import_document`, `add_bone`, `set_bone_parent`, `set_weights` (without `vertices`, the selection), `transfer_weights`, `auto_weights`, `set_clip`, `remove_clip`, `clips`, `sample_clip`, `check`, `evaluate`, and `set_texture`. Parts: `add_part`, `rename_part`, `set_part_parent`, `set_part_relation`, `set_part_color` (`color` is linear `[r, g, b]`, each 0 to 1, or `null` to take the parent's), `set_part_material` (`material` is a recipe name, a reference to a `.recipe` file, or `null` to take the parent's; see [material recipes](material-recipes.md)), `remove_part`, `parts`, `part` (a compact summary with the part's `color` and `material`; `vertices: true` drills down to ids), and `inflate_part`. A part's colour is saved with the document. `set_texture` (`path` to a PNG or JPEG, or `null`) gives the document a base-colour image; the file is decoded when it is set, so a bad path is refused then, and the reply has its size and `unmapped_faces`. With `part`, the image is that part's own map set (`part_textures`, saved in both formats): the part's faces and its child parts' faces draw it through their UVs, with the normal and ORM maps beside it, in place of the document's texture; a child part's own entry wins; the reply adds `faces`. `describe` lists `part_textures`. A placed document draws the image through its UVs when every face has UVs, and its part colours otherwise. The path is saved with the document and `describe` shows it. A placed document draws each face in the colour of the deepest part holding all its corners, or of that part's nearest coloured ancestor; a face of no coloured part draws in the viewer's grey. A part is a named vertex set the agent nests as it likes (body, then arm, then forearm). Each one records a relation: unique, a mirror of another part across a plane, or an instance of a shared piece. `inflate_part` offsets a part along its normals and applies the same operation to linked mirrors and instances until the link is broken. It is an inflate, not a shell: `select_solidify` gives a sheet a back and a rim. Topology edits that clone a vertex (extrude, inset, loop cut, bevel) keep the new vertex in the same parts; weld remaps them; missing ids are listed as `missing` on the summary. `evaluate` scores rig fit (bones inside the mesh), deformation, optional clothing poke-through (`inner` and `outer` part names), optional face/head part (`face`), optional bare-body skin integrity (`body` root skin part name and optional `separate` child parts such as eyeballs or hair: requires one continuous skin island, zero degenerate faces, zero folds over 100°, and sliver share at most 2%, and reports reference/region/seam counts), and the existing checks, and changes nothing. `check` runs all of `genos-meshcheck` (topology, UV, skin, pose, budget; optional `triangle_budget` and `texture_size`) and replies with its report and its failures, and changes nothing. Selection: the mesh holds one selection in vertex, edge or face mode, journaled and undone like any edit, and flushed between modes as Blender does (all corners of a face selected selects the face). `select` picks by `all`, `none`, `ids`, `part`, `object`, `box`, `sphere`, `normal`, edge `loop`, edge `ring` (faces crossed are the face loop), `uv_island`, `bone` weight, `mirror`, or steps it with `grow`, `shrink` and `linked`, combined by `op` set, add, subtract or intersect. `selection_inspect` reports counts, bounds, centroid, mean normal, connected components and boundary edges, and with `png` writes a CPU-rendered picture (front, side and top, selection in orange showing through), so the same mesh always gives the same bytes. The ops act on the selection: `select_move`, `select_scale` and `select_rotate` (pivot median, bounds or a point, optional proportional falloff; `select_scale` with `axes`, one to three directions made orthonormal in order, scales by `factor` along each, in the selection's own frame), `select_taper` (`axis`, `from`, `to`: across the axis, `from` at the selection's low end to `to` at its high end), `select_mirror` (`axis` or `normal`, `point`; `copy` default true; mirrored faces are turned so they face out), `select_extrude` (optional `segments`, `taper`, `individual`), `select_inset` (optional `region`), `select_bevel`, `select_loop_cut` (optional `cuts`, `offset` or `distance`), `loop_bridge`, `select_fill` (optional `grid`), `select_delete`, and `symmetrize`. For clothing made from body faces: `select_duplicate` (copies in place, copies selected), `select_separate` (faces move into a new part and leave the old ones), `select_shrink_fatten` (along area-weighted vertex normals) and `select_smooth` (Laplacian toward edge neighbours; open-boundary vertices stay). Slots ([ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md)): `set_slot` names a layer with its order inside to outside, `optional`, a `default`, and `options`, each showing `parts` of this document, another `mesh`, or a `material`, with optional `clip_sets` and `sockets` (a worn option gives the character those sockets or puts them in place of its own of the same name; `layers::resolved_sockets` takes the outermost worn layer's, `tests/socket_overrides.rs`); the older `alternatives` (part names) and `active` still read. `set_active` swaps (`option`, or `none` for an optional slot); `remove_slot` drops one and keeps its parts. The layer check judges the parts of the active options. An option also takes `hides` (regions: parts of this document it hides while equipped) and `shapes` (slot shape name to weight 0 to 1); `set_option_effects` sets them on one option, `record_slot_shape` (`name`, `base` checkpoint) records a slot shape from a sculpt and puts the rest pose back, `add_corrective_shape` with `driver: "slots"` takes explicit offsets, and with a bone driver (`bone`, `axis`, `trigger_deg`, `falloff_deg`) takes `deltas` or `base` (a checkpoint: it records the offsets of a sculpt since that checkpoint in the rest frame of the driver bone's parent, and puts the rest pose back), `correctives` lists every corrective shape and its driver, and `worn` (optional `wear`: slot to option) reports the hidden faces per region and each shape's weight. A socket can be a surface socket (`set_socket` with `surface`), a slot can have `none` effects, `sockets` lists the sockets with what is worn, `fit_to_layer` records a fit shape and `contact_check` measures gear on the layer under it ([character fit](character-fit.md)). The layer check, `sample_clip` and the viewer judge and draw the mesh as the equipped options wear it ([slot hides and shapes](slot-hides-and-shapes.md)); `layer_check` replies with that `worn` state. References: `links`, `set_skeleton`, `set_clip_sets`, `set_action` and `remove_action` edit the document's key, skeleton, clip sets and own actions ([asset references](asset-references.md)); `save` writes the document's key, the key the file at that path holds, or a new one, without an undo step, and `load` follows a moved reference by its key. `layer_check` checks every active inner and outer pair, at rest, in sampled poses (each parented bone turned half the stress angle each way about each axis) and at every key time of every clip (named `clip@time`), the clips of its clip sets and of its active slot options' clip sets included (read from the working directory; the reply's `poses` counts what was judged, `clip_sets` the sets read, `problems` what did not read). An inner vertex counts only where the outer layer lies within `reach` along its normal, so partial cover (a shirt around a vest) is fine. In a pose only the inner vertices the outer layer covers at rest are judged: a sleeve outside the vest at rest lies against the vest's side when the arm comes down, which is the outfit worn, not the sleeve through the vest. A limb driven into an outer layer it was clear of at rest is therefore not this check's to find; count surface crossings for that. `poses` picks what is judged besides rest: `all` (default: the stress poses and every clip key), `clips` (the frames a player sees) or `rest`. `summary: true` replies with `checked`, `failing` and one line per failing pair (rest count, `worst_frame`, its count and depth). It fails when an inner vertex is outside the outer surface, and reports the count and max depth per pair, the worst pose (`worst_pose`, `worst`) and the worst clip frame (`worst_clip_frame`, `worst_clip`). Clips (`set_clip`) are saved with the document and loaded with it. Inner faces covered on every corner are listed for culling. `push_inside` moves those vertices back along the normal to `gap` under the outer surface. It refuses an inner part that is the outer part or nests in it (either way round): a part name includes its children, so the push would move a layer into itself. `reach` must be above 0 in both commands. Cleanup: `select_weld` with `at: center` merges the selection at its centre, keeping the lowest id. `select_dissolve` with `what: faces` joins each connected group of faces into one face along its outline; `what: edges` joins the faces on both sides of each selected edge. `recalculate_normals` makes winding agree, then turns each piece outward by signed volume. `select_triangulate` uses the shorter diagonal for quads and a fan for n-gons. `select_tris_to_quads` pairs the flattest triangles first, within `angle`. `select` also takes `non_manifold`, and `path` with `from` and `to` (shortest by length, ties to the lower id). Detail: `select_bisect` cuts the selected faces along a plane. Neighbouring faces get the same new vertices, so no T-junctions are left, and the cut edges are selected. Deform and sculpt: `select_shrinkwrap` puts each selected vertex on the nearest surface point of a part, plus `offset` along that face's normal. `select_cast` (shape `sphere` or `cylinder`), `select_shear`, `select_randomize` (SplitMix64 seeded, in id order) and `select_array` follow Blender. `brush_stroke` is a path of dabs (a one-point path is one dab; `on_surface: false` keeps the given centre): inflate along vertex normals, draw along the mean normal, flatten to the mean plane, pinch to the centre, grab by `delta`, crease (pinch plus press in), smooth toward edge neighbours, clay, clay strips, and mask (`value` is the target, 0 to 1). Every op is deterministic: sets are ordered by id and every walk starts at the lowest id. `tests/select.rs` checks each against Blender's behaviour. A list is one edit: the first refusal puts the mesh back and says which command (`command 2 (select_delete): nothing is selected; nothing changed`). A list of reads changes nothing and moves no revision. A command with `quiet: true` runs as usual and its place in `replies` is `{}`, so a long list returns only the replies the agent reads. The reply for a change is its `Change`: the ids added and removed, which the journal entry sits beside. A list of more than 64 ids comes as `{count, ranges}`, each run of consecutive ids as `[first, last]`. `checkpoint` replies with the checkpoint it made and the count; `checkpoint_list` gives them all. `save` makes the folders its path needs. Vertices a loop cut adds join every part and object that holds both ends of the edge they split.

`expect_revision`, the journal (author, command names, revision before and after) and `mesh_doc_undo` work as for the other kind. Undo gives back the mesh exactly as it was before the last edit, up to 64 edits deep, and it is itself journaled. Most edits keep a whole copy of the mesh as their undo step. Light edits keep only the values they change, as they were (`crates/meshkernel/src/record.rs`). A brush stroke without `refine` is light, also under a group lock, a mirrored group, a live mirror or `within`: its step keeps the vertex positions and mask values it changed, the mirror images and the vertices the lock put back included. `select`, `select_mode`, `selection_save` and `selection_load` (without `within`) keep the selection or the saved selection they changed. `save`, `multires_info` and `mesh_settings` (without `within`) are light and change nothing. A change to only the selection or the saved selections is journaled but is no undo step of its own, for a light edit as for a whole copy: its delta joins the newest undo step (`Editable::fold`), so undo puts it back with the edit before it. The saved history file writes a light step as `{"delta": text}`. It is a linear undo for the document, not the per-change inverse the plan reaches for later.

`mesh_doc_place` draws an open native mesh, or a mesh asset whose parts name open native meshes, in the scene. The reply is the scene handle, the source `mesh_doc:<name>` (the inspector's Open mesh button reads the document from `Model::document`), the triangle count and the box. The renderer draws it through the normal mesh path and uploads again when the document's revision moves. The editor can pick and select the row, and a move there moves the drawing. The placement is live only: `Scene::saved_models` leaves these rows out, so they are not written into the saved scene or a `.gsrc` source. Loading a different scene drops it; rebuilding the same scene's world puts it back while the document stays open. A mesh-workbench workspace cannot be placed.

## Not yet

- A curved corner cap (a rounded bevel's cap is flat), a bevel that ends mid-surface, a bevel by vertex or by width per edge, bridge, merge by selection, and the rest of the modelling list.
- The editor's mesh viewer renders full-screen on the GPU through `genos_render::Renderer` (full resolution, glTF PBR, normals smooth within 55 degrees and split at harder edges, the rule the bake uses; full-res textures, AgX, FXAA) when a hardware GPU is present, with a CPU fallback on software Vulkan ([the note](editor/mesh-viewer-shading.md)). Materials a mesh asset names are not yet resolved to factors.
- Saving a native document to a workspace or to the source format (ADR 0044).
- An inverse per `Change`, so one named earlier edit can be undone.
- Booleans and subdivision (stage 11). In the UV stage: a smarter cut than the plane across the longest direction (it fits spheres and other round shapes; a long thin mesh with a bend is cut crudely), island rotation and hole filling in the pack, a faster solver (the conjugate gradient steps of the first conformal map grow with the island's width), and island margins in texels.

## Reference silhouettes

`reference_set` loads a front or side image and cuts out the figure: the
pixels that differ from the crop's top-left colour by more than `tolerance`,
opened by `open` pixels to drop guide lines, keeping the largest connected
region, cropped tight. `reference_score` aligns by figure height: the mesh's
bounds and the reference's foreground are each one unit tall, feet at `v = 0`,
centred at `u = 0`. It reports IoU over a window (default the whole figure;
pass a smaller `window` to zoom on the head, hands or boots), and per
horizontal band the pixels the mesh is missing (grow there) and has in excess
(shrink there). That is the hill-climb metric: make an edit, rescore, undo when
the IoU falls. Each reference records its `source` (`user`, a URL, or `generated: <brief>`) and `licence` in the document. `reference_check` lists views cut from one sheet whose figures differ in pixel height by more than `tolerance` (a fraction), and a neck landmark (the narrowest row near the top) that disagrees across views; it also reports each view's landmarks, but cannot prove identity or that either view exists. For +Z forward use `mirror: true` on a right-facing side crop. Silhouettes don't see features inside the outline (eyes, mouth
in a front view); those need a side profile or a depth reference.

## Multires and strokes

`multires_add` keeps the current mesh as the low level and makes a high level by Catmull-Clark subdivision (`levels` 1 to 4), which becomes the edited mesh. Sculpt it with `brush` and `brush_stroke`. The detail is stored as each high vertex's object-space offset from plain subdivision of the low mesh. `multires_level` with `low` switches to the low mesh for proportions, rigging and animation. Switching back to `high` subdivides the edited low mesh again and adds the offsets, so the detail follows. It is refused, with nothing changed, when the low mesh's faces changed (the offsets would no longer line up). `multires_add` on a mesh that already has a level, from the high level, raises it: the high mesh and its rest positions are both subdivided again, so the low mesh and the sculpted detail stay, up to 4 levels in all. `multires_apply` keeps the high level as the mesh. The low mesh stays the one to rig and animate; the high level is for close-ups and bakes.

Plain smoothing pulls each vertex toward its neighbours' mean, which also shrinks a curved form: ten passes on a noisy sphere lose more than 3% of its radius. Two smooths keep the form. `relax` takes out each step's part along the vertex normal, so vertices slide along the surface: it evens out spacing and stretched quads after heavy strokes without flattening anything. `taubin` follows each smooth step λ with a back step μ = λ / (0.1 λ − 1) (Taubin's λ|μ with a pass band of 0.1): small bumps go, the size stays within 1%. Both are brush kinds (`brush`, `brush_stroke`) and `select_smooth` modes (`mode: relax` or `taubin`).

Detail goes where it is needed, and parts that must not drag each other stay apart. `select_subdivide` splits only the selected faces, with Catmull-Clark's topology (a quad per corner through the edge midpoints and the face centre) but the new points left on the old faces; a neighbour across a split edge takes the midpoint into its corner list, so the surface stays closed with no T-junction cracks. It is refused on a sculpt level, whose topology follows the low mesh. Separate parts (an eyeball as its own sphere, a lid shell over it, the lips, an ear) can be kept from affecting each other: `brush` and `brush_stroke` take `lock` (parts to leave alone) and `only` (the one part to touch). The lock masks those vertices for that one command and then puts the mask back; for a lasting hold, select the part and `mask_selection`.

A paint mask holds 0 (free) to 1 (protected) per vertex, as Blender's sculpt mask. Every brush dab and every `select_smooth` step is scaled by `1 − mask`, so a region can be fenced off, or an edit feathered into its surroundings: paint with a soft tip (`mask_paint` takes the brush tip fields), `mask_blur` to soften the edge, `mask_invert` to swap held and free, `mask_selection` to set the selected vertices, `mask_clear`. Each multires level keeps its own mask (it lives with the level's vertices), and `save` writes it.

Every brush dab fades from its centre to its rim by a falloff: `smooth` (smoothstep, the default), `sphere` (full almost to the rim), `sharp` (quadratic), `linear`, `constant`, or `custom` with `curve`, weights sampled from the centre to the rim. `feather` (above 0 up to 1, default 1) is the faded share of the radius: a feather of 0.3 keeps full weight out to 0.7 of the radius and runs the falloff over the outer band, so broad strokes blend into the skin without a crescent at their edge and without the pointed centre of a small sharp dab. `brush` and `brush_stroke` take the same three fields.

`brush_stroke` places dabs every `spacing × radius` along a `path`. Strength eases from `strength[0]` to `strength[1]`, and each dab's centre jitters by up to `jitter × radius` from a SplitMix64 `seed`, so a stroke repeats exactly for one seed. With `on_surface` (the default), each dab snaps to the nearest surface point, so a path can be drawn a little off the skin. A stroke builds a spatial index once (a grid of vertices, each vertex's faces and neighbours) and moves vertices between grid cells as its dabs move them, so each dab reads only the skin near it: vertices under the brush, normals from their faces only, and the nearest surface point from faces filed near the point. Each face is also filed under every cell its bounding box touches (a face spanning more than 64 cells is kept aside and offered to every query), so a point on a face always finds it in its own cell, however the face compares with the brush. The result is bit-for-bit the plain scans' result; a 168-dab lid batch on a 48k-vertex level went from 31 s to 2.4 s in a dev build. `mirror` (`x`, `y` or `z`) repeats each dab, right after it, across that axis through the origin, with the grab delta mirrored too, so a pair of eyes or nostrils is one stroke. A dab on the plane isn't repeated, but don't mirror a path that already crosses the plane: near it, both sides stroke the same skin. Snapping follows each quad's diagonal, which isn't mirrored, so the two sides can differ by a hair.

The nearest surface point isn't always the one behind the path point: a point in front of a deep eye socket is nearer the side of the nose. `project: {yaw, pitch}` lands each dab instead on the first surface seen from that view, along the line of sight through the point (mirrored dabs look from the mirrored view). A dab that sees no surface is skipped. Projected dabs cast through the stroke's index: the line of sight is sampled every half cell across the mesh's bounds, and only faces filed in each sample's cell or its 26 neighbours (plus the big faces) are tested, which finds the same hit as testing every face. One large face no longer widens every query: a 228-dab batch with a projected group on a 48k-vertex level takes 0.5 s in a release build. `probe` answers the same question for one point: `at: [right, up]` in world units from `center` (default the origin) in a view given by `yaw` and `pitch` as `render_view` takes them, and it returns the hit `point`, the face's outward `normal`, the `face`, the smallest `part` holding the face, the `distance` along the ray, and `front` (false when the ray met the back of a face).

### Sculpt levels of millions of faces

A sculpt master for a bake holds up to the `max_faces` setting (10 million faces by default). These parts keep a brush stroke at that size proportional to the vertices under the brush, and the undo step of a stroke or a select to what it changes:

- **Light undo.** A `brush_stroke` is a light edit of the document store (`genos_docstore::Editable::light`). While it runs, every vertex write goes through `Mesh::put_vertex` and every mask write through `Mesh::set_mask`, which keep the first value of each (`crates/meshkernel/src/record.rs`). The undo step is that delta. Undo and redo swap it in, bit for bit. The store keeps no copy of the document for a stroke and compares nothing.
- **Light undo under a lock or a mirror.** A stroke under a group lock, a mirrored group (`group op mirror`), a live mirror or `within` does what the whole-copy path does, in the same order, but reads only the vertices the stroke wrote (`crates/meshkernel/src/document/light.rs`): the stroke runs, a mirrored group copies each moved vertex to its partner (or refuses the stroke), the lock puts each locked vertex back and scales each soft one by its weight, and a live mirror moves the image of each moved kept vertex to its mirrored position and puts each moved seam vertex back on the plane. The live mirror keeps each kept vertex's image (the derived vertex at exactly its mirrored position) between strokes, so the derived half keeps its ids; the whole-copy path rebuilds it. A rebuild of the derived half and `multires_add` record the pairs they make; otherwise they are found by position. Each write goes through `Mesh::put_vertex`, so the delta holds both halves. The reply adds `live_mirrored` (images moved) and `live_mirror_rebuilt`.
- **The live mirror clips a stroke at the plane.** A kept vertex that a stroke moves onto the plane or across it keeps its distance from the plane and moves only along it; a seam vertex stays on the plane. The reply's `live_mirror_clipped` counts them (`onto_plane`, `across`, `off_plane`). The whole-copy path (any other edit under a live mirror) instead welds a kept vertex that reaches the plane, splits a seam vertex that leaves it, and deletes the faces that cross it, so a stroke along the middle of a body would change the faces of the sculpt level. Before the clip, 2 of 40 seeded `genos-mesh-scale` strokes on the kept side of the soldier did that (levels 1, 0.8 million faces); each one kept a whole copy, and at 5 million faces (3.4 GiB each) the 16 GiB cap stopped the run before the 25th stroke. Only a moved kept vertex with no image (two vertices share its mirrored position, and the pairs were found by position) still makes the stroke keep the whole document and rebuild the derived half (`live_mirror_rebuilt: true`, `live_mirror_no_image`).
- `tests/sculpt_undo.rs` checks a group lock with a soft border, `within`, a mirrored group and a live mirror on a 98k-face level: each stroke against the whole-copy path on a copy of the document (by id; for the live mirror, by position, since the whole-copy path gives new ids), each step a delta in the saved history, and undo and redo bit for bit. It also checks the clip, the whole-document case, and selects. A mirrored group's partners are still found over every vertex, once per stroke (`mirror_partners`).
- **A sculpt level under a live mirror.** `multires_add` with a live mirror on (and no group lock) subdivides both halves, then moves each derived vertex to the exact mirrored position of its kept partner (within the weld distance), so the ids stay and the level's rest positions cover every vertex. The reply says `live_mirror: snapped`. When the halves do not match one to one, it rebuilds the derived half (`rebuilt`). Before, the lock refused `multires_add` under a live mirror.
- **Light selects.** `select`, `select_mode`, `selection_save` and `selection_load` keep the selection (or the saved selection) they changed, not a copy of the level.
- **A trusted brush index.** The index (`crates/meshkernel/src/sculpt_index.rs`) is kept between strokes. Before, each stroke fingerprinted every vertex and face to check that the mesh was what the last stroke left. Now a stroke the store records leaves a token on the mesh, and the store's `settle` clears it after any other edit that changes a vertex or a face, so a matching token is the check. A new or switched sculpt level builds the index before the first stroke, with a cell of 8 short edges (the tenth percentile). The index keeps every position in a hash map and every face's corners in one array, so a dab reads nothing from the mesh's ordered maps. A face is refiled only when a corner leaves its cell. The nearest-surface query walks rings of cells outward and stops when the next ring is farther than the best face found. After 8 rings it walks the coarse cells instead (8 cells a side, counted as faces are filed), nearest first, and their cells, skipping any cell farther than the best face; a dab off a thin limb then reads only the index. A face wider than 512 cells is filed under its coarse cells, and only a face wider than 512 coarse cells goes to every query. Before, a far dab walked up to 2.2 million cells and then built a triangle BVH of the whole level (about 1.6 GiB and 3 to 6 s at 5 million faces), and more than 4096 wide faces (a coarse master beside a dense sphere) sent every query to it. The BVH is now built only when more than 4096 faces are wider than 512 coarse cells.
- **A streamed save.** A `.gmesh` save writes through a 1 MiB buffer to `<path>.part`, then renames it over the path (`binary::write_mesh`). It holds no copy of the file. The saved history keeps a stroke's undo step as `{"delta": text}`, not as a copy of the document.

`genos-mesh-scale` (`debug/mesh-kernel`) measures this. On the soldier master with a sphere added to reach 5,001,664 faces (levels 2, 200 strokes of radius 0.03, 50 undos, a save):

| | Before | After |
|---|---|---|
| `multires_add` | 33.3 s, 5.84 GiB peak | 38 s, 6.48 GiB peak (the brush index is built here) |
| One stroke | 8.0 s, then 4.2 s; +3.4 GiB each | mean 0.065 s, p95 0.31 s, max 0.45 s; +0 GiB |
| 200 strokes | killed by the 16 GiB cap at stroke 3 | 13 s |
| 50 undos | not reached | 0.6 s, exact bit for bit |
| Save | not reached (3.3M: 1.9 s, 11 GB peak) | 1.5 s, 736 MB, no rise in peak |
| Peak | over 16 GiB | 6.48 GiB |

The select and live-mirror phases (`genos-mesh-scale --gate`, same master, 2026-12-08). Before is the kernel of PR #540 with the same benchmark:

| | Before | After |
|---|---|---|
| `select` by sphere (21 commands, 5.0M faces) | 10.9 s each, 9.80 GiB peak (a whole copy and a whole compare each) | 3.2 s each, 6.48 GiB peak, no copy |
| Live mirror on a 5M-face level | `group op live_mirror` at 5M: 23 s, 9.78 GiB peak, its copy kept in the undo history | on the low mesh before `multires_add`: 1.2 s; `multires_add` under the mirror 45 s, 6.48 GiB peak (refused before) |
| One mirrored stroke | the first one passed the 16 GiB cap (two whole copies and a 5M-face rebuild) | mean 0.088 s, p95 0.30 s, max 0.49 s; +0 GiB |
| 200 mirrored strokes | not reached | 17.6 s, none rebuilt the derived half, peak 6.62 GiB |
| 50 mirrored undos | not reached | 1.0 s, exact bit for bit |

The sphere that grows the level sits on the plane x = 0, so the mirror keeps it whole (4.9 million faces under the mirror). On the soldier, `multires_add` reports `rebuilt`: its low mesh has duplicate vertices, so the halves do not match one to one. A select still walks every vertex and face once (about 3 s at 5 million faces); only its undo step is light.

The soldier master was removed with the first soldier (8 Dec 2026). The check now runs on the test mannequin: `--master assets/test/meshes/test_mannequin.json --subdivide 1 --levels 2 --target-faces 5000000 --gate` (`--subdivide` is new: Catmull-Clark levels on the master before the sculpt level). The sphere that `grow` adds now has its poles along x and square quads: with a pole on the mirror plane and about 1,000 rings of 256 segments, the pole-fan vertices came closer than the weld distance and the mirror's rebuild left three faces on one edge (`multires_add` refused). Measured the same day, 5,004,704 faces (low 313,184), peak 6.41 GiB:

| | Mannequin |
|---|---|
| `multires_add` | 24.0 s, 3.99 GiB peak |
| One stroke | mean 0.135 s (CPU 0.097 s), p95 0.22 s, mean 9,580 vertices moved |
| 50 undos | 0.49 s, exact bit for bit |
| `select` (21) | mean 1.93 s |
| Mirrored stroke | mean 0.073 s, p95 0.093 s, none rebuilt the derived half |
| 50 mirrored undos | 0.69 s, exact bit for bit |

Without the far-query fix below, `--gate` failed on one stroke per phase (5.6 s plain, 3.2 s mirrored): the first dab far off a thin limb built the whole-level triangle BVH (about 1.6 GiB). The fix answers those queries from the brush index, and the gate passes.

Far nearest-surface queries from the grid (8 Dec 2026, `genos-mesh-scale --gate --levels 2 --target-faces 5000000`, 200 strokes and 200 mirrored strokes of radius 0.03). Before, the first dab far off the surface (or every query, with more than 4096 wide faces) built the triangle BVH:

| | Before | After |
|---|---|---|
| Test mannequin (`--subdivide 1`, 5,004,704 faces) | one stroke 5.6 s, one mirrored 3.2 s; peak 6.41 GiB; gate fails | strokes max 0.144 s (mean 0.070), mirrored max 0.308 s (mean 0.084); peak 4.53 GiB; gate passes |
| Sphere master (no `--master`, 5,019,712 faces) | first stroke 2.7 s and first mirrored 2.7 s (7,200 wide faces); peak 6.20 GiB; gate fails | strokes max 0.114 s (mean 0.046), mirrored max 0.104 s (mean 0.049); peak 3.91 GiB; gate passes |
| Soldier master (removed art, from history) | one mirrored stroke 5.4 s; peak 7.99 GiB | mirrored max 0.71 s; peak 6.64 GiB |

The soldier's slowest strokes now are dense regions (about 400,000 vertex-dabs, 0.5 to 0.7 s on a loaded machine, as before the change), not the BVH. `multires_add` is unchanged (21.8 s and 18.1 s). The mannequin and sphere runs used the benchmark of PR #545 (`--subdivide`, a mesh document master, the sphere with its poles along x).

A stroke costs about 1 µs per vertex per dab. Its time follows the brush's footprint: the same 200 strokes take the same time at 3.3 million faces (mean 0.069 s, max 0.48 s, peak 4.96 GiB) as at 5 million. A dab over more than 16,384 vertices or faces works out its face normals and its vertex steps on up to 8 threads; each result is the same as on one thread. A dab in the densest regions (the face, the hands) at radius 0.03 moves about 25,000 vertices, so those strokes are the slowest.

Every other edit still keeps a whole copy of the document for its undo step (about 3.4 GiB at 5 million faces): a stroke with `refine`, a live-mirrored stroke that crosses the plane, the other selection commands (`select_skin`, `select_outline`, `select_outline_loop`, `select_loop_profile`, `select_smooth_curve`, `region_set`), every edit of the selected vertices (`select_move`, `select_smooth` and the rest), every topology edit, `group` edits (`set`, `lock`, `mirror`, `live_mirror`, `apply`), `multires_add` and `multires_level`. Turn the live mirror on before `multires_add`: on a sculpt level of 5 million faces `group op live_mirror` is a whole-copy edit, and the copy stays in the undo history. `lock` and `only` mask every vertex for the stroke.

## Check a saved character

The check uses the linked mesh kernel. Pass `--mesh-do PATH` to use another build.
Run the form check at the repository root.

```sh
cargo run -q -p genos-character --bin check-form -- assets/source/soldier/body_cage.gmesh \
  --surface body --separate eyeball_l --separate eyeball_r --references
cargo test -p genos-character --test check_form
```

The first command exposes 60 folds and 842 slivers on the December 2026
body. Generic `evaluate` passed on the same input. The second command
tests separate shells, an excessive gap, empty contact and absent views
using temporary native meshes.

- Give a native document path. `--mesh-do PATH` overrides `target/release/examples/mesh_do`.
- Repeat `--surface NAME` for each continuous surface. Each invocation
  of `evaluate` checks the whole model and the named subtree. A named
  face without UVs fails even during a clay study.
- With one surface, repeat `--separate NAME` for intentionally separate
  children. Keep clothing outside the skin subtree.
- Add `--references` to require consistent front and side views with
  source and licence fields. Inspect the masks separately.
- Repeat `--contact PART,...:UNDER,...` for each mount at rest. Supply
  `--max-gap-mm N`. The check rejects unsampled mounts, penetration
  and any sampled gap above N. It does not measure every triangle
  intersection or moving attachments.

The command prints the document hash prefix and verdict. Exit 0 means
the requested checks passed. Exit 1 means a failed check, 2 an argument
error and 3 a tool or input error. The command writes no files.

## Rebuild Dunlin

From the root, run `cargo build --release -p genos-meshkernel --example mesh_do`,
then `cargo build --release -p genos-tools --bin dunlin`. Run
`target/release/dunlin` (`--help` or `-h` lists the options). This offline
example writes a native character with 13 slots, sibling maps, a skeleton
and four clips. The editor previews the outfits through Slots and plays
the embedded motion through Clips. The GLB contains the default outfit,
skin and animations. The builder checks the UVs across all alternatives, reads
the GLB back to check dimensions, triangle count and repeated texel
interiors, then opens the saved native document with Genos.

- `--out DIR` replaces files in the given folder, default
  `genos-debug/dunlin`. The installed path `assets/characters/dunlin`
  preserves the key from the existing manifest.
- `--mesh-do PATH` selects the native tool, default `target/release/examples/mesh_do`.
- `--size 2048` or `--size 4096` sets the square texture size. The default is 4096.
- `--clay` writes only `dunlin_clay.gmesh` without UVs in a scratch folder.

See [the build inputs](../../assets/source/dunlin/CREDITS.md) and
[the measured limits](../plans/dunlin-review.md).

## Shaded renders

`render_view` draws the mesh on the CPU with an orthographic camera: `yaw` 0 looks at the front from +Z and 90 from +X; `pitch` tilts it. With `clip` (and `time` in seconds, looping) it draws that clip's frame; the document stays at rest. With `part` (a part name or list of names) and/or `hide_slots` (a list of slot names) it isolates the bare body or a layer without mutating the document. With `worn: true` it does not draw the faces the equipped options hide (`Mesh::hidden_faces`); a slot in `hide_slots` equips nothing, so its hides do not apply. This is the picture the viewer and a game draw. It frames the whole mesh, or the selection, or a `center` and `extent` (half the image height in world units) for a close-up of a face, a hand or a boot. Shading is grey clay with smooth vertex normals, a key light from the camera's upper left, a fill from the right and ambient light, so sockets, creases and bulges read. With `normals`, the PNG shows world-space normals as colour. With `hard_edges` (degrees, 0 to 180) it draws a copy split where faces turn more than that angle, so a hard-surface corner shades crisp and a curve stays smooth; the document is not changed. With `bones` (true, or a list of bone names) it draws the bones over the picture through the skin, posed by the clip when one is given: a line from each head to its tail and a dot at each head, `_l` bones blue, `_r` red, the rest yellow, at half strength where the skin is in front; a name that is not a bone is refused. With `limits` (a list of bone names, or `"all"`) it draws each bone's joint limit from the skeleton (`skeleton`, a path, or the skeleton the document links): the swing range and spokes in cyan, the twist arc in magenta, the current twist in orange, and the bone direction in white, red when the pose is past the limit (see [animation.md](animation.md), Joint limits: debug draw and editing); the reply adds `limit_pixels` and each bone's `excess` and `past`. The reply gives the framing it used, the number of bones drawn, the covered pixels, and the pixels that hit a face turned away from the camera (a sign of flipped faces). It is 768 px by default, for critique.

## Interior detail against a reference

A silhouette can't see eye sockets, a nose bridge or lips. `reference_detail` renders the mesh under a headlight in the same height-normalised frame as `reference_score`, and compares it with the reference image's brightness inside both silhouettes, eroded two pixels so the outline doesn't count. It reports `luma_ncc` (do the surfaces face the same way), `gradient_ncc` (are the creases and edges in the same places, by Sobel magnitude), and `detail_ratio` (the mesh's mean gradient over the reference's; below 1 the mesh is smoother), overall and per band. The PNG shows the reference, the mesh, and where the gradients differ: green is an edge the mesh lacks, red is an edge the reference doesn't have.

In a front view the reply also lists face landmarks: the heights of the eyes, the nose base, the mouth and the chin, found the same way in both images. The eyes are the row where the sides of the face are darkest against a bright nose bridge. The nose base, mouth and chin are dark rows down the middle below the eyes, because their undersides face away from the headlight. The mesh's landmarks are the features nearest the reference's, so a faint mesh mouth is still matched to the reference's mouth. Each carries a strength; under about 0.03 it is a guess. `delta` is the mesh's height minus the reference's in figure heights, and `delta_world` is the same in world units. Check these before carving, and move a whole feature on the low level when it sits at the wrong height.


## Saving a document

Documents live in the server's memory, so a restart loses them. `save` with a `path` writes the whole document as JSON (`format: genos-mesh-document`, `version: 1`): the model with its UVs, objects, bones and weights, seams, parts, the selection, clothing slots, reference silhouettes with their source and licence, and a multires level with the other level and its rest positions. `load` with a `path` replaces the open document with a saved one, as one undoable edit. The journal isn't saved, so after a load, undo stops at the load. Open an empty native document first (`native: {}`), then `load`. A document saves to one file named after it (`soldier` to `soldier.json`); another name is refused, because a second copy of an asset could not be told from the real one. A version is a checkpoint inside the file.

## Surface quality (opt-in)

`surface_quality` measures how clean a surface is, for the caller to judge; it is a tool, not a rule, and nothing runs it by default (it is not part of `evaluate`). A crease is a fault on skin and the point of a panel line, so the caller picks what to measure and what counts.

- **Relief.** The surface is compared with a copy of itself low-passed at `scale` (world units, default 4% of the mesh's bounding-box diagonal): Taubin smoothing for about `(scale / edge)²` passes keeps forms broader than the scale and removes lumps up to it. Each vertex's residual height along the copy's normal, less the residual's own slow trend, becomes a slope in degrees, `atan(|r| / (scale / 2))`. `filter: laplacian` uses plain smoothing instead, which also removes slow ripples that Taubin's pass band keeps, at the cost of flagging strongly curved forms; scope it to broad skin.
- **Faults.** Vertices rougher than `rough_degrees` join into runs: long and thin is a `ridge` (a stroke's edge), long and bowed a `crescent` (the rim of a broad dab), short a `bump`. Each fault has its centre, part, size, peak and a severity.
- **Profiles.** `organic` (rough 3°, p95 1.5°, no ridges or crescents, 2 bumps), `stylised` (6°, 3°, 4 ridges, 1 crescent, 6 bumps) and `hard_surface` (10°, long runs allowed: creases and panel lines are meant). Any threshold can be given instead.
- **Scope.** `part` measures one part, `exclude` leaves parts out, `skip_masked` leaves out masked vertices, so deliberate creases, wrinkles and features being rebuilt are not counted.
- **Heat map.** `png` (with `yaw`, `pitch`, optional `center` and `extent`, `size`) paints relief over the clay render, clay through yellow to red at three times `rough_degrees`.

On the head proof, with the face masked out, the stroked head (r5-2) fails the organic profile and the cleaned head passes (p95 0.12°, no faults).

## Editing the base level under a sculpt

The low level is the structure: block out and fix proportions there with mesh ops, and the sculpt follows. A topology edit on the low level (a new part such as an eyeball or a lid shell, an extrude, a loop cut) no longer blocks the way back up. `multires_level high` rebuilds the sculpt level by subdividing the new low mesh and reprojects the detail: plain subdivision puts every vertex of an unchanged region exactly where it was, so each new vertex whose rest position matches an old one, bit for bit, takes its sculpted offset. New faces, and the ring of faces next to an edit, start unsculpted. The high level's mask is not carried over.

## Feature starters

`add_feature` adds a low-poly starter for a facial feature as its own named part: `eyeball` (poles on the view axis, so the loops ring the cornea), `lid_shell` (the front half of a slightly larger sphere with an almond opening; its loops run round the lid margins), `nostril` and `ear` (flattened blocks with rim loops). They are starting points for the block-out: shape them with mesh ops on the base level, check silhouette and proportions, and only then add multires and sculpt, with the parts locked or masked as needed.

## Stroke height

A stroke's `strength` is per dab, and dabs overlap: at the default spacing (a quarter of the radius) a smooth tip stacks about 3.5 dabs' worth on the centre line, and halving the spacing doubles it. `height` (draw and inflate) asks for the result instead: the centre line rises by that world distance at any spacing, the per-dab strength being height divided by the tip's build-up (`multires::build_up`: the sum of the tip's weights at 0, ±step, ±2·step...). Parallel strokes further apart than about 0.7 of the radius leave a valley between them; on the h2 head, rows 1.5 radii apart left ±0.0007 ripples on a 0.015 period, the horizontal banding seen in its renders.

## Smoothing to a scale

Per-step Taubin smoothing (λ 0.5, μ from it) has a fixed pass band of 0.1: any wave whose per-step pull is under it survives, and on a quad grid that is any wave longer than about nine edges. The h2 head's bands were ten to twenty edges long, so a hundred Taubin passes left them as they were (a unit-sphere test with bands 0.15 apart keeps over 80% of the ripple). `select_smooth` with `scale` takes a wavelength in world units instead of factor and repeat. It runs Laplacian steps until a wave that long is cut to a twentieth. With `mode: taubin` it then smooths what was taken away and gives it back (2S − S²): broad forms return almost whole and the bands come back at a tenth. On the test sphere the ripple drops by 82% and the radius stays within 0.0001; plain Laplacian at the same steps shrinks it by 0.0055.

## Test scratch files

Repeated runs of the old helper left 9,626 directories (2,211 MiB) on a
RAM-backed `/tmp`. Integration tests use [the shared helper](../../tests/scratch.rs)
through `common::unique_temp_dir()`. Each call creates an empty directory
under Cargo’s test output (`target/tmp` by default). Keep the thread that
created it alive until all readers finish. The thread removes its own tree
on exit, including panic unwinding. A forced kill can leave files in the
build directory. A later run skips existing roots even if a PID is reused.

Run `cargo test -p genos-meshkernel --test temp_paths` to check isolation,
nested file cleanup and panic cleanup. Both cleanup checks fail with the old
helper. Asset, cook, source, UI and editor integration tests share the same
implementation.

### Transfer template changes

Run `cargo run -p genos-character --bin NAME -- --help` for the exact options.

- `template-delta OLD NEW BODY [OUT]` matches moved points on `--part` within
  `--match` metres after `--scale` and `--offset`. `--out` overrides OUT.
- `refit-template` matches `--placed` to `--old` for a `--part` on the
  requested `--side`. It inverts `--at`, `--axis`, `--degrees`, `--scale`
  and `--mirror-x`, then transfers the change to `--new` with optional
  `--extra-scale`. Use `--applied` for an intermediate version or
  `--absolute PART --body FILE` to replace local edits. `--out` sets the
  prefix of numbered command lists.
- `ring-profile DOC` groups vertices of `--part` on one `--side` along
  `--start` to `--end` using `--ring` metres or `--chunk` consecutive IDs.
  `--max-t` limits distance. `--front` orients the local frame.
  `--profile` supplies rows of distance, side and front scales, then side
  and front offsets. `--out` names the output command list.


## Shared edge pixels

In native `render_view`, two triangles can cover the same pixel center on a shared edge. The rasterizer interpolates depth along that edge in a fixed endpoint order. A front face wins an exact depth tie against a back face. A closer back face still counts. Run `cargo test -p genos-meshkernel --test shade` to check silhouette pixels and reversed faces.

## Grid caps, relief and selective smoothing

- `loft` and `lathe` accept `caps: "grid"` for even rings with at least four vertices. A lathe must have an open profile with all radii positive. The cap shares the rim. It uses a Coons patch with eight relaxation passes and chooses the diagonal with the larger minimum fan angle per quad. Each end adds `a × (segments / 2 − a)` faces where `a = floor(segments / 4)`. Both grids count toward the face limit. Omit `caps` for the previous cap layout.
- `select_inset` accepts a signed `relief` in mesh units. Zero keeps the inset on the surface. For a recess use a negative value. The offset follows normals computed from the inset faces alone. A nonzero offset requires a normal at every selected vertex. A rim whose inner edge collapses or turns 90° or more relative to the outer edge is refused. Other self-intersections remain possible.
- `subdivide` accepts a nonempty array of part names in `parts`. Descendants are included. Faces spanning the boundary are refused. Untouched faces still count toward `max_faces`. The optional `crease_angle` applies in scope. Explicit crease edges must belong to that scope. `select_subdivide` still splits faces on the old surface.
- Run `cargo test -p genos-meshkernel --test grid_caps --test papercuts --test subdivide_scope` to check these behaviours. See the [V4 comparison](../plans/on-mars-3d-revolver-v4.md).

### Cylindrical panels

For an outward-facing region on a circular cylinder, add `"cylinder":{"axis":[0,0,1],"origin":[0,0,0]}` to `select_inset` with `region: true`. Give a nonzero axis and a point on it (default origin zero). Use mesh coordinates. The command infers one radius for the selection with a relative tolerance of 1e-6. Each corner uses the shortest signed arcs to its neighbours and the height along the axis. The miter offsets each boundary line by `thickness` in this unrolled plane. The panel then moves by signed `relief` along the new radial directions. This controls the cage before subdivision.

Use disjoint simple outlines. Exclude cap faces, tapers, reversed faces and half-turn edges. For rounded corners use `round_outline` from 0 to 8 (default 0). Each pass moves each boundary vertex one quarter of the way towards each neighbour in the local arc and height plane before computing miters. The outer loop stays on the original cylinder and the connected sides follow it. This also shrinks the outline. Supply support rows on the patch because the operation adds no corner vertices. Check tight corners and self-intersections after the edit. Run `cargo test -p genos-meshkernel --test papercuts cylindrical_rim` for the quarter-turn width, depth, invalid input, rollback and undo cases.

For straight or rounded panels on a cylinder parallel to a coordinate axis, check the remaining width after smoothing with this probe from the engine checkout.

```sh
python tools/mesh/rim_width.py v5.json --smooth high.json --faces 1411 1446 \
  --origin 0 .06 0 --axis z --width .003 --relief -.0024 --tolerance .0004
```

Give the cage JSON and inclusive range of consecutive rim quad IDs in `--faces`. The probe pairs the first and fourth corners of each quad. It projects their separation perpendicular to the original edge in cylindrical coordinates. It reports the range and largest deviation from `--width` and signed `--relief` in mesh units. It exits nonzero if either exceeds `--tolerance`. Use `--axis x|y|z` and a point on that line in `--origin` (default zero). Omit `--smooth` to check the cage or supply a subdivided document with the original vertex IDs. The result samples retained corners. It cannot measure the whole continuous bevel or the width of a reflection.

The probe accepts oblique rim edges. On closed loops it also prints the largest turn in degrees between consecutive edges at the retained outer vertices. Optional `--max-turn DEGREES` (0 to 180) requires closed loops and fails above the limit. The V5 cage passed its width check but failed a 65° limit with 90° corners. The V6 cage passed at 54.77°. Run `cargo test -p genos-meshkernel --test papercuts panel` to exercise rounding, the angular seam, selection rollback and undo.

### Paired tangent normal study

Use Blender 5 in background mode from the engine checkout. This is an offline comparison tool with a fixed studio camera for a centred, roughly half-metre prop. It starts an empty scene. Use a fresh output directory for each run.

```sh
blender -b --python-exit-code 1 -P tools/mesh/bake_pairs.py -- \
  --low v5.json --high high.json --out genos-debug/pairs \
  --size 2048 --cage 0.006 --samples 8
```

Supply two native mesh JSON files with matching unique part names and disjoint part ownership. Each low part receives normals from its own high source. The command freezes triangulation, splits at 40°, unwraps the low mesh, checks sharp seams and counts strictly interior UV texel centres. Shared sharp UV edges or multiply covered centres fail the study. Subpixel overlap and ray misses can still escape this check.

The example shows the defaults. `--size` is the square atlas width (minimum 256), `--cage` sets the positive projection distance in metres on each side and `--samples` sets the positive Cycles sample count per review pixel. `--out` receives `normal.png` (non-colour tangent +Y), packed `low.blend`, and matching `high.png`, `low.png` and `baked.png`. The log compares each low render to the high on common opaque pixels in 8-bit RGB. Use the saved low mesh with its UVs, triangle order and shading normals. The native JSON keeps its editable quads. See the [V5 comparison](../plans/on-mars-3d-revolver-v5.md).

### Native paired bake and viewer check

Use Python 3 with Pillow and a current `genos-mesh-build` binary. Run from the engine checkout. Give native JSON files with the same nonempty, unique part names. Every vertex belongs to one part and every face stays inside that part. The tool separates high and low pairs along X before invoking `genos-mesh-build --mode cage`, then restores the original cage vertices on the baked mesh. This isolates normals and AO. Position-dependent recipes see the shifted coordinates. Apply location-sensitive finishes on the restored mesh.

```sh
python tools/mesh/bake_native_pairs.py --low v6.json --high high.json \
  --material '*=blued_steel' --material grip=polymer_tan --out genos-debug/pairs6
```

- `--low` and `--high` are required. `--out` must be empty or new (default `genos-debug/native-pairs`). `--tool` selects the binary (default `target/debug/genos-mesh-build`). `--materials` selects the recipe directory (default `assets/materials`). Repeat `--material PART=RECIPE` to replace a material on both meshes. An explicit name overrides the quoted wildcard. Without an override the mesh retains its assignments.
- `--size` sets the square atlas width (default 1,024). `--distance` sets the projection reach (0.006 mesh units). `--ao-radius` sets the range for eight AO samples (0.02 mesh units). Use `--joined` only to diagnose cross-part transfer or inter-part AO. It disables separation.
- Inspect `coverage.json` and `lit/prop_miss.png`. The tool checks sampled and missed texel counts against the miss map. The native baker includes closest-point fallback in its hit count. `--max-misses` sets the allowed number of misses (default zero). If the count exceeds the limit, the command leaves diagnostics and exits with an error. Coverage alone cannot prove correct shading.
- The `source` folder holds the bake inputs. Load `lit/prop.json` with its sibling maps, then `flat/prop.json` at the same viewer pose. Save a capture in each folder. The control keeps all files starting with `prop` identical except for a neutral tangent map. Keep the output name `prop.json` and its matching map prefixes together.

```sh
python tools/mesh/check_normal_views.py genos-debug/pairs6 editor.png close/editor.png \
  --crop 0 40 1060 585 --threshold 5 --minimum 500
```

Give the root and one or more relative capture paths. The checker rejects unequal inputs, an altered control, mismatched sizes and too little change in any view. Use `--crop LEFT TOP RIGHT BOTTOM` to omit UI (right and bottom exclusive, default full frame). `--threshold` ignores differences up to that value in all three channels (default 5, range 0–254). `--minimum` sets the minimum changed pixels in each view (default 1). Choose a limit with a stationary camera and stable lighting. Check the same captures against themselves first. A zero difference must fail. See the [V6 comparison](../plans/on-mars-3d-revolver-v6.md).

## Measure a registered facial profile

Use `tools/mesh/profile-error.sh DOCUMENT REFERENCE [--view side|front] [--part NAME]... [--limit MM]`
with Bash, jq, awk and GNU date. Run `--help` for usage. The native JSON
document uses metres. The reference maps absolute Y heights in millimetres
to the frontmost expected Z in millimetres. For each height the tool
interpolates all crossing polygon edges and takes the greatest Z. Repeating
`--part` keeps complete faces within the union of the named parts.
Without this option it includes every face, including equipment.

With `--view front`, supply both X coordinates at each height, for example
`{"1684":[-75,72.6]}`. The report gives errors in the same order, minimum
X then maximum X. Both borders contribute equally to the mean. Two positive
errors indicate a shift towards +X. A negative first error and positive
second error indicate excess width. Use `--view side` for the default Z check.
Keep camera scale and origin fixed between subjects' revisions. Exclude
ears, hair and clothing from the selected geometry when measuring the
face. Omit rows where the neck extends past the jaw or a hidden boundary
cannot be estimated reliably. Report uncertainty on estimated rows.

The JSON report gives modification times, signed errors (actual minus target)
and the mean absolute error. A mean above the optional limit returns 1.
Unknown parts, missing rows or empty targets return 2. Run
`tools/mesh/test-profile-error.sh` to check interpolation, filtering,
thresholds and missing samples. The [H1 study](../plans/on-mars-3d-humanoid-h1.md)
gives a registered example. This test measures a cage outline only. It cannot
judge identity, internal feature placement, intersections or movement.

## Compare registered portrait landmarks

Save two successful `portrait-depth --json` runs with the same registration.
Use Bash, jq and GNU date to compare those files.

```sh
tools/mesh/compare-portrait.sh BEFORE AFTER [--before-part NAME=PART]... [--after-part NAME=PART]...
```

Run `--help` for usage. Each front or rear ray must hit `face` by default.
Set a different expected part per landmark and file, for example
`--before-part 'eye centre=eye_l'`. The probe records only the main hit
part. Inspect the side view separately for obstructions. The tool matches
rows by name and rejects changed targets, missing hits, duplicate names
and unexpected parts with exit 2. A successful comparison returns 0,
including when a measurement gets worse.

The JSON includes file modification times in nanoseconds. Read `paired`
separately from `outline`, `rear` and `estimate`. Each `depth_mm` and
available `side_mm` gives signed errors before and after and the reduction
in absolute error. Negative improvement means a regression. For example,
a mouth corner moving from 3.28 to 3.92 mm forward loses 0.64 mm even
if the chin outline improves. Run `tools/mesh/test-compare-portrait.sh`
to check sign changes, filtering and invalid inputs.

## Check exposed eyes and recessed openings

Run `cargo build --release -p genos-meshkernel --example mesh_do` first.
The Bash helper uses jq, GNU stat and one native probe batch.

```sh
tools/mesh/aperture.sh DOCUMENT FIXTURE [--mesh-do PATH]
```

`DOCUMENT` is a native head in metres. The default executable is
`target/release/examples/mesh_do`. Run `--help` for usage. Supply a nonempty
JSON array in `FIXTURE`. Each unique name marks a ray through `at` in XYZ
millimetres. Optional yaw and pitch use degrees as in `render_view`.
Both default to zero. Negative pitch looks from below.

```json
[
  {"name":"eye_l","part":"eye_l","at":[31.5,1684,110]},
  {"name":"rim_l","part":"face","at":[15,1644,138],"pitch":-30},
  {"name":"hole_l","part":"face","at":[10,1644,138],"pitch":-30,"rim":"rim_l","min_mm":3,"max_mm":12}
]
```

These example rays fail on `assets/built/dunlin-b2/head.json`. The eye ray
hits skin and the signed recess is −2.22 mm. Register both sides for each
head. Expect a globe at the centre and lid skin above and below the aperture.
For a recess, give a plain rim sample at matching angles and a positive
`min_mm`. Set `max_mm` to reject a distant hit through a hole.
The recess is rim depth minus inner depth projected onto the camera axis.
The native probe starts each ray at a different distance.

Input timestamps go to stderr. JSON gives first hits, face IDs, actual
parts, front orientation, millimetre positions, depths and pass flags.
Exit 0 means all specified samples passed. Exit 1 means a miss, back face,
wrong part or failed depth bound. Input or execution errors exit 2.
Run `tools/mesh/test-aperture.sh` for an angled two-plate check. Inspect
the geometry between rays separately for collisions and continuity.

### Measure the visible eye opening

Use the same native probe build as above. Run one batch per eye on the
uncovered head facing +Z. Register the pupil centre in model millimetres.

```sh
tools/mesh/eye-span.sh DOCUMENT GLOBE X_MM Y_MM [--skin PART] [--step MM] [--columns MM,...] [--mesh-do PATH]
tools/mesh/eye-span.sh assets/built/dunlin-b3/head.json eye_l 31.5 1684
tools/mesh/eye-span.sh assets/built/dunlin-b4/head.json eye_l 31.5 1684 --columns -6,6
```

`DOCUMENT` uses metres. `GLOBE` names the visible eye part. The defaults
are `face` for skin, 0.25 mm for the step and `target/release/examples/mesh_do`
for the executable. Run `--help` for usage.

From the pupil, sample 80 steps in each direction along X and Y. The
first transition from front-facing globe to front-facing skin gives
each edge. JSON gives signed offsets at the midpoint of each bracket
(left −X, right +X, bottom −Y, top +Y), width and height in mm. Compare
the same row and column on the photograph. The eye corners can extend
beyond the visible globe or sit above or below that row. Each bracket
is one step wide. Inspect any gaps between samples in a close view.

Use `--columns` to compare the upper and lower lid arcs in the same probe
batch. Supply comma-separated signed X offsets from the pupil in model mm.
Reverse the signs for the other eye to compare corresponding locations.
Each entry in `columns` gives the X offset, hit part on the pupil row,
bottom and top offsets from that row, height and success flag. A column
that misses the globe on that row has null offsets and height. On B4 the
left eye measures 7.75 mm at −6, 8.75 mm at centre and 6 mm at +6.

The document timestamp goes to stderr. Exit 0 means all four edges and
all requested columns were bracketed. Exit 1 means the centre was hidden or an edge was missing,
obstructed or outside the scan. Exit 2 means input or execution error.
The B3 example measures 20.75 by 8.75 mm. The same ray at the centre
hits solid skin on B2. Run `tools/mesh/test-eye-span.sh` for regression tests.

### Check the globe against its rotation centre

```sh
tools/mesh/globe-fit.sh DOCUMENT GLOBE X_MM Y_MM Z_MM RADIUS_MM [--tolerance MM]
tools/mesh/globe-fit.sh assets/built/dunlin-b5/head.json eye_l 31.5 1683.69 98.6 12.15
```

Use a native document in metres and a part containing only the globe
surface. Supply the intended rotation centre in model millimetres and a
positive radius in mm. The optional tolerance is the largest allowed
absolute radial error in mm, default 0.01. Run `--help` for usage.

The JSON report gives the vertex count, minimum and maximum radii and
their vertex IDs, and maximum absolute error. Exit 0 means every vertex
is within tolerance. Exit 1 indicates a radial mismatch. Exit 2 indicates
invalid input or execution failure. The B5 example exits 1 with 2,050
samples and a 1.166 mm maximum error. The stretched globe could pass a
resting lid check. This probe measures vertices around a supplied pivot.
Check face interiors and lid contact separately through rotation and
blinking on the evaluated mesh. Run `tools/mesh/test-globe-fit.sh` for
regression tests.

### Measure compression and stretch in a pose

```sh
tools/mesh/edge-strain.sh REST POSED [--part NAME] [--min RATIO] [--max RATIO]
tools/mesh/edge-strain.sh open.json closed.json --part face --min 0.2 --max 2
```

Supply two native documents in metres with matching vertex IDs, face IDs
and ordered vertex loops. Array order can differ. The probe measures each
unique face perimeter edge once. Use `--part` to require both ends in a
named part with the same membership in both documents. Omit it to measure
all edges. Run `--help` for usage.

JSON gives the edge count and the minimum and maximum posed length divided
by rest length, with endpoint IDs and lengths in mm. A ratio below one
means compression. The inclusive bounds default to zero and no upper
limit. Exit 0 means all ratios fall within the supplied limits. Exit 1
means at least one misses a limit. Exit 2 means invalid input, no measured
edges, a measured rest edge of zero length or a tool error.

On the B6 closed blink, the face part yielded 91,736 edges. Edge 42582–42583
shrank to 0.112 times its rest length. Edge 48894–48986 stretched to 1.980
times its rest length. The example limits catch the compression. Choose
limits for each asset and repeat at intermediate poses. Edge length alone
cannot establish lid closure or rule out collisions. Run
`tools/mesh/test-edge-strain.sh` for regression tests.

## Measure horizontal facial sections

```sh
tools/mesh/face-section.sh DOCUMENT FIXTURE [--inner MM] [--outer MM] [--mesh-do PATH]
tools/mesh/face-section.sh assets/built/dunlin-b3/head.json assets/source/dunlin-review/sections.json
```

Run `--help` for usage. Use a native document in metres facing +Z.
The fixture uses the aperture format above, with zero yaw and pitch.
Include one sample at X = 0 and mirrored X positions for each height.
The two distances from the centre must occur on both sides. The inner
distance defaults to 15 mm and the outer to 25 mm. Both must be positive
and the inner must be smaller. The probe runs one aperture batch with
`target/release/examples/mesh_do` unless `--mesh-do` supplies another path.

The JSON `rows` array gives each `y_mm` with `negative` and `positive`
sides by X sign. Read each side from the centre out. `centre_drop_mm`
measures Z at the centre minus Z at the inner distance. `drop_mm` measures
Z at the inner distance minus Z at the outer distance. In `segments`,
each slope is the signed drop divided by the interval width. A negative
value means the surface comes forward. `steepest` has the largest absolute
slope on that entire side, including samples beyond the outer distance.

On B3 the mouth corner met its point target within 0.61 mm, yet the
positive side at Y = 1615 mm receded 15.06 mm between X = 15 and 25 mm.
Most of that drop occurs in the last 5 mm. Inspect the section and
adjacent rows for a ray that entered the mouth or hit a different fold.
The probe reports measurements without grading likeness. Exit 0 gives
a complete report, 1 indicates failed aperture checks and 2 indicates
invalid input or execution errors. Run `tools/mesh/test-face-section.sh`
for the asymmetric plate and invalid sample cases.

## Compare ear relief

Use `tools/mesh/ear-relief.sh DOCUMENT LANDMARKS [--part NAME]... [--side left|right]`.
Bash, GNU stat, jq and awk read the native JSON document in metres.
Supply a JSON object of named [Y,Z] pairs in millimetres, including
`bowl`. Register them on the profile first. The default anatomical left
looks from +X. Repeat `--part` to include complete faces from the union
of named parts. By default the tool sees all faces, including equipment.

Each ray intersects a triangle fan from the first vertex of each polygon.
The result gives the outermost lateral distance on the selected side and
its difference from the bowl in millimetres. The tool prints the input
timestamps to stderr. A missing hit, part or bowl exits 2. See `--help`
and `tools/mesh/test-ear-relief.sh` for a two-sided interpolation check.
A ray can hit the scalp when the ear is missing. Inspect the silhouette,
landmarks and hidden attachment before interpreting the measurements.

## Check a portrait against a registered baseline

Run this suite on two uncovered native heads at rest. Use the same
coordinate system and registration. The vertex IDs can differ. Build
`mesh_do` as for the aperture checks above. The regression tests use
small synthetic plates and need no portrait assets.

```sh
tools/mesh/test-portrait-regression.sh
tools/mesh/portrait-regression.sh BASELINE CANDIDATE FIXTURE [--ears LANDMARKS] [--mesh-do PATH]
tools/mesh/portrait-regression.sh assets/built/dunlin-b7/head.json \
  assets/built/dunlin-b8/head.json assets/source/dunlin-b8/portrait.json \
  --ears assets/source/dunlin-b8/ear.json
```

Use [portrait.json](../../assets/source/dunlin-b8/portrait.json) as the
fixture example. Register fresh positions for another subject.

- `apertures` and `sections` name aperture sample arrays relative to
  the fixture. Set `aperture_count` and `section_count` to the intended
  coverage. Include both globe parts and two distinct rim references.
  Use at least three mirrored rows of frontal skin samples, each with
  the centre and at least two pairs of points.
- `eyes` lists two globe parts, each with a `centre_mm` triplet and
  `radius_mm`. Use the pupil row and column through each centre.
  Set `skin`, signed `columns_mm` on both sides of zero and `step_mm`
  as for the eye span check. Each globe must meet `radius_tolerance_mm`
  in both heads.
- `max_change_mm` limits the absolute difference for each depth, recess
  and lid edge. Dunlin uses one probe step (0.2 mm). The suite compares
  all section depths, so even a uniform shift can fail. With B7 as the
  baseline, B6 failed 12 of the 92 measurements around the eyes.
- `--ears` adds the candidate's left and right ear relief checks. Each
  helix must stand above the scapha, each branch above the fossa, and
  both the tragus and antitragus above the notch and bowl. Omit this
  option to get an empty `ears` array. Inspect ray locations and the
  hidden ear attachment separately. The ordering alone cannot establish
  cartilage shape or shadow quality.
- `--mesh-do` overrides `target/release/examples/mesh_do`. Use `--help`
  for command syntax.

The JSON report gives the baseline and candidate globe fits, individual
measurements with signed changes and optional ear relief differences.
Exit 0 means all selected checks passed. Exit 1 identifies a regression
or failed baseline measurement. Exit 2 indicates invalid inputs, missing
ear samples or execution errors. Review intentional changes visually
before choosing a new baseline. Use the pose checks above for motion.

## Rebuild both ears on a portrait

Run this offline Python 3.10+ and NumPy tool before rigging or UV work.
It replaces the faces around a paired ear region, reuses its vertex slots,
appends extra vertices and softens the lateral transition into the skull.
Face IDs change. Only the static head is generated.

```sh
python tools/mesh/build-ears.py assets/built/dunlin-b7/head.json \
  assets/source/dunlin-b8/design.json --key bb08ac01ab220001 \
  --height 1.025 --lobe 1.8
tools/mesh/test-build-ears.sh
```

The first argument is a version 1 native quad document in metres with
consecutive one-based IDs, empty selection and no rig, clips, UVs or
dependent face data. Use a closed, consistently wound head. The exclusive
`--part` (default `ear_mass`) must leave one simple cut on each side of X=0
when faces touching its members are removed. Each loop needs at least 32
vertices and a multiple of four for the quad grid. B7 has 112 per side.
The old ear vertices must fit inside the new patch.

The second argument describes a symmetric pair in mm. In
[design.json](../../assets/source/dunlin-b8/design.json), `origin_mm` gives
the Y datum and Z pivot. The clockwise outline uses absolute Z (forward)
and Y relative to the datum. Each ridge point adds a width and elevation.
The strongest ridge wins where branches meet. Each depression has Z,
relative Y, two radii and depth. The shell and root proportions assume a
Dunlin-sized skull near X = ±70 mm. Refit the design for a new subject.
Run the mesh checks after changing it. A valid loop count alone cannot
guarantee a usable patch.

- Supply a fresh 16-digit lowercase hexadecimal `--key`. The tool replaces
  `head.json` in `--out` (default `genos-debug/ears`) and rejects input paths.
- `--width` and `--height` scale front-to-back and vertical extent (both 1).
  `--tilt` shears the top forward in degrees (0).
- `--projection` moves the free shell outward in mm. `--lobe` pulls the
  lower end inward in mm. Both default to 0. Neither detaches the root.

The smoke test needs the release mesh_do example and LFS assets. It checks
the B8 rebuild, changes the free shell, checks both ear parts with rays,
and tries missing cuts, invalid scale and overwriting the source.

### Fit the roll and lobe independently

The paired builder accepts these optional design entries. Both
[B9 designs](../../docs/plans/dunlin-b9.md) use the same Z and relative
Y coordinates as the outline. Lengths are in mm.

| Entry | Data and effect |
| --- | --- |
| rim | Two or more [Z, Y, positive multiplier] samples. An 8 mm Gaussian interpolates the roll width along the outline. Roll depth scales with its square root. |
| cushion | [Z, Y, Z radius, Y radius, displacement]. Moves the two sides of the lobe apart before smoothing. |
| free_lobe | Fraction from 0 to 1 that reduces cheek blending toward the tip. |
| projection_fields | List of [Z, Y, Z radius, Y radius, signed displacement]. Moves both surfaces locally, fading at the root. |
| soften | Ordered [Z, Y, radius, iterations] rows. Relaxes neighbouring vertices on the free shell for 0–100 iterations per row. |

Omitting these entries preserves B8. The test also rebuilds both B9 fits,
requires zero ear warnings at default thresholds and compares lower lobe
spans against B8. Width multipliers control the cross section during
construction. Measure the smoothed result before accepting it.

### Fit registered ear surfaces

The offline builder accepts `--fit FILE` after the design arguments. Only
this option requires SciPy. See [B10](../../docs/plans/dunlin-b10.md) for
working commands. Use an unrigged adult head in the B9 coordinate frame.
The output includes changes to the nearby scalp. Run the face and motion
checks after transferring the rig.

- `samples` points to an NPZ relative to FILE. Each key in `views` selects
  one array of rows [outward mm, relative Y mm, forward Z mm, outward
  normal, up normal, forward normal]. Normalize each normal. Register Y
  to the design datum. Project anatomical right into positive outward X.
  Use at least two distinct views of the same ear. Sampling density
  affects nearest neighbour lookup. Keep validation views separate.
- `steps` sets 1–50 iterations. `weight` in (0, 1] scales attraction.
  `preserve_outline` attenuates attraction around the perimeter when
  borrowing anatomy from another subject. Both modes protect the cheek.
  The Gaussian displacement grid covers outward X 48–112, relative Y
  −45–50 and Z −30–41 mm. The fitter rejects out-of-volume patches and
  returns an error if fewer than 10% of the patch vertices have plausible
  matches at the first iteration.
- `root_mm` in [0, 10] controls the posterior shift of the bridge and
  outward displacement of the surrounding scalp. Optional `relief` rows
  and a single optional `cushion` use the same five values as projection
  fields. Relief acts inside the roll. Cushion separates lobe surfaces.

The fitter pools the registered samples and queries positions and normals.
It reduces the influence of distant and opposing samples. A 1.7 mm Gaussian
spreads updates in space before mesh relaxation. The final angle correction
holds the adjusted scalp fixed. Inspect both sides for intersections.

`verify-ear-views.py` runs in Blender. After `--`, pass the baseline head,
candidate head and a validation NPZ. Use `-- --help` for syntax. Each named
array starts with a unit vector toward the camera followed by target points
in the same coordinates with Y relative to 1656 mm. The probe measures the
right ear after one subdivision. It reports JSON lines and raises an error
unless every view has lower mean capped distance and no additional misses.
Pass `--python-exit-code 1` to Blender. The 10 mm cap also applies to a
miss. The score tests the first visible surface along each ray. Check the
rear crease with light reaching the back of the head.

### Fit a registered face

The offline face and ear builders share position and normal correspondence,
sample validation and angle correction in `tools/mesh/portrait_surface.py`.
The face solver uses a sparse Gaussian neighbourhood on the rest surface.
It moves the face part from the forehead through the chin. It protects
the moving lid area, eyeballs, ears and back of the skull.

Run `python tools/mesh/fit-face.py DOCUMENT FIT --key KEY` with NumPy and
SciPy. See [B11](../plans/dunlin-b11.md) for working commands.

- DOCUMENT is a static version 1 native quad mesh with consecutive
  one-based vertex IDs and a disjoint face part. Supply a fresh 16-digit
  lowercase hexadecimal key. The builder replaces head.json in `--out`
  (default genos-debug/face) and rejects paths that replace inputs.
- FIT names the [configuration](../../assets/source/dunlin-b11/fit.json).
  The samples field is an NPZ path relative to FIT. Each key in views
  names one array of registered [X,Y,Z,Nx,Ny,Nz] rows in native axes,
  mm, with outward unit normals. Use at least two views. A first pass with
  fewer than 60% plausible matches fails. The face arrays use absolute
  positions. Ear samples have a different origin and orientation.
- steps (1–50) controls iteration count. lip_arc supplies the initial
  centre lift and quadratic falloff across X. corrections contains
  [absolute X, Y, X radius, Y radius, outward, up, forward] rows in mm.
  alar_support adds forward and upward offsets around the nostrils.
- `--amount` scales fitted displacement from above zero to one (default
  one), before mesh relaxation. Optional `--profile FILE` supplies the
  subject's side outline as a JSON map of Y to front Z in mm. The fitter
  measures horizontal edge crossings and applies a smoothed residual near
  the centreline after relaxation. Check angles and intersections again.
- The current masks assume Dunlin registration with eyes at X ±31.5,
  Y 1684, Z 98.05 mm and mouth around Y 1614. Register other datasets
  to this frame first. The solver does not infer depth from photographs.

Run `tools/mesh/verify-face-views.py` in Blender with `--python-exit-code 1`.
After `--`, supply baseline JSON, candidate JSON and validation NPZ.
The three, low and profile arrays hold target XYZ points in mm for
the B11 camera directions. The verifier emits one JSON line per view.
It requires at least 100 rays per region and a lower capped mean in every
region and view. Review misses separately. The same-scan test does not
assess subject identity. `tools/mesh/test-face-surface.sh` needs Blender,
the release mesh_do example and LFS assets. It exercises both fits and
checks that a baseline compared with itself fails the improvement test.

### Rebuild the B11 facial openings

Run `python tools/mesh/build-face.py DOCUMENT --key KEY` with NumPy and
SciPy. See [B12](../plans/dunlin-b12.md) for the models and tests.
DOCUMENT must be an unrigged B11 native JSON head in the registration
above. KEY is a fresh lowercase 16-digit hexadecimal document key.
The operation depends on B11 vertex IDs, face winding, the lip strip
and both 44-point nasal patches. It does not register arbitrary heads.

- `--forehead-from DOCUMENT` blends the upper forehead back to the
  subject's pre-fit surface. Supply identical topology and vertex IDs.
  Omit it for the donor study.
- `--jaw FRACTION` sets the opening from 0 at rest to 1 at six degrees.
  Each run starts with the original static head. Teeth and tongue have
  separate transforms. No rig is generated.
- `--out DIR` replaces head.json under DIR, default genos-debug/anatomy.
  The builder rejects input replacement, a second application, nonempty
  rig data and broken quad seams. It prints the input time, centre
  recession before and after, orbital displacement, opening centres,
  mouth dimensions, dental counts and total quads as JSON.

Run `tools/mesh/test-build-face.sh` with the B10–B12 LFS files, Blender,
jq and target/release/examples/mesh_do. It rebuilds the saved heads and
two additional fits. Its internal Blender check, verify-mouth.py, uses
the temporary sweep directory created by the test. It checks the first
hit through the open lips, individual part motion, edge ratios and
non-adjacent intersections on faces touching Z above 65 mm at two levels.
These checks cover a limited opening. They do not certify speech.

### Audit edge flow across assets

Run `python tools/mesh/topology-flow.py DOCUMENT` with NumPy on a
native version 1 quad JSON in metres. It writes JSON to stdout. It
reports quad share, area, density, valence, poles, open edges and turns
for the mesh and each part. A part owns only faces with all four
corners in the part. Check the unassigned and overlapping counts
before adding budget shares. Input times identify the measured files.

- `--pose DOCUMENT` compares coordinates by vertex ID. Face IDs, corner
  order and topology must match. The report adds posed turns and the
  largest and smallest posed edge lengths divided by rest length.
- Repeat `--box NAME X Y Z RX RY RZ` for local audits. Use a unique
  name, centre and positive half extents in mm. Each box selects rest
  face centres, including hidden geometry, and retains them in pose.
- `--turn-deg DEGREES` counts interior edges strictly over the limit
  from 0 through 180, default 90. `--top COUNT` keeps this many worst
  edges per metric, default three. The IDs and midpoint refer to rest.

An edge belongs to a selection if it touches a selected face. The turn
is the unsigned angle between the normals of its two incident quads,
using the crossed diagonals. Valence uses all incident edges. Interior
poles have valence other than four. The report excludes boundary
vertices from the pole count. A turn is neither a silhouette angle nor
a native junk_report warning. A crease can be intentional. Inspect the
identified edges before changing them. Use separate runs for a cage
and its subdivided master. Run `tools/mesh/test-topology-flow.sh` to
exercise a hinge, incorrect winding, mismatched poses and a B12 corner.

### Rebuild the sparse Dunlin study

Run `python tools/mesh/dunlin-cage.py` with NumPy, SciPy and the B1 and
B12 LFS heads. It writes five native JSON documents under
genos-debug/dunlin-cage. The optional `--out DIR` changes the destination.
It overwrites head.json, blink25.json, blink50.json, blink75.json and
blink.json. The builder assumes the original loft indices and nasal
loops. It produces a fixed study with 4,096 quads, no dental forms
and no native rig. See [B13](../plans/dunlin-b13.md).

Run `tools/mesh/test-dunlin-cage.sh` with jq, Blender and the release
mesh_do example. The test uses the topology audit above on both
corners and checks all five native poses. The internal Blender test
verify-dunlin-cage.py takes the generated directory after `--`. It
checks 17 samples at two subdivision levels and prints level, sample,
intersections and minimum and maximum edge length ratios. Eye rows
give level, sample, side and frontal hits on the globe.

Use `--anatomical` on both the builder and test script for [B14](../plans/dunlin-b14.md).
Choose a separate output directory. This version writes three additional
targets (smile, jaw and combined), each with 4,092 quads including globes.
The verifier walks the upper lip back through the lower lip, checks both
corner lifts and the centre gap in mm, then samples eight more steps per
expression. The combined target interpolates directly from rest.

Run `blender -b --python-exit-code 1 -P tools/mesh/compare-portraits.py -- HEAD.json`
with a native portrait in B11 coordinates and the B11 scan samples, B12, B13
and B14 installed. Use `--out DIR` after the input to redirect residuals.csv
from genos-debug/portrait-comparison. The four views get equal weight.
The table gives absolute depth error in mm capped at 12, misses scored
at that cap, and ray counts. Inspect each view before accepting the mean.

Use `--b15` on the builder and the test script for the
[B15 head](../plans/dunlin-b15.md). This selects the eight-pose layout
and supersedes `--anatomical` on the builder. Supply the original
B10 second.json and B11 scan-fit.npz via LFS. The transfer assumes the
published vertex order and a 28-edge cut on each side. It resamples
the B10 fitted ear and mirrors it. The test keeps B13 and B14 at 8,192
triangles and checks B15 at 20,000. It verifies 28 shared vertices per
root, then compares the right ear to B14 on B10 validation.npz. Each
view must improve in capped depth error without increasing misses.
The portrait comparison now includes B14 as a separate baseline.

### Fit and audit the B16 template

Run `python tools/mesh/face_template.py POSES` with the directory from
`dunlin-cage.py --b15`. Input faces, part assignments, vertex order and
coordinates must follow B15. The adapter checks the published B15 mesh
and uses its facial indices. `--rest-only` consumes only head.json.
Otherwise it reads all eight targets and adds raise.json and frown.json.
It overwrites the corresponding native files under genos-debug/dunlin-b16.
Set `--out DIR` to choose a different output directory from the input.

`--profile FILE` takes a JSON list of symmetric shape edits. Each has
three XYZ vectors in mm. The center is relative to (0,1684,0) on the
positive X half of the head. The radius sets the three positive falloff
distances. The shift moves the centre. Falloff is the square of one
minus squared normalised distance, clamped to zero outside the ellipsoid.
The X shift fades over the central 20 mm and reverses on the other side.
The same offsets apply across poses. See [planes.json](../../assets/source/dunlin-b16/planes.json).

`python tools/mesh/face_flow.py HEAD.json [POSE.json ...]` prints JSON for
closed native quad heads in Dunlin coordinates. It measures opposite
edges at regular vertices and adjacent face normals. See the
[B16 measurements](../plans/dunlin-b16.md) for masks and interpretation.
Use `compare-portraits.py -- HEAD.json --b15` in Blender to include B15
in the scan comparison and sample B15 instead of B12 for surface drift.
`tools/mesh/test-face-template.sh` runs both profiles including native
checks, the B15 comparison, expression sampling and the ear regression.

### Offline quad plane studies

`python tools/mesh/quad_planes.py MESH... [--threshold DEGREES]` reads
native all-quad JSON documents. It reports the larger normal turn
across the two possible diagonals of each quad, aggregated as p95,
count above the threshold (default 30°), maximum, worst face ID and
centre in mm. A high value indicates sensitivity to triangulation.
Use topology-flow.py for angles between adjacent faces.

`python tools/mesh/facial-planes.py [--out DIR]` writes head.json,
broad.json and long.json to genos-debug/planes by default. Use a
dedicated directory. It replaces files of those names. Requires NumPy,
SciPy, the B10 second fit and B16 native document from LFS.
`tools/mesh/test-facial-planes.sh` takes no arguments. It uses the
release mesh_do example, jq and Blender to check the [B17 cases](../plans/dunlin-b17.md).
The two Python entry points and shell test accept --help.

Add `--character` to facial-planes.py to build the [B18 variants](../plans/dunlin-b18.md)
with separate eyes and larger mouth and ear patches. Use a distinct
`--out DIR` for each study because both versions write the same names.
The native documents contain rest geometry. The Blender study adds
individual smile and frown keys. Run `tools/mesh/test-character.sh`
without arguments to regenerate the heads, compare the base ear to
B17, and verify the saved keys with Blender. Use `--help` for usage.
The test uses the same prerequisites as B17 plus the B10 validation
rays and B18 Blender file from LFS.

### Textured portrait check

`tools/mesh/test-portrait.sh` defaults to B19. Use `--help` for usage.
It checks [B19](../plans/dunlin-b19.md) using jq, the release mesh_do
example and Blender. It writes a temporary native round trip under
genos-debug and deletes it on exit. The verifier compares the saved
geometry and atlas with the Blender source. It uses
`tools/mesh/groom_uv.py` to reconstruct strip coordinates from paired
edge positions, a palette centre per strip and a vertical interval
in a square atlas. The default interval runs from 0.85 to 0.98.

Use `tools/mesh/test-portrait.sh --b20` for the [paired photo test](../plans/dunlin-b20.md).
It requires both native portraits, the packed B20 source, its maps and
the traces in assets/source/head. It replays the B20 fit from B19 and
checks the saved result within 0.01 mm per coordinate. The Python library
`tools/mesh/photo_fit.py` takes head vertices in millimetres relative to
the eye origin (world Y 1.684 m), Y up, positive Z forward, zero-based
quads and the trace directory. Its fit mutates a floating-point copy.
The calibration and corrective shapes are specific to this head pair.
The gate checks mean absolute contour errors against the same traces
used for fitting. Inspect the overlays and material views separately.

### Review a second attempt on the same portrait

Run from the checkout root with the release mesh_do example, NumPy, Pillow,
Blender and jq. The GPU capture also needs Weston, Mesa lavapipe and the
release editor. See the [fresh session results](../plans/fresh-portrait.md).

```sh
tools/mesh/test-portrait.sh --fresh
python tools/mesh/check_groom.py --part-x-mm 25 assets/built/dunlin-b20/William.gmesh assets/built/fresh-portrait/Portrait.gmesh
blender -b assets/source/dunlin-b20/William.blend --python-exit-code 1 -P tools/mesh/portrait-studio.py -- assets/source/fresh-portrait/Portrait.blend --out genos-debug/fresh-studio
python tools/mesh/portrait-viewer.py assets/built/fresh-portrait/Portrait.gmesh --out genos-debug/fresh-viewer
```

- `--fresh` checks the independent fit against B19. It uses persistent
  vertex and face IDs for UV lookup after beard deletion. It checks the
  transferred strip UVs against their original B19 widths and separately
  checks stretch on the deformed mesh.
- `check_groom.py` takes one or more native paths and a required
  `--part-x-mm` measured from the midline toward image right. It reads
  root-first Scalp strips of four pairs. Within 50 mm of centre, above
  30 mm and forward of Z 73 mm in eye-relative coordinates, it measures
  signed lateral tip travel outside a 5 mm part margin. It reports the
  count moving away from the part on each side. The dark count samples
  quad centres on the lower chin (Y −130 to −110 mm, |X| under 22 mm)
  below 65% of median cheek red in the colour atlas. These are inspection
  aids for this head family. They cannot judge arbitrary haircuts or skin.
- `portrait-studio.py` takes one packed Blender portrait in B19 coordinates.
  The backdrop, lights and camera come from the Blender file opened with
  `-b`. Use the same file for both runs. It renders four orthographic
  views to `--out` (default `genos-debug/portrait-review`). Use separate
  directories for each attempt. This assumes one static portrait per file.
- `portrait-viewer.py` takes a textured native path. Use `--editor` to
  override `target/release/genos-editor` and `--out` to override
  `genos-debug/portrait-viewer`. It checks the opened document and GPU
  renderer, waits for requested texture levels, then saves six views
  including a low angle and a 30 cm close-up. Check the printed texture
  kinds before comparing material response.

### Build a frontal portrait

From the checkout root run
`python tools/mesh/build-portrait.py front.png recipe.json --out genos-debug/attempt`.
The two positional arguments are an upright frontal photograph and a JSON
recipe. The output directory defaults to `genos-debug/portrait-build`.
Use a dedicated directory per attempt. The builder writes a packed Blender
studio, three 3072² maps, a native mesh pointing at the generated colour
map, and resolved settings. It needs Blender, NumPy, SciPy, Pillow, B19
Evan.blend, the B16 native JSON and the release mesh_do example.

Start with `{"name":"Study","pupils":[[120,160],[300,160]]}`. Replace
the example with actual image-left and image-right pixel coordinates.
Run with `--help` for defaults. The pupil line controls rotation, centre
and scale for masked luminance transfer. Set `detail` from 0 to 1.
Use three 8-bit values for each of `skin_rgb`, `hair_rgb` and `iris_rgb`.

- `nose_drop_mm`, `mouth_drop_mm`, `chin_drop_mm` are approximate vertical
  distances below the eyes to the nasal base, lip seam and chin. Respective
  B19 defaults are 44, 70 and 121 mm. The corresponding `*_depth_mm`
  fields add forward displacement. Width multipliers are `cheek_scale`,
  `jaw_scale`, `nose_scale`, `mouth_scale`. Use `lip_scale` for lip height.
  Try small changes around 1. Overlapping fields make these approximate.
- `part_x_mm` is positive toward image right. Use null for no part.
  `hairline_mm` and `sideburn_mm` are signed heights above the eyes.
  `hair_length` (0.1–2) scales scalp strips, `brow_density` (0–3) scales
  eyebrows, and `scalp_count` (0–30000) sets primary scalp strips.
  Zero strips removes the corresponding roots. The additional fine
  strips and lashes stay in Blender. Use a length around 0.2 for short hair.

This workflow uses a fixed 63 mm eye spacing and a continuous B19 cage.
It checks self-intersections before baking. Fit and review each sitter
separately. The Tilghman-specific corrections are never applied here.

The [Pinkett recipe](../../assets/source/pinkett/recipe.json) exercises
the controls added during the [front-only retry](../plans/pinkett.md).

- `temple_inset_mm` moves the outer face inward. `ear_inset_mm` adds
  inward travel toward the back. `ear_tuck` compresses the distance
  beyond 75 mm from centre by this fraction. `ear_drop_mm` and
  `crown_drop_mm` lower those regions. `forehead_scale` multiplies width.
- `bridge_depth_mm` and `tip_depth_mm` move the nose forward.
  `tip_drop_mm` lowers its base. `bridge_relax` applies 0–100 local
  depth smoothing iterations. Inspect the resulting planes in clay.
- `lip_roll` increases height around the seam. `lip_close_mm` brings
  the two lips together. `upper_lip_mm` and `lower_lip_mm` move each
  roll forward. `seam_inset_mm` and `chin_inset_mm` recess the seam
  and chin. `lip_radius_mm` sets the vertical paint radius in rest space.
  `lip_tint` multiplies skin RGB. `lower_lip_tint` adds an RGB highlight.
- `hairline_curve` gives seven heights in mm at cylindrical distances
  0, 14, 28, 40, 50, 60 and 71 from centre (100 times the absolute
  azimuth in radians). `hairline_mm` shifts the front from its 83 mm
  baseline. `hair_scatter` controls directional noise. `brow_height_mm`
  and `brow_arch_mm` set the brow base and rise.

Use `tools/mesh/test-portrait.sh --generated FILE.gmesh` to check the
saved native file against the same-named packed studio next to its atlas.
The triangle allowance is 64,640 for the head and eyes plus six per
primary ribbon. Add `--profile CSV` to report mean absolute depth error
in mm against an independent profile. Supply a header, then two columns
for Y above the pupil line and forward displacement from the contour
at Y zero. The check ignores hair. Never use the held-out trace as a
builder input. Keep the measured error separate from asset validity.

### Two-view portrait fitting

Freeze the single-view result first. For a separate two-view experiment,
promote the trace to fitting data. Report its residual as an in-sample
measurement. The B19 template builder accepts an optional checkout-relative
`--profile CSV` in the verification format above, with ascending heights
spanning zero and the 6–18 mm bridge band. It aligns against the median
bridge offset and spreads smoothed contour corrections across the face
before baking. It cannot recover hidden anatomy.

With a profile, `profile_strength` (0–1, default 1) blends the correction,
`profile_shift_mm` (default 0) adjusts local vertical registration around
the nose and `lip_seal` (0–1, default 0) brings the lip edges together.
Verification always uses the original trace. The verifier also reports
nose and mouth bands and visible globe area from frontal rays.
`lid_wrap` (0–1, default 0) moves the resting lids around the spheres.
`sclera_rgb` defaults to [197,183,172]. Set `cavity_shade` to 1 for
nostril and lip interior shading and `native_skin` to 1 for the Genos
colour_roughness.png sibling. Both default to 0. Blender's roughness.png
alone will leave the native material on its fallback.

Run from the checkout with separate output directories.

```sh
src=assets/source/pinkett
b=assets/source/dunlin-b21
d=genos-debug/b21
python tools/mesh/build-portrait.py "$src/front.png" "$b/recipe.json" --profile "$src/profile.csv" --out "$d/replay"
tools/mesh/test-portrait.sh --generated assets/built/dunlin-b21/Pinkett.gmesh --profile "$src/profile.csv"
tools/mesh/test-portrait.sh --generated assets/built/pinkett/FrontStudy.gmesh --profile "$src/profile.csv"
blender -b assets/source/dunlin-b20/William.blend --python-exit-code 1 -P tools/mesh/portrait-studio.py -- "$b/Pinkett.blend" --out "$d/studio"
python tools/mesh/portrait-viewer.py assets/built/pinkett/FrontStudy.gmesh --out "$d/original"
python tools/mesh/portrait-viewer.py assets/built/dunlin-b21/Pinkett.gmesh --out "$d/native"
python tools/mesh/check-portrait-seams.py "$d/original/close.png" "$d/native/close.png"
```

The seam check takes baseline and candidate PNG paths in that order.
Use the default 1260 × 920 Pinkett 30 cm captures. It checks cheek
colour and requires at least 20 baseline pixels above 155 in every RGB
channel per window and at least a 90% reduction in each. Camera,
lighting or subject changes require new windows and thresholds.
See the [B21 controls](../plans/dunlin-b21.md).
