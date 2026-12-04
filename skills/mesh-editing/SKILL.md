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

## Batching and undo

- `command` takes a list of up to 1024 commands, applied as one transaction. A failure rejects the whole batch and names the failing command, so check the reply before you score.
- `mesh.doc_undo` undoes one journal entry: a whole batch. Batch one intent at a time (for example, "flare the neck base") so one undo takes back exactly that intent.
- Pass `expect_revision` when the next edit depends on what you just read.
- `save` the document to a file after each kept round. A server restart loses open documents; `mesh.doc_open` with `native: {}`, then `load`, brings it back with its references and multires levels.

## No scripts that build the model

Every edit is a live tool call that you chose after looking at the previous result. Don't write a program that emits the mesh or a long precomputed command list for a figure. Small shell helpers are allowed: a curl wrapper, a server restart, a scorer that prints one line. Replaying a recorded session is allowed too. Whatever a session learned goes into the skills and the tools, not into a script.

## End the session

Run `session-retro`.
