# Mesh kernel

Status: the first set is built as a library (`crates/meshkernel`, `genos-meshkernel`): primitives and the operations that need no solver. It is not wired to MCP or to the open documents yet, and the linked modeler stays the one that edits a mesh an agent has open.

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
| `append` | Copies another mesh in with fresh ids. |

Every operation reports a `Change` (vertices and faces added and removed, by id), which is what a journal entry needs. An operation that fails says why and leaves the mesh as it was.

## The gate

After each operation a closed mesh is still closed and consistently wound. The tests run `genos-meshcheck`'s topology check on the result, and the signed volume says whether the faces still point out. Extruding a face of a 2 by 2 by 2 box by 1 adds exactly 4 of volume, and an inset then a 0.25 extrude adds exactly 0.25.

## Choices

- Skin weights follow a vertex to its copy (extrude, inset, mirror). Objects are not extended: a new vertex is in no named set until something puts it in one.
- The walls of an extrude and the rings of an inset carry no UVs. A mesh that has UVs reports them incomplete until they are unwrapped (the UV stage). That is the honest answer, not a bug.
- An inset is one face at a time. Two neighbours each get their own ring.
- Ids come from counters held in the `Mesh`. Loading a model starts after its highest id.

## Not yet

- Bevel, loop cut, bridge, merge by selection, and the rest of the modelling list.
- Booleans and subdivision (stage 11), UV unwrap (stage 8).
- The document wiring: the open documents (`mesh_doc_*`) hold mesh-workbench workspaces today. Native editing arrives as a document kind of its own, with the journal taking each `Change` and its inverse, so undo is per document.
