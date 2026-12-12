# Mesh workbench

Status: built in stages. In the tree: reading and showing a workspace, the selection and the pick over the agent endpoint, the selection highlight, and the command pass-through. Also in the tree: orbit, pan and zoom, selecting with a click, and mesh-workbench linked in for edits. Objects hide, show and solo; the shade modes are `shaded`, `wireframe`, `vertex_colors`, `object_ids` and `face_ids`; the axis views; replay of a session's recorded states; and menu controls for the pick mode, the shading and which object shows. Animation poses and bones are in too. The engine's `view` modes `normal`, `depth` and `albedo` work on a mesh scene. Clips and replays play. The note is typed in the window. Not yet: the orthographic view, textures, and an objects tree in the window. The stages are listed under Plan.

The scene program shows and edits the meshes that [mesh-workbench](https://github.com/NathanChambers/mesh-workbench) makes. A person looks at a mesh in the engine, selects part of it, and tells an agent what to change. The agent reads the selection from the engine's agent endpoint and sends the edit to mesh-workbench.

## Goal

A mesh-workbench workspace opens as a scene in the editor (`genos-mesh`, `make mesh`). The editor runs the same frame loop as `genos-lighting` (the library `genos_scene_program`); it opens on the mesh scene, lists every scene, and serves MCP on port 8765. The picture follows the workspace as the agent edits it. The viewer gives the same experience as the mesh-workbench web viewer: orbit, pan and zoom, the render modes, the objects list, replay, and animation. The viewer also does what that web viewer does not: a person selects an object, faces, or vertices, and the agent can read that selection.

For a [native runtime preview](asset-loading.md#native-mesh-loading-in-the-scene-runner), pass a `.gmesh` file as `--mesh-workspace PATH`. The scene runner preloads it, spawns one instance at the origin and renders it in the scene. A directory still opens the editable workspace with live revision tracking. The argument wins over `GENOS_MESH_WORKSPACE` and the scene file.

## What mesh-workbench is

Facts from its repository at commit `c88a38fb` (21 Nov 2026). It says its command API and workspace format may change.

- Rust, MIT, crate `gpt-mesh`. Binaries `mesh-server` and `mesh-cli`. Dependencies: `serde`, `serde_json`, `png`, `ufbx`.
- A mesh is an indexed polygon mesh with stable numeric IDs: vertices, n-gon faces, objects (sets of vertex IDs), collections, UVs, textures, vertex colours, an optional rig.
- A workspace is a directory. `project.json` holds `{"version", "mesh", "revision"}` and is replaced atomically after every state-changing command. `sessions/` holds the recorded commands and state snapshots.
- The editor server is `mesh-server --workspace DIR --port N`, loopback only. `POST /command` takes one JSON command or a batch. `GET /state` returns the mesh and the revision. There is no push channel.
- It has no MCP server. Its own reference says so.
- Its web viewer is read-only. It has no picking and no selection highlight. The only selection is a vertex set the agent sets with the `select` commands.

## Intent

The engine links mesh-workbench as a library (ADR 0042) and calls its session to edit. The engine reads the workspace files to draw, so a workspace another process edits is shown too.

The engine's agent endpoint is the one place an agent works. It carries three things:

- The mesh-workbench commands, run on the linked session (`mesh_command`).
- What the person selected in the viewer: the object, the face IDs, the vertex IDs, the point under the cursor, the camera, and a typed note (`mesh_selection`). This state lives in the engine. It is not the mesh-workbench vertex selection, which the agent's own `move`, `scale` and `rotate` use and which is recorded as an undo step.
- The viewer's state: the workspace, the revision shown, the render mode, hidden objects (`mesh_view`).

Any panel is a view over those commands ([agent-driven editing](agent-driven-editing.md)).

The viewer triangulates the n-gons itself, as the web viewer does: a fan for a convex face, ear clipping for a concave one. Normals follow the web viewer's rule (`geometry.js` `buildCornerNormals`): an object with no smooth angle, or a face in `flat_faces`, is flat; with a smooth angle a corner blends the faces around its vertex that are reached across edges no sharper than that angle, weighted by their corner angles. It keeps, for every triangle, the face ID and the object ID it came from, so a pick returns mesh-workbench IDs.

## Plan

1. **Read and show.** `crates/workbench` reads `project.json` into triangles with their face, vertex and object IDs. A scene file of `kind mesh` names a workspace. The scene program draws it on a ground plane under a sun and a sky, and reloads it when `project.json` changes. `mesh_view` reports the workspace, the revision and the counts.
2. **Look.** Orbit, pan and zoom about the mesh, frame an object, the axis snaps, perspective and orthographic.
3. **Select.** A click picks an object, a face, or a vertex. The selection is highlighted. `mesh_selection` reads and sets it, with the note.
4. **Edit.** `mesh_command` runs a command on the linked mesh-workbench session and returns the reply.
5. **Render modes and the objects list.** Wireframe, shaded, vertex colours, textured, and the debug modes (normals, depth, face IDs, object IDs). Show, hide, solo.
6. **Replay and animation.** The session scrubber and the clip player.

## Editing

The engine links mesh-workbench ([ADR 0042](../adr/0042-mesh-workbench-is-linked-into-the-editor.md)). `crates/meshbench` (`genos-meshbench`) wraps its session: `Bridge::open(workspace)`, `execute(command)`, `revision()`. It is the only crate that names `gpt-mesh` or `serde_json`.

Looking at a workspace writes nothing to it. The first `mesh_command` opens the session on the workspace. From then on mesh-workbench holds `project.json`, `workflow.json` and the recordings under `sessions/`, and writes `project.json` after every command that changes the mesh. The viewer follows that file, so the picture shows the edit on the next frame. An edit runs on the frame thread: a long command stalls the frame until it returns.

Until 22 Nov 2026 the scene program started `mesh-server` as a child process and posted commands over loopback HTTP (`--mesh-server`, `--mesh-port`). Those arguments are gone.

## Pointer

In a mesh scene the fly camera is off and the pointer works on the mesh:

- Left drag orbits about the point in front of the camera. Middle drag pans. The wheel zooms. Right drag draws a box and selects what is inside it and in sight (a face hidden behind another is left out); a right click in place does nothing. `F` frames the whole mesh.
- A click (a press that moves under 4 pixels) selects what is under the pointer and clears the rest. Shift and a click adds it, or removes it when it was selected.
- What a click selects is the pick mode: `face` (default), `object`, or `vertex`. `mesh_view` with `pick` sets it, and its reply reports it. The knob `mesh_pick` is the same value, and the menu's Scene tab shows it as "Click selects".
- A press on the menu is the menu's.
- `T` starts typing the note. Letters, digits and the space bar type into it (Shift gives capitals), Backspace removes a letter, Enter ends, and Escape ends and clears it. While typing, the hotkeys are off. The Scene tab shows the note. An agent reads it with `mesh_selection`.

When a checkpoint, a script, or an agent moves the camera, the orbit continues about the point in front of that new pose.

## The editor's layout

Decided with Anthony on 23 Nov 2026. The editor does not carry the lighting program's tabbed menu.

- **Top bar.** A bar across the top has a button for each page of the menu (Scene, the lighting pages, Mesh, and so on). A click opens that page; a click on the open page's button closes it. `genos-lighting` keeps the tabbed menu (`Program::top_bar`).
- **Drawer.** The page opens docked on the right edge. Its title bar has `float`, which makes it a panel that drags, and `dock`, which puts it back. The setting is `place` on the menu settings (`set_menu_settings place=floating`).
- **Built on 23 Nov 2026:** the top bar, the drawer, `place`, and the Objects panel on the left. The words and the gizmo on the picture stand clear of the bar and of a docked drawer.
- **Next, in order:** an asset list on the left (every asset of the scene by kind: meshes, lamps, and later particle systems and clips), in place of the Objects panel; a right-click menu on an asset or on an object in the picture (open in the mesh viewer, frame, hide, solo); views on the right of the top bar (the scene, and an asset opened on its own), so the mesh viewer is a view entered from an asset, and a particle or animation viewer is added the same way.
- **Right click.** A right drag is the box. The right-click menu will open on a right click in place, which does nothing today.
- **Read and write.** Every control in a drawer is bound to a setting value ([settings principles](../engine/settings-principles.md)). A view brings its own page: Mesh today, Animation and Particles later.

Not built: the picture does not get narrower for a docked drawer, which is painted over its right edge. The renderer has no sub-viewport for the main picture. `place` is not kept across runs.

## On the picture

A mesh scene writes the web viewer's corners on the picture: the workspace's name with what is shown (live, a replay step, a preview) and its revision at the top; the object, vertex and face counts at the bottom left; the pointer hints at the bottom right. The axis gizmo is at the top right: an end for each side of each axis, turned as the camera is. A click on an end looks from that side, and a click on the name under it (`PERSPECTIVE` or `ORTHOGRAPHIC`) changes the projection.

## Working from Claude Code

`.mcp.json` at the repository root gives a Claude Code session in this repository the editor's tools (server `genos-editor`, `http://127.0.0.1:8765/mcp`) while `make editor` runs. A person selects in the window and types a note (`T`); the session reads `mesh_context` (the note, the selection, each selected face's vertices, centre and normal, a screenshot), looks a command up with `mesh_commands`, shows the edit with `mesh_preview`, and commits it. `debug/lighting/scripts/mesh_edit_from_selection.rhai` runs the same loop as a check. `cargo test -p genos-editor` runs it with no window: the test drives the mesh viewer and the linked mesh-workbench directly.

## Commands

On the agent endpoint (MCP, `POST /cmd/<name>`, and Rhai), while a mesh scene is open:

The names below are the script names. Over MCP and HTTP each is published as `mesh.<name>` (`mesh.view` for `mesh_view`); the script name is a deprecated alias there ([debugging](debugging.md)). Each tool publishes a JSON schema of its arguments (`tool_schema`): the viewer's tools name every field, its type and its choices; a family tool requires `command` and leaves mesh-workbench's own fields open, because mesh-workbench publishes no schema for them.

- `mesh_view`: the workspace directory, the revision shown, the counts, the objects (id, name, origin, triangles, hidden), `pick`, `shade`, the server, and `lift`. `hide`, `show` and `solo` take object IDs and `show_all: true` shows every object. Hiding is local to the viewer, as in the web viewer. `shade` is `shaded`, `wireframe` (the polygon edges over the shaded mesh), `vertex_colors` (mesh-workbench's painted vertex colours; an object with none keeps the plain colour), `object_ids` or `face_ids` (a steady colour per ID), `collection_ids`, `silhouette` (the mesh in black), `textured` (each face's texture, tinted by the vertex paint), `uv_checker` (a checker through the face UVs; U runs to red and V to green), or `face_orientation` (blue seen from the front, red from behind). `look` is `+x`, `-x`, `+y`, `-y`, `+z`, `-z` (the side the camera stands on) or `frame`. `replay: {session, event}` shows the recorded state after that command of a session (`session` defaults to `latest`, event 0 is the session start), and `replay: "live"` returns to the live mesh. `replay: "next"` and `"previous"` step one command; stepping past the last command is the live mesh. While a state is replayed the picture does not follow `project.json`. `grid: false` hides the ground grid (a line every power of ten of metres that fits the mesh, 1 m for a mesh a few metres across). `turntable: true` turns the camera about the mesh, one turn in about 20 seconds; a press takes the camera back for that frame. `pose: {clip, time}` draws the mesh at that time of an animation clip, and `pose: "rest"` returns to rest. The posed vertices and joints come from mesh-workbench's `animation_sample`, 256 a page, so a pose opens the session and each pose is recorded there as commands. `pose: {clip, play: true}` plays the clip in a loop and `pose: "stop"` holds it. Playing samples the clip once, 12 poses a second of clip and at most 48, and blends between them, so a drawn frame does not record a command. `replay: "play"` steps through the session every 0.7 s and stops at the live mesh; `replay: "stop"` holds it. `solo_match` and `hide_match` take text and show only, or hide, the objects whose name contains it. The reply lists `collections` (id, name, objects); `solo_collection` and `hide_collection` take a collection ID, and `shade: collection_ids` colours each object by the first collection that holds it. `event: N` returns what command N of the session sent and its compact reply. `bones: true` draws each joint and a line to its parent, posed with the mesh. `surfaces: false` hides the mesh's surfaces, so the bones and the wireframe show. The reply lists `clips`, `pose` and `rig_bones`. A reload samples the pose again. The reply lists the sessions and their latest commands. The knobs `mesh_shade`, `mesh_solo`, `mesh_turntable` and `mesh_replay` are the menu's "Mesh shading", "Show object", "Turntable" and "Replay" (a slider: 0 is the session start, each step a command, the last step live). A mesh with clips also gets `mesh_clip` ("Clip": rest or a clip), `mesh_time` ("Time", in hundredths of the clip), `mesh_bones` and `mesh_surfaces`. A second panel on the picture, under the gizmo, holds an "Objects" section (collections and objects, each with a show box) and a "Replay" section (a session picker and the latest commands, each with a box that shows the mesh after it); its HIDE button, the OBJECTS button under the gizmo and `panel` close and open it. `filter` narrows the Objects panel (Shift and T types it) and `command_filter` the Replay panel's commands (Control and T). A collection's row has an "open" box that folds its objects away. `workspace` opens another workspace directory, and the reply's `workspaces` lists those found on disk (the menu's "Workspace"); the choice comes before `--mesh-workspace` and the scene file. The menu's "Mesh" and "Showing" rows read out the counts and whether the picture is live, a replay or a preview. `projection` is `perspective` or `orthographic` (the menu's "Orthographic"): the orthographic view is a parallel projection that keeps the framing. `grid` and `shadow` (the menu's "Grid" and "Contact shadow") turn the ground grid and the contact shadow on or off; the shadow is a soft dark patch drawn under each shown object, not a traced shadow. The picture raises the mesh by `lift` metres so its lowest point stands on the ground. Every position a command reports is in mesh coordinates.
- `mesh_pick`: the mesh under screen `[x, y]`. `mode` is `face`, `object`, or `vertex`. `select` is `set`, `add`, or `none`. The reply names the object, the face, the face's vertex IDs, the nearest vertex, and the point. `box: [x0, y0, x1, y1]` or `lasso: [[x, y], ...]` selects everything inside (faces by their centre, vertices, or objects with a face inside), only what the camera sees unless `through: true`. In the window, Control and a left drag is the box and Alt and a left drag the lasso; the outline is drawn while it is dragged.
- `mesh_selection`: the selection (objects, faces, vertices, the last picked point, the note, the revision, the camera). `objects`, `faces` and `vertices` replace that part, `note` sets the note, `clear: true` empties it first. IDs that an edit removes leave the selection at the next reload. `grow: connected` adds every face or vertex joined to the selection, and `grow: loop` the ring of four-sided faces through two selected neighbouring faces.
- `mesh_commands`: the mesh-workbench commands as its own help documents them: each command, the tool it goes to and its field names; `family` lists one tool's; `command: NAME` gives the reference text and a JSON schema naming the fields. It is parsed from the tables of mesh-workbench's built-in reference (read once, through a session on a scratch workspace under `<out>/mesh-catalogue/`), and a name is listed only if mesh-workbench accepts it. The JSON examples in the help give fields their types and list a command that has no table row (the rig and animation commands); a field with no example has its form in the text only.
- `mesh_context`: what an agent needs to act on a request, in one reply. `intent` is the note the person typed. `selection` is as `mesh_selection` gives it. `selected_faces` gives each face's object, vertex IDs, centre and normal (up to 48). `visible_objects` gives id, name, triangles and bounds; `hidden_objects` the rest. `view` is the shade, the projection, the pick mode, the replay and the preview. `recent_edits` lists the latest commands that changed the mesh through this viewer: the request, whether it ran, and the note it ran under. `screenshot` is the picture as it is, saved under the shots directory (`screenshot: false` leaves it out).
- `mesh_preview`: show an edit before it is committed. `commands` (with optional `guards`) go to mesh-workbench as `transaction` with `commit: false`; the reply is its report and the picture shows the mesh as it would be. `commit: true` commits the prepared transaction (one undo step); `discard: true` returns to the live mesh. Another edit, or another preview, replaces it. mesh-workbench keeps its prepared mesh private, so the picture is made by running the same commands on a copy of the workspace under `<out>/mesh-preview/`.
- `mesh_command`: `command` is one mesh-workbench command object or a list of up to 1024. A list stops at the first command mesh-workbench refuses and replies `{ok, failed_command, replies}`. The reply is mesh-workbench's reply.

- The family tools `mesh_object`, `mesh_edit`, `mesh_select`, `mesh_material`, `mesh_rig`, `mesh_animation`, `mesh_query` and `mesh_document` each take one mesh-workbench command object (`{"command": "rig_set", ...}`) and refuse a command of another family, naming its tool. The family is read from the command's name (`family_of`). `mesh_help` is mesh-workbench's help: `topic`, `all`, `offset`, `limit`.

The agent's loop: read `mesh_selection`, send `mesh_command`, and the picture reloads when `project.json` changes.

Checked on 22 Nov 2026 with mesh-workbench `c88a38fb`: on an empty workspace, two `object_create_box` commands through `mesh_command` made a crate and a lid, the viewer showed revision 2 with both objects, and a pick on the lid returned object 2, face 8, vertices 13 to 16. `debug/lighting/scripts/mesh_selection.rhai` checks the pick and the selection on the sample workspace without a server.

## Code

- `crates/workbench`, package `genos-workbench`: `load_workspace`, `Workspace`, `Part`, `triangulate`. It depends on `genos-json` only. It does not open a window or a device.
- `debug/scene-lib`: `Kind::Mesh { workspace }`.
- `crates/scene-program` (`genos-scene-program`), the frame loop `genos-mesh` and `genos-lighting` run: `mesh_world` builds the world for a mesh scene and `follow_mesh` reloads it. `src/mesh_view.rs` holds the selection, the pick, the pointer, the highlight and wireframe triangles, replay, and the bridge.
- The viewer is the `mesh` feature of `crates/scene-program`: `editor/` turns it on, and `genos-lighting` built alone does not have it. `cargo test -p genos-scene-program --features mesh` runs the viewer's tests.
- `crates/meshbench`, package `genos-meshbench`: the bridge to the linked mesh-workbench session. The viewer runs the session on a worker thread; a tool call is answered when its command finishes and the picture keeps drawing meanwhile. Only `editor/` (`genos-editor`) depends on it; it passes the scene program the session opener (`Program::mesh_session`, the `MeshSession` trait in `crates/scene-program`).
- `crates/debug`: `Host::scene_command` carries the `mesh_*` commands to the scene program; `commands.rs` lists them.

## Game use

None. This is authoring. A finished mesh leaves mesh-workbench as a GLB and enters a game through the asset path ([asset loading](asset-loading.md)).

## Limits

- The picture is the engine's raster and direct light. The mesh has no baked distance field, so it does not occlude bounce light.
- In the orthographic view the eye stands up to 120 m back (the far plane is 200 m), so the lighting's cells are coarse there. The frame fog, particles and reflections are not drawn in a parallel view, and the reference tracer refuses one.
- The shades follow mesh-workbench's render modes and were compared with its `capture` output mode by mode ([checklist](editor-checklist.md), section G): `object_ids`, `face_ids` and `collection_ids` use its palette; `uv_checker`, `textured` and `vertex_colors` are unlit with its checker, its magenta for a face with no UVs and its white for an unpainted object; `material` and `vertex_color_shaded` are the lit forms; `tessellation` draws every triangle edge. `normals` and `depth` are its encodings (RGB = (N + 1) / 2; 255 nearest, 32 farthest). An unlit shade switches the engine's view to `albedo`, which shows exact colours (no exposure or tone curve). A part with several textures is drawn as one object a texture. The normals follow a pose. Picking and the selection highlight follow the pose. The mesh scene has the web viewer's look (a dark ground and background, its three lights, a faint grid, a contact shadow), and `wireframe` labels visible faces and vertices with their IDs (`labels: false` hides them).
- The workspace format may change upstream. `load_workspace` reads versions 1 to 8 and refuses a newer one.
- `project.json` stays the modeler document. The proposed git source for a finished asset is the `gsrc` directory in [ADR 0044](../adr/0044-agent-source-assets.md). The viewer still follows `project.json`.
- Nothing is pushed: the viewer polls the file's modification time.

## Several open documents

`genos_meshbench::Documents` holds more than one open mesh at once: one bridge per workspace directory, each with its own revision and its own journal. A command goes to one named document and never reaches another. `undo` reverses only that document's last change. Each change that raises the revision is journaled with its author, command names, and the revision before and after. An edit can name the revision it was based on and is refused, with the current revision, when the document has moved. A read changes nothing and is not journaled. The journal lives for the process. The workspace files stay as the bridge writes them. Not yet: MCP names for open, close, journal and per-document commands, and a recovery copy. The plan is the native mesh authoring page, stage 1.

The document tools are `mesh_docs` (what is open, with revisions), `mesh_doc_open` (a name and a workspace directory), `mesh_doc_close`, `mesh_doc_journal`, `mesh_doc_command` (a command or a list, `author`, and `expect_revision` to refuse a stale edit), `mesh_doc_undo` and `mesh_doc_place`. They work in any scene of `genos-mesh`: the first call starts the set, and a program that does not link mesh-workbench refuses them by name. The viewer still shows one workspace at a time (`mesh_view workspace`). A document's edits reach the picture only when the viewer shows that workspace, because the picture follows the project file. Commands run on the frame thread, so a very large batch holds a frame; the viewer's own `mesh_command` runs off it. `mesh_doc_place` is for an open native mesh or mesh asset, not a mesh-workbench workspace; the placement is live only and is not written into the saved scene or a `.gsrc` source.

## The editor's mesh viewer

Opening from Assets, Selection or the Meshes drawer, including reopening a document with the Meshes toolbar button, runs file loading and preparation of the first pose on a worker. The GPU viewer prepares the draw on that worker and defers full native authoring checks until requested. The previous scene or mesh stays visible with a loading message. One load runs at a time. Choosing again replaces any queued request. Escape or closing the viewer discards the pending result. An in-flight read can still finish and add its file to the open documents. An error leaves the previous view intact. `editor.viewer` and `inspect.viewer` report `loading` (a file path or document name) and `load_error` (the last failure), each null when absent. The previous mesh pauses playback and uses cached document names while the worker owns the store. The host refreshes even hidden tabs. While the store is busy, the Limits tab keeps the scene clamp switch and defers document controls until the next available frame. A scripted `open_file` or `open_viewer` still waits for completion so the next command can address that mesh.

The dock tests in `crates/editor-dock/tests/viewer.rs` hold the document store during a load and check that input, paint and a second choice still work. The saved mesh test in `editor/tests/dressed_soldier_viewer.rs` uses a native mesh fixture without Git LFS.

`genos-editor` shows an open mesh document as a full-screen view that takes the whole window. Select an object whose scene row is a placed document (source `mesh_doc:<name>`) and the Selection panel shows an **Open mesh** button; it calls `Editor::open_viewer(name)`. Close or Escape returns to the main editor with the scene camera and the selection restored. The drive actions are `open_viewer {doc, wait}` (with `wait`, a document that is not open yet is opened on when it appears), `close_viewer`, `viewer_view {solid, wire, bones, weights, seams, names, checks, yaw, pitch, distance, target, fit, metallic, roughness, base_color, selected_bone}` (`target` `[x, y, z]` is the orbit centre, set after `fit`; a requested `distance` may come to 1% of the mesh radius, closer than the wheel, for a close-up of one part) (`open_viewer` takes the same settings and applies them when it opens) and `viewer_step`; `inspect` has a `viewer` object (document, revision, counts, the overlay switches, fullscreen, the hovered and selected bone, the camera `yaw`, `pitch`, `distance` and `target`, the checks, and how many live updates landed).

The panel has its own orbit camera (drag to orbit, wheel to zoom, Fit) and four overlays: Wire (every edge, through the surface), Bones (head to tail, parent links), Weights (a cross per vertex, coloured by the bone that pulls it hardest, sized by the weight) and Seams. Below the picture is a list of the five mesh checks (topology, uv, skin, pose, budget). It only reads. The window polls the document's revision each frame, so an agent's `mesh_doc_command` shows in the panel the next frame, and the panel's edge turns amber for a moment.

It reads a native mesh, a mesh asset (its parts together) or a mesh-workbench workspace (through `project.json`; `genos-editor` registers the same document opener as `genos-mesh`, `editor/src/docs.rs`). The editor crate does not link the mesh stack: the program gives it a `MeshSource` of three functions over `genos_scene::MeshSnapshot`, built by `genos_scene_program::mesh_view_snapshot` or `mesh_gpu_snapshot`. The GPU host registers `mesh_gpu_checks` separately for the Checks overlay.

The view renders the document directly through `genos_render::Renderer` at full window resolution with glTF metallic-roughness PBR, smooth crease-weighted normals, full-resolution textures, AgX tone mapping, and FXAA when a hardware GPU is present, and skips rendering the hidden main scene ([design note](editor/mesh-viewer-shading.md)). On software Vulkan or in windowless tests it falls back to a CPU forward pass. Solid, Wire and Bones stay visible; Weights, Seams, Names, Fit and the check list stay behind toggles. Bones are octahedral, in the Blender style, with x-ray depth fade and a teal selected bone. The layout follows atk-mesh's minimalism (full-window picture, floating chrome, no help text) without taking its code. `inspect` reports `"renderer": "gpu"` or `"cpu"`.

## Networking

- Replicated state: none. A workspace is local authoring data.
- Authority: the mesh-workbench session in the authoring program owns the mesh. The engine owns the selection and the view.
- Prediction / rollback: none.
- Determinism: the triangulation of a given `project.json` is the same on every run.
- Headless server: not involved. A headless scene program can still load a mesh scene and answer `mesh_view`.

## Decisions

- This adds a viewer panel to the scene program. [ADR 0019 agent-operable](../adr/0019-agent-operable.md) rejects editor GUI panels as the way to edit. The panel here is a view and a pointer: every edit is an agent command. ADR 0002 and ADR 0006 describe a separate Linux editor program; this work does not start one.
- [ADR 0020](../adr/0020-asset-pipeline-import-cook-stream.md) says there is no asset browser GUI. The objects list is a list of the parts of one open mesh, not a browser of assets.
- [ADR 0042](../adr/0042-mesh-workbench-is-linked-into-the-editor.md): mesh-workbench is a pinned git dependency of `genos-meshbench` only. It owns none of the five things ADR 0007 keeps native.
