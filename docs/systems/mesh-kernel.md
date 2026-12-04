# Mesh kernel

Status: the first set is built as a library (`crates/meshkernel`, `genos-meshkernel`): primitives and the operations that need no solver. It is reachable over MCP as a native kind of open document (`mesh_doc_open` with `native`), beside the mesh-workbench documents, which stay the ones that edit a workspace. Native documents live in memory; there is no save to a workspace yet.

This is stage 7 of the native mesh authoring plan. A `Mesh` is the checks' `Model` (vertices, faces, UVs, objects, bones, weights, all by id) plus counters that hand out ids and never reuse one. An id an agent or a journal holds names the same vertex or face for the life of the mesh.

## What is built

| Part | What it does |
| --- | --- |
| `primitives::cuboid`, `cylinder`, `uv_sphere` | Closed meshes, wound counter-clockwise from outside. |
| `primitives::grid` | A flat open grid facing +y. |
| `delete_faces` | Removes faces and the vertices only they used. |
| `flip_faces` | Reverses winding. |
| `translate_vertices` | Moves vertices. |
| `weld` | Joins vertices within a distance into the lowest id. A face left with under three corners goes. |
| `mirror` | Adds the mirror image across an axis plane, wound to face out. Vertices on the plane are shared. |
| `extrude_faces` | Pushes a region along its normals, with a wall of quads along its boundary. Faces keep their ids. |
| `inset_faces` | Shrinks faces toward their centres with a ring of quads. |
| `loop_cut` | A new edge loop across a ring of quads, from one edge, at a position along it. Each quad becomes two; UVs are split with it. It refuses a ring that meets a triangle or an edge with more than two faces. |
| `bevel_edges` | A chamfer along chosen edges (`edges`: pairs of vertex ids; `width` across the faces), flat with one segment or rounded with `segments` (1 to 64) along a `profile` (0 up to but not including 1: 0 is the flat chamfer, 0.5 a circular arc where the two sides are as far from the corner as each other, near 1 a square corner). Each strip is cut into rows that follow a rational quadratic curve from one sector vertex to the other with the original vertex as its control point, so it leaves each face along the face; two strips that meet at a vertex share the curve. A cap over three or more strips is one flat polygon over every row's end, not a curved patch. The reply carries the topology check of the result (`failures`, `boundary_edges`, `non_manifold_edges`, `degenerate_faces`, `faces`). Each vertex the edges touch splits into one vertex per sector of faces between beveled edges; a quad joins each beveled edge's two sides and a vertex with three or more beveled edges gets a cap face. Face ids stay; strips and caps are new and carry no UVs. It refuses an edge without exactly two faces, a vertex on the surface's edge or with a single beveled edge (a bevel must continue along another), faces that fold back at a vertex, and a width of half the shortest edge it touches or more. It also refuses a result the topology check names when the mesh was clean. |
| `subdivide` | Catmull-Clark subdivision of the whole mesh, `levels` 1 to 4, with optional semi-sharp `creases` (`[vertex, vertex, sharpness]`; De Rose, Kass and Truong 1998). Old vertices keep their ids; edge and face points are new vertices; every face is replaced by quads. A crease of sharpness `s` is sharp for `s` levels (a fractional part blends the smooth and sharp rules); a boundary edge is always sharp, so an open outline holds. A vertex with two sharp edges follows the crease rule and with three or more, or only two edges, is held in place. UVs are subdivided linearly at the corners, skin weights are averaged onto the new vertices (four influences at most), seams split with their edges, and a new vertex joins an object when its parents all do. It refuses an edge with three or more faces, a crease that is not an edge or has a bad sharpness, a result over 400,000 faces, and a result the topology check names when the mesh was clean. Creases are given with the command, not stored on the mesh. The reply carries the topology check. |
| `project_uvs` | UVs by projection: `planar` along an axis, or `box` (each face along its dominant axis, turned so none is mirrored), `size` mesh units to one UV unit. Replaces the chosen faces' UVs; none chosen means all. |
| `mark_seams`, `seams` | Mark edges (`edges`: pairs of vertex ids) as seams, or clear them with `seam: false`; `seams` lists those still on a face. A seam is an edge the surface is cut along for unwrapping. They are kept with the mesh and undone with it, but are not in `project.json`. |
| `islands` | Groups of faces that meet across an edge that is not a seam (the edge of a chosen set counts as a cut). |
| `unwrap_uvs` | Flatten each island: first by least squares conformal maps (Lévy et al. 2002) with two vertices pinned, then an area pass of 30 or fewer local/global steps (as-rigid-as-possible, Liu et al. 2008) with a rigid weight of 0.4, which pulls the conformal map's blown-up areas back (a sphere's texel density ratio goes from 9.6 to 2.8). An island comes out at the size of the surface it covers (a UV unit is a mesh unit), turned to the smallest bounding box. Replies with the UV stretch (mean, p95, max) and the texel density ratio from the UV check. By default (`within` left out or `true` for the plan's limits, stretch p95 2 and density ratio 3, or `{stretch, density_ratio}`) an island over a limit is cut across its longest direction (the cut edges become seams) and unwrapped again, up to four rounds; the reply lists `cuts` and `unmet` (islands still over). A sphere with one seam gets stretch p95 2.3 and ratio 2.8, so one seam meets the ratio and not the stretch; the default cuts it into two hemispheres at p95 1.25 and ratio 1.25, and a closed mesh with no seams at all gets its first cut that way. `within: false` is the plain unwrap, with no cuts and no `cuts` or `unmet` in the reply. Islands lie on top of each other until packed. |
| `pack_uvs` | Place every island of the mapped faces in the unit square at one scale (so the density ratio between them is kept), tallest first on shelves with a `gap` (a share of the square) all round. Replies with the scale and the share of the square used. |
| `add_bone`, `set_weights`, `auto_weights` | A bone at rest (head, optional tail, optional parent). Explicit weights (1 to 4 influences, non-negative, summing to 1). Automatic weights to the 1 to 4 nearest bone segments, by one over the squared distance. |
| `set_clip`, `remove_clip`, `clips`, `sample_clip` | A named clip of euler-degree keyframes (`tracks`: `{bone, keys: [{time, rotation}]}`) on the open document, kept and undone with it, not written into the rest mesh. `duration` 0 is the last key's time. `sample_clip` (`name`, `time`, optional `loop`) skins with the same matrices as the pose check (X then Y then Z about the rest pivot) and replies with each bone's posed head and tail and each vertex's posed position. Time is held in `0..duration`, or wraps when `loop` is true. A bone with no track stays at rest. |
| `append` | Copies another mesh in with fresh ids. |

Every operation reports a `Change` (vertices and faces added and removed, by id), which is what a journal entry needs. An operation that fails says why and leaves the mesh as it was.

## The gate

After each operation a closed mesh is still closed and consistently wound. The tests run `genos-meshcheck`'s topology check on the result, and the signed volume says whether the faces still point out. Extruding a face of a 2 by 2 by 2 box by 1 adds exactly 4 of volume, and an inset then a 0.25 extrude adds exactly 0.25.

## Choices

- Skin weights follow a vertex to its copy (extrude, inset, mirror). A loop cut blends the two ends of each crossed edge at the cut. A mirror copies the weights as they are: it does not swap `_L` and `_R` bones, so a mirrored rig needs its other side's bones and weights set after. Objects are not extended: a new vertex is in no named set until something puts it in one.
- The walls of an extrude and the rings of an inset carry no UVs. A mesh that has UVs reports them incomplete until `project_uvs` (or the unwrap of the UV stage) maps them. That is the honest answer, not a bug. A projection gives a stretch of 1 on a box or a flat grid; it is not an unwrap, so it overlaps and cuts nothing on a curved mesh.
- An inset is one face at a time. Two neighbours each get their own ring.
- Ids come from counters held in the `Mesh`. Loading a model starts after its highest id.

## Open documents

`mesh_doc_open` takes `workspace` (a mesh-workbench workspace) or `native`: `{}` for an empty mesh, `{"primitive": {"kind": "cuboid", "size": [2, 2, 2]}}` (kinds `cuboid`, `cylinder`, `uv_sphere`, `grid`), or `{"import": "dir or project.json"}` to read a mesh-workbench project into a native mesh (read only; the project is not written back). One list, `mesh_docs`, shows both kinds, and a name is held by one kind only.

`mesh_doc_command` takes one command object or a list of up to 1024: `describe` (counts and the topology failures), `read` (every id and position), `add_primitive` (with a `position`), `delete_faces`, `flip_faces`, `translate_vertices`, `weld`, `mirror`, `extrude_faces`, `inset_faces`, `loop_cut`, `bevel_edges`, `subdivide`, `project_uvs`, `mark_seams`, `seams`, `islands`, `unwrap_uvs`, `pack_uvs`, `add_bone`, `set_weights`, `auto_weights`, `set_clip`, `remove_clip`, `clips`, `sample_clip` and `check`. `check` runs all of `genos-meshcheck` (topology, UV, skin, pose, budget; optional `triangle_budget` and `texture_size`) and replies with its report and its failures, and changes nothing. A list is one edit: the first refusal puts the mesh back and says which command (`command 2 (delete_faces): face 999 does not exist; nothing changed`). A list of reads changes nothing and moves no revision. The reply for a change is its `Change`: the ids added and removed, which the journal entry sits beside.

`expect_revision`, the journal (author, command names, revision before and after) and `mesh_doc_undo` work as for the other kind. Undo gives back an exact copy of the mesh as it was before the last edit, up to 64 edits deep, and it is itself journaled. It is a linear undo for the document, not the per-change inverse the plan reaches for later.

`mesh_doc_place` draws an open native mesh, or a mesh asset whose parts name open native meshes, in the scene. The reply is the scene handle, the source `mesh_doc:<name>` (the inspector's Open mesh button reads the document from `Model::document`), the triangle count and the box. The renderer draws it through the normal mesh path and uploads again when the document's revision moves. The editor can pick and select the row, and a move there moves the drawing. The placement is live only: `Scene::saved_models` leaves these rows out, so they are not written into the saved scene or a `.gsrc` source. Loading a different scene drops it; rebuilding the same scene's world puts it back while the document stays open. A mesh-workbench workspace cannot be placed.

## Not yet

- A curved corner cap (a rounded bevel's cap is flat), a bevel that ends mid-surface, a bevel by vertex or by width per edge, bridge, merge by selection, and the rest of the modelling list.
- Saving a native document to a workspace or to the source format (ADR 0044).
- An inverse per `Change`, so one named earlier edit can be undone.
- Booleans (stage 11), creases stored on the mesh (subdivision takes them with the command), subdivision of part of a mesh, and a limit-surface evaluator. In the UV stage: a smarter cut than the plane across the longest direction (it fits spheres and other round shapes; a long thin mesh with a bend is cut crudely), island rotation and hole filling in the pack, a faster solver (the conjugate gradient steps of the first conformal map grow with the island's width), and island margins in texels.
