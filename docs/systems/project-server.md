# Genos project server

Use this Linux server to edit saved solids in a shared scene. The stdio
bridge also edits [private mesh documents](#edit-a-mesh).
Each project root has a separate backend. A chat can change its target
without moving another chat or restarting Codex.

## Connect

Build the command in the engine checkout.

```sh
cargo build --release --locked --bin genos-engine
```

Put the directory that contains the built binary on PATH for Codex.
In each game checkout, create `.genos/project.toml` with a scene entry.

```toml
scene = "assets/scenes/main.scene"
```

Use a double-quoted relative path to an existing Genos scene with a
checkpoint. Keep the file and scene inside the project. The parser accepts
blank lines and comments. It rejects extra keys, escapes and parent paths.

Add this entry to the trusted project's `.codex/config.toml`.

```toml
[mcp_servers.genos-editor]
command = "genos-engine"
args = ["mcp", "serve"]
```

Leave `cwd` unset. The bridge searches from its launch directory up to
the nearest project file. It stops at the Git checkout boundary. Use
`--project ROOT` after any command to require that exact root.

| Command | Effect |
| --- | --- |
| `genos-engine mcp serve` | Speak newline-delimited MCP JSON-RPC on stdio. Attach or start a detached backend. |
| `genos-engine mcp status` | Report the running instance, client count and unsaved state. Start no backend. |
| `genos-engine mcp status --json` | Include the root, branch, commit, protocol, process ID and revision of each open document when running. |
| `genos-engine mcp stop` | Stop only when all clients have disconnected and there are no unsaved changes or pending Ask requests. |
| `genos-engine mcp restart` | Restart an idle worker with the invoking binary. If clients are connected, list affected views and jobs and leave the worker running. |
| `genos-engine mcp restart --confirm` | Replace the worker now, including when clients are connected. |
| `genos-engine mcp restart --when-idle` | Pin this build and replace the worker when the last client leaves. |

Use `--json` on any restart command for the resulting status. Use `--help`
for command syntax. For a direct foreground supervisor, run
`genos-engine mcp backend [--idle-seconds N]`. The default is 300 seconds.
The launcher normally starts this process and its private `mcp worker`
child for you.

## Choose the checkout before editing

1. Call `worktree.list`. Match the assigned checkout to an available absolute
   project path. A resumed chat can still have its original launch directory.
2. Call `worktree.select` with that `path`. Check the returned `root`, branch
   or detached HEAD and commit. Keep the new `selection_id` for this connection.
3. Call `editor.context` and `read_scene`. Verify the scene path and read the
   current handles. The resource `genos://scene` also returns the scene.
4. Pass `selection_id` on every change. For `set_object`, `spawn_object`,
   `scene.undo` and `scene.save`, also pass the document's `revision` as
   `expected_revision`. For example, to resize `solid:1` at revision 7,
   call `set_object` with
   `{"selection_id":"…","expected_revision":7,"handle":"solid:1","size":4}`.
   Use `spawn_object` with `kind` set to `solid` to add a solid.
5. Check the result in `read_scene`. To write all shared edits through
   revision 8, call `scene.save` with
   `{"selection_id":"…","expected_revision":8}`. Check `saved_revision`.

Repeat from step 1 to switch. The bridge finishes prior calls in order.
The old server keeps its edits. A failed selection leaves the old view
read-only. Use `worktree.current` to inspect the connection. A branch
change, detached HEAD change or replaced directory invalidates the
selection. Recheck the target before selecting again. The selection
does not change shell directories, Git commands or other MCP connections.

Only registered worktrees of the same repository at the same relative
project location qualify. A standalone project can select only itself.
Each stdio connection has one active selection. Chats that share a
transport must use separate connections for independent selections.

## Edit a mesh

Use the project MCP connection for native meshes. After a bridge upgrade,
reconnect the client and check `tools/list` for `mesh.doc_open`. A worker
restart alone leaves the old stdio bridge in place.

Select the checkout as above. Pass its `selection_id` on **every** mesh
call. Each connection keeps a separate set of documents per checkout.
Switch back to resume an edit. Disconnecting drops unsaved meshes.
No mesh command changes the shared scene or its revision.

1. Call `mesh.docs` to list open names, kinds and revisions.
   Call `mesh.native_help` with just `selection_id` for the full index by
   task and a starter batch. Pass `query` to search for a task such as
   `bevel` or a command such as `select_move`. Exact names come first.
   If `more` is true, choose a name from `groups` to narrow the search.
2. Call `mesh.doc_open` with a name and `"native":{}` for a new mesh.
   Use `"native":{"import":"assets/cab.gmesh"}` to edit a binary mesh.
   To resume a native JSON file or restore saved history, open an empty
   document and send `load` with its path as a separate command.
3. Call `mesh.doc_command` with `{"command":"describe"}` in the
   `command` field. Use the returned mesh revision for `expect_revision`.
   Send one intent per batch, up to 1024 commands. For example, this
   request adds a named panel to a new document.

```json
{
  "selection_id": "<from worktree.select>",
  "name": "cab",
  "expect_revision": 1,
  "command": [
    {"command":"add_primitive","part":"roof","primitive":{"kind":"cuboid","size":[2,0.2,1]}},
    {"command":"set_part_material","name":"roof","material":"paint"}
  ]
}
```

4. Inspect the result with `describe`, `check` and
   `{"command":"render_view","yaw":35,"pitch":20,"size":384,"png":"roof.png"}`.
   Read `mesh.doc_journal` to see the requests. Use `mesh.doc_undo` with
   the document name to undo the batch. Add `"redo":true` to replay it.
5. Save a kept edit separately with
   `{"command":"save","path":"cab.gmesh"}`. The file stem must match
   the document name. Reopen and check it before `mesh.doc_close`.
   Undo changes memory only. Save again to update the file.

Use relative paths inside the selected checkout. Run only in trusted
projects. Mesh commands run synchronously with local file access. File
outputs survive undo and failed batches. Coordinate saves with other
editors because mesh revisions cover private memory only.

For a [mesh asset](mesh-asset.md) use `"asset":{}` and retrieve the
bundle as JSON with `read`. For live placement and mesh-workbench
sessions use the [standalone editor](mesh-workbench.md).

Run `cargo test -p genos-engine --test project_server mesh_edits` to
check discovery, selection, revision conflicts, undo, isolation and a
binary round trip through the stdio bridge.

## Share a scene

Each open file has one revision. When two clients edit revision 7, the first
accepted edit produces revision 8. The other call returns an MCP tool error
with the current `revision`, `client` and `changed_targets`. Read the scene
again and review the affected handles before deciding whether to retry.

Call `scene.open` with `selection_id` and a project-relative `path` to
switch your active scene. To work in the background, pass a relative path
as `scene` to a read, edit, undo or save. Check the returned absolute
`path` and use that document's revision. The other clients keep their views.

Each client has its own camera, selection and preview in each document.
Use `set_camera`, `editor.select` and `editor.preview` with `selection_id`.
A preview takes the same solid fields as `set_object`. Only your reads show
the preview. Clear it by omitting the patch or by changing the revision.
Omit the handle to clear selection. `editor.context` reports the client's
private `capture_dir`.

A solid handle such as `solid:7` identifies the same placed solid after
other solids are removed. Keep the reserved `# genos-solid-ids` comment
when copying or editing a scene. It maps the saved scene handles to these
IDs and reserves the next unused ID, even in an empty scene. The server
omits it when IDs are consecutive from one and the next ID follows them.
An inconsistent map fails to load. In older projects that keep these IDs
only in local history, edit and save the scene once before copying it.

Use `scene.undo` to reverse your most recent outstanding edit. A later
change to another field survives. A later change to the same field blocks
undo, as does any outstanding edit to a solid you want to remove by undoing
its creation. Reselecting the same worktree on one stdio connection retains
authorship. A new bridge receives a new identity.

## Open a window and play

Run `genos-engine editor` from a trusted checkout. Use `--project ROOT`
to choose it explicitly and `--size 1280x720` to request an initial size.

A game with a Rust editor can add `.genos/launch.json` alongside
`.genos/project.toml`.

```json
{
  "bin": "my-editor",
  "features": "editor",
  "scene": "assets/scenes/region.scene",
  "env": { "GENOS_MCP_PORT": "8767" }
}
```

The command runs the Cargo binary in the foreground from the project root
with a locked release build. Cargo builds it on demand. The scene must
resolve inside the checkout. Its filename stem must match the scene name.
Genos sets `GENOS_SCENES` to the containing directory and passes the stem
to `--scene`. Set `"resume": true` for editors that support `--default-scene`.
This makes the configured scene a fallback for the last saved viewport.
The optional `features` string selects Cargo features.
The optional `env` object supplies string defaults for unset variables.
Pass additional editor arguments after `--`. This launches project code
and uses the caller’s display. Close it in the editor.

Use `genos-engine editor --shared` for the shared viewport. This is the
default without `.genos/launch.json`. The shared scene and its Play
executable still come from `.genos/project.toml`. Only this viewport
responds to `genos-engine editor --close`. The launcher resolves relative
Wayland socket names in the caller's runtime directory before sending
them to the worker, which may have started without `XDG_RUNTIME_DIR`.
It returns after the first frame. A second launch uses the existing window.
A named Wayland connection takes priority. X11 needs a display that the
worker can authenticate to. The author and the bridges must share the
same private runtime directory.

- Drag a solid to move it in the plane facing the camera. While you hold
  the button, only the author sees the preview. Release applies one edit
  and saves the scene in the launch checkout. This saves **all** accepted
  changes in that scene, including pending agent edits. Other clients'
  private previews stay private. Switching a chat's worktree leaves the
  window on its original project.
- Escape during a drag or loss of focus cancels it. If an agent changes
  the revision during the drag, pick again. A disk conflict leaves the
  file alone. Check the recovery journal and the unsaved marker (`*`).
  Ctrl+Z undoes and saves the author's latest eligible change. Ctrl+Y
  redoes it. Ctrl+S saves the current shared scene.
- Drag empty space to look around. Use WASD or the wheel to move.
  Close the window with the desktop close button, Escape outside a drag,
  menu or draft, or `genos-engine editor --close`. Agents remain connected.
  Reopening in the same worker restores the author camera.

To enable **Play**, add an optional `game` line to the trusted project's
`.genos/project.toml`. For example, a game packaged beside its assets can use
`game = "ae-game"`. The executable must resolve inside this project.
It starts in the project root, without a shell, arguments or an MCP
connection. It owns its window, input and game loop. It reads its usual
saved data. Play leaves unsaved edits alone. The editor pauses drawing
while the game runs and resumes when the game exits. Closing the editor
leaves the game running. Check `game_pid`, `last_render_error` and the
backend log if launch fails.

## Inspect and customize a solid

Select a solid to open its card. Use **Inspect** for fields, **Move** for
gizmos and **Ask** for a request about the selection. Press **1**, **2**
or **3** to move, rotate or scale. Pin a panel to keep it visible as you
change selection. Use **Ctrl+F** to find an object. The worker commits a
completed gesture as one change in the shared history and saves the scene.
An intervening revision cancels a stale drag. Undo follows the same field
conflict rules as an agent edit.

For agent controls, verify the worktree and read `editor.context`. The
`author` object describes the native editor. Its selection is independent
of the agent's `editor.select`. `marked_cells` lists the terrain cells the
author marked in **Cells**. The same object is on `author.marked_cells`.
Open the same scene in the bridge before changing the author's controls.
Include the current `selection_id` on each change. The inspector is
available while the window is closed.

For a temporary [tool](editor/agent-inspection.md#contextual-tools), call
`editor.tool` with the actual scene and target. This example adds a button
to Solid 2 without changing its height.

```json
{
  "selection_id": "…",
  "scene": "yard",
  "name": "Shape block",
  "targets": [{"name": "Solid 2"}],
  "sliders": [{"label": "Height", "field": "height", "min": 0.25, "max": 8}]
}
```

For a [reusable preset](editor/workspace-ui.md#target-and-reuse-controls),
add `"scope":"project"` to that request. Use `"enabled":false` to store
it for later. Select by handle, group, kind, tag or component label.
Use `editor.ui` to toggle the preset for just this session. The session
belongs to the worker, so all chats attached to this author see the change.

For reusable [controls](editor/workspace-ui.md), call `editor.ui` with
`{}` and check `effective.inspectors.solid`. Keep existing rows when
adding a row. The patch replaces that entire array. For example, insert
`{"bind":"selection.x","label":"Side offset","min":-4,"max":4}`.
Check `{"action":"bindings","binding":"selection.x"}`, then use
`validate` and `apply` with the new array in `patch.inspectors.solid`
and `scope` set to `session`. To keep the session layout in
`.genos/editor.json`, send
`{"action":"save","scope":"project","selection_id":"…"}`.
This saves all session changes. System scope applies to the current user.

A direct `editor.ui` write uses the author's selection. Verify the target
and include `expected_revision` from `read_scene`. A successful scene
change saves the shared scene, including pending edits. Use `set_object`
with an explicit handle to target a solid independently of the author's
selection. Agents can offer bound display controls, but only the author
can change local preferences.

## Native Settings

The active editor draws as fast as the GPU and display allow. It polls for
MCP requests between frames. During Play and while minimized it only pumps
window events. Closing the window stops viewport rendering. **FPS update
rate** controls how often the counter refreshes.

Click the sliders between **Ask** and **Play**. The first switch shows FPS and
frame time at the bottom right. **Performance** sets the update rate and
light markers and lists live timings and work counts. **Rendering** groups
the effect switches, with a separate **Scope** page. **Scene** includes the
view mode, lighting preset, sky and animation clamp. Effects such as scope
glass require matching content in the viewport. **Scene → Choose scene** switches only the author's view. For a terrain
scene the window streams the height field, insets, detail texture, terrain
models and foliage around its own camera. The opening checkpoint sets
the initial view. A loading notice keeps the scene picker available
while tiles load. A missing asset reports an error in the window.
Other scenes show saved solids under studio lighting. Pick **scene** in
the lighting presets to follow each scene's defaults. An explicit preset
stays local to that client.

Start typing to find a control or filter a list. Scroll with the wheel or
use Up, Down and Enter. Left and Right adjust a selected control. Drag a
slider and release to save, or click its label to pick a value. Escape
cancels a drag, clears the filter or goes back one level. Click outside
the panel to dismiss it.

Each window starts with the launching user's preferences from
`$XDG_CONFIG_HOME/genos/editor-display.conf` or
`$HOME/.config/genos/editor-display.conf`. A change updates one key by
atomic replacement. Other open windows keep their current views. Newly
opened windows use the saved values. **Reset preferences** asks before
restoring display defaults. If a file cannot be read or written, the
window reports the error and changes still work for that session.
Display settings leave the scene, agent captures and Play process alone.

The other menu entries act on the project.

- Pick a scene or camera checkpoint for the author. Each bridge keeps
  its own view. **Meshes** opens a saved project mesh in the adjacent
  `genos-editor` executable. Build both binaries to use this path.
  For a skeleton, close the mesh viewer inside that window and open
  **Settings → Joint limits**. Bone edits belong to the mesh document.
- **Changes** offers author undo and redo and **Undo agent change**.
  These actions save the current scene and check for intervening changes.
  Old journals can lack the inverse needed to redo a pre-upgrade undo.
- **Hold agent edits** queues up to 64 set, spawn or undo requests for
  connected bridges across scenes. A reply with `outcome=held` and
  `applied=false` means the edit is pending. Saves must wait. Resume runs
  the queue in order against the original scenes and checks revisions at
  that point. Read the scene or check a request receipt before relying on
  the edit. Disconnecting drops that client's pending edits. Closing the
  window cancels the queue. Resume before restarting the worker. Check
  `hold` and `held` in `mcp status --json`.

## Edit terrain grades

Call `editor.terrain` with `selection_id`, a project-relative terrain `scene`
such as `assets/scenes/island.scene`, and `action: "read"`. The reply lists
saved modifiers. Supply `id` to filter that list. An unknown ID returns an
empty list. The `revision` string covers the entire grade set, even when
filtered. Use that string as `expected_revision` on each write.

Use `action: "upsert"` with a complete `modifier` object. This example
sets a pad at 23.65 m and raises it by 5 mm per metre towards positive Z.

```json
{
  "id": "Service pad",
  "points": [[100,50],[120,50],[120,60],[100,60]],
  "height": 23.65,
  "slope": [0,0.005],
  "falloff": 2,
  "spacing": 0.3125,
  "priority": 2
}
```

Supply at least three map points in metres, ordered around the boundary.
Height applies at the first point. Omit `color` to inherit the ground
colour or supply three RGB bytes. An existing ID keeps its position in
the list. To remove a grade, use `action: "delete"` with its top-level
`id`. After a conflict, read again before retrying.

Set `relative` to true to add the height to existing terrain. For an
absolute grade, optional `surface` selects grass, pavement, gravel,
loose_gravel, dirt, mud or metal. Optional `follow` takes an object
with the terrain child's `source` string and the initial `anchor` in
world [X,Y,Z] metres. The saved polygon stays in those original map
coordinates. The runtime adds the child's translation since that anchor.
See [local grading](terrain.md#grade-local-terrain).

Each write saves the sibling `island.grades.json` immediately. The solid
document's undo history and numeric revision are separate. Use **Terrain**
then **Refresh terrain** to load changes. Coordinate with any open terrain editor
before writing because reads only include saved grades.

## Plan terrain subgroups

Call `editor.cell_plan` with a current `selection_id` and the scene's declared
name. Use `action: "read"` to inspect saved groups even when the terrain
window is closed. Use `editor.context` for the author's live selection.

Preview a batch under an existing group. New subgroups can include
`elevation_m` as an inclusive pair of whole metres above sea level, low
then high. Include negative depths for submerged ground. The range is
planning metadata and stays fixed when cells or terrain change.

A subgroup with regional cells may also supply `detail_cells`, a list of
256 m cells along the boundary. Exclude detail cells covered by a full
cell in that subgroup. Both lists together can contain up to 4096 marks.
For a purely detailed group, use `cell_m` 256 and `cells` alone.
Each coordinate is a global [X, Z] index on its own grid. Use floor
division for negative metres.

```json
{
  "selection_id": "<from worktree.select>",
  "scene": "island",
  "action": "preview",
  "changes": [
    {"name":"Apron","parent":"Airfield","cell_m":64,"cells":[[2,3],[3,3]],"elevation_m":[12,18],"description":"Keep the taxi lane clear"},
    {"name":"Tower","parent":"Apron","cell_m":16,"cells":[[8,12]],"notes":[{"cell_m":16,"cell":[8,12],"text":"Face the runway"}]}
  ]
}
```

Review the returned groups. Repeat the changes with `action: "apply"` and
the returned `preview` token. The whole batch saves together. If the file
or changes differ, preview again. List each group once, parents before
children. For an existing group send only its name and new notes. An agent
cannot replace an existing note, delete a group or change terrain through
this tool. The editor picks up additions without changing the selection.
If a field is being edited, finish that edit and reopen Cells to refresh.

## Standalone terrain context

Every project MCP client can read `editor.context.terrain_view` while the
standalone editor has terrain open in this checkout. This field identifies
the standalone scene, camera and [marked cells](editor/agent-inspection.md).
The shared document and its revision keep their own identity. Use the
standalone editor's own MCP port to access its Ask queue.

The worker reads the newest responding terrain window through a read-only
Unix socket in the same private runtime directory. Start the editor from
the project root with a scene inside the checkout. The view is optional.
It is absent when no matching editor responds within 500 ms or the reply
exceeds the 4 MiB limit. Closing the window ends the live feed.

## Ask an agent

Open **Ask** from the toolbar or a selected object's panel. Type in the
message field or click the microphone to [record a walkthrough or an
object message](editor/ask-audio.md). Stop the recording, then press
Enter or click the send arrow. Escape drops the draft. The × on a
queued row cancels that request. The panel shows listeners and claims.
The request records the author's scene path, revision, selection,
camera and marked cells at submission. A listener polls the same project's
`editor.context` over stdio. Submitting a request does not start a
Codex turn. Check the listener count before expecting a response.

1. Read `editor.context` with `{}` to see `requests` and `agents`.
2. After selecting the worktree, register with
   `{"selection_id":"…","register":"terrain","listening":true}`.
   Keep the returned `agent` on this connection.
3. Poll with `{"selection_id":"…","agent":"…"}` at intervals below 30
   seconds. Add one operation per call, such as `"claim":1`, `"release":1`,
   `"ack":1`, `"listening":false` or `"disconnect":true`. Check the
   request's path and revision before editing. Acknowledge a request
   after completing it. Claims expire when a listener times out or leaves.
4. To read a sent recording, call `editor.context` with
   `{"selection_id":"…","audio":1}`. For walkthrough events replace
   `audio` with `events`. Use the returned `next_offset` as `offset`
   until null. These reads do not renew the listener. The project
   `selection` is a solid handle or null. See `subjects` for the full
   selection and `subject_camera` for the initial recording pose.
5. Pending requests keep the worker alive after the last disconnect.
   Closing the GUI drops drafts and leaves sent requests in the project
   queue. A planned replacement transfers text and claims. Finish active
   edits and acknowledge or cancel queued recordings before replacing
   the worker. Clips and timelines live only in memory. A crash can
   lose pending requests.

The original HTTP editor still has its own session, queue and save policy.

## Capture a view

Use `screenshot` with optional `width` (64–1920), `height` (64–1080)
and project-relative `scene`. The default is 960×540. The result includes
a PNG and its path, client, document, revision, preview flag, dimensions
and camera. Images go under the client's `capture_dir` in the project.
The inspection light and sky affect only the rendered copy.
The native viewport and private captures both use FXAA on supported
display formats, as the editor does.

The worker creates Vulkan resources on the first capture or window open.
A failed render leaves scene reads and edits available. Two offscreen
targets retain separate histories. The least recently used one goes first.
Changing size or switching between a preview and a shared view replaces
the target. Detach releases the client's targets. Closed windows produce
no frames. With `mcp status --json`, compare `frame_count`, `gpu_bytes`,
`capture_targets`, `window_open` and `author_camera`. The byte count
covers tracked device allocations, excluding driver overhead and host
uploads. On lavapipe two 320×180 captures used 37,492,768 tracked bytes.
The count dropped to zero after both clients left.

## Retain recent edits and activity

Open **Settings → Changes → History**. Each row accepts a preset or an
integer followed by Enter. Use the filter to find an agent, scene, field or
revision. Select a scene for exact byte estimates or an activity for the
full client ID. The panel refreshes every second while open.

These settings belong to the checkout. The editor and agents see the same
limits. The worker writes changes to `.genos/history.json`. A missing file
uses the defaults. A reduction can discard older history immediately.
Increasing a limit later cannot recover entries that were discarded.

| Setting | Default | Range | Effect |
|---|---:|---:|---|
| `undo_limit` | 200 | 1–10,000 | Newest edit, undo and redo entries per document |
| `history_mib` | 32 | 1–512 | Estimated MiB of undo history per document |
| `receipt_limit` | 4096 | 1–65,536 | Newest committed request IDs per document |
| `activity_minutes` | 60 | 1–1440 | Time since an edit appeared in the review list |
| `disconnected_minutes` | 30 | 1–1440 | Time since the client's last connection closed |
| `idle_minutes` | 10 | 1–1440 | Time since a saved background scene was used |

Call `project.history` with `{}` to see settings, usage for open documents
and the newest 20 activity entries. Set `limit` to zero for a summary.
Use `offset` and `limit` to page through `activity_count` entries. Both
accept 0–1024. A new edit moves older entries down. Match by scene and
revision when reviewing a changing list.

For example, after selecting the worktree, call `project.history` with
this partial update to keep a shorter undo window. This leaves the scene
revision and all other limits alone.

```json
{"selection_id":"…","patch":{"undo_limit":100,"history_mib":16}}
```

The current scene snapshot is the recovery checkpoint. Each successful
edit keeps a suffix of history that meets both undo limits. If one edit
exceeds the byte limit, its scene changes still apply and the undo window
starts again after it. Unsaved changes stay in the journal. A stale
revision error reports `changed_targets_complete: false` when the server
cannot describe every intervening change. Read the current scene again.

- `undo_count` includes undo and redo records. `oldest_revision` is null
  for an empty window. `history_bytes` estimates retained entries, inverse
  data and the journal's in-memory JSON. `receipt_bytes` estimates the
  separate receipt index and its journal copy. Neither measures total
  process memory, scene data, renderer allocations or transient buffers.
- The review list keeps up to 1024 summaries across the project. Entries
  include client, scene, revision, action, target and up to 12 field names.
  They expire at the earlier time limit. Expiry leaves undo and request receipts intact. A checkpoint writes the list to the private
  `genos-debug/project-server/activity.log`. A crash can lose summaries
  since the last checkpoint. Accepted edits recover independently.
- The worker checks for idle scenes every five seconds, including when
  headless. It releases clean inactive documents and their cached private
  views. It retains the initial scene, active scenes and all unsaved scenes.
  Opening an unloaded scene recovers its saved history and starts a fresh
  private view. The project server's own idle shutdown remains separate.

Run `cargo test --locked -p genos-engine --test project_server history::`
to exercise the MCP path, worktree guard, independent receipt limit and
restart. Run `cargo test --locked -p genos-mcp --lib project::` for
disconnect expiry, private view eviction, oversized edits and recovery.

## Recover unsaved edits

Before acknowledging an edit, the backend writes the full scene, retained
history and request receipts to a private journal under `genos-debug/project-server/` in the
project root. Keep this directory out of version control. Each file name
uses the hash of the canonical scene path. Keep the checkout in place
while edits are unsaved.

On open, the server verifies the journal schema, checksum, scene path and
base file fingerprint. It restores the latest snapshot once. A save records
its intent before replacing the scene, so recovery can tell whether the
replacement finished. If a clean scene changed externally, the server
loads the new contents and clears the old undo history.

If the source changed while edits were unsaved, recovery stops and keeps
both versions. Find the journal path in the error or the backend log
listed by `worktree.current`. Copy the source and journal before comparing
the journal's `snapshot.text` with the source. With the backend stopped,
merge the changes into the source and move the old journal aside before
reopening. Avoid other writers during a save. An external writer can still
race the final file check and replacement.

## Resolve an interrupted call

For a spawn, edit or undo, supply an optional unique `request_id` of 1 to
128 bytes. The bridge generates one if omitted. The server journals the
ID with the edit and returns it on success. After a lost reply, check
`scene.request_status` with that ID in the same scene. You can do this
from a fresh connection after checking the worktree.

A committed receipt includes the original client, handle and revision,
even after a later undo. Reusing an ID while its receipt is retained returns
the receipt as a tool error without applying a change. An `unknown`
outcome means the server has no retained receipt. The request might have
committed and expired. Inspect the document
before deciding what to do. Older workers cannot read the separate receipt
index after a downgrade. For an interrupted save, check
`saved_revision` and the source file. The bridge never resends edits.

## Restart or upgrade

Build the new executable and run these commands from the target checkout.
Use the same runtime directory as the connected clients.

```sh
genos-engine mcp status --json
genos-engine mcp restart --when-idle
```

For an immediate switch, inspect `clients`, `active_views` and `jobs`
first. Use `mcp restart --confirm` when clients are connected. A restart
works with the same build too. Check the new `instance` and `worker_pid`,
the restored document revisions and `ready`. The supervisor's `pid`
stays the same.

| Status field | Meaning |
| --- | --- |
| `running_build`, `requested_build` | SHA-256 of the active engine executable and of the calling CLI or bridge. The digest covers linked code and local changes. |
| `pending_build`, `pending_blocked` | Requested replacement and whether a failure requires another explicit restart. |
| `control`, `protocol_min`, `protocol_max`, `recovery_format` | Lifecycle protocol, supported worker protocol range and recovery schema. |
| `catalog_digest` | Digest of the worker's MCP tool descriptions and schemas. |
| `previous`, `last_error` | Backup directory for the last successful swap and the latest lifecycle failure. |
| `idle_remaining_ms` | Time until the idle checkpoint. A connected client or pending replacement suspends this countdown. |

Attaching the same build reuses the worker. A new build replaces an idle
worker after validation. With active clients it waits for disconnect
while compatible callers use the current worker. An older bridge from
a previous worker can reconnect without queuing a downgrade. To return
to that build, run its restart command explicitly. A queued restart
checks the binary at the original path again before activation. If
another build replaced it, inspect `last_error` and issue a new restart
from the intended binary.

The supervisor keeps the client sockets open and serializes replacement
with startup. It finishes the current call, pauses dispatch and checkpoints
all open scenes. The candidate reads those journals without writing. It
restores each connection's private views and resume token. The supervisor
checks the project, revisions and clients and backs up the old executable
and checkpoint in the private runtime directory. The old worker releases
the writer lock before the candidate takes it and verifies recovery again.
A failed checkpoint or candidate check leaves the old writer active.
If activation fails, the supervisor retires the candidate and returns the
lock to the original worker. If both attempts fail, writes stop. Preserve
the backup named in `last_error` and the project journals for review.

The bridge sends `notifications/tools/list_changed` after initialization
when the worker catalog changes. On Codex CLI 0.177.4, an existing
app-server thread kept its cached list during a live upgrade. Check
`worktree.current` for `reload_required` and `reload_reason`. Fetch
`tools/list` again where supported. Otherwise reload the MCP connection
or start a fresh thread. A fresh bridge also picks up changes to the
stdio executable. Select the worktree again on the new connection.

The supervisor itself stays on the original build. To replace it or
migrate from the older protocol without lifecycle control, explicitly save
all documents, disconnect clients and use the original executable's
`mcp stop`. Then start the new bridge.

## Ownership and limits

The launcher derives the socket name from the canonical root under
`$XDG_RUNTIME_DIR/genos-projects/`. Linux uses `/run/user/<uid>` if the
environment omits the variable. Both directories must be private to the
current user. Keep the same runtime directory across clients.
The existing HTTP discovery directory stays separate.

The supervisor checks Linux peer credentials and reads the caller's
executable through `/proc`. On startup failure, inspect the log path in
`worktree.current`. On attach the worker checks all open scenes for
external changes. It can reload a clean workspace after all clients leave.

Each connected transport counts as one client, even when idle. Closing
stdio releases its socket and private views. After five minutes without
clients or pending Ask requests the supervisor rechecks under the startup lock, checkpoints even
unsaved scenes and exits. A checkpoint failure keeps it alive with an
error in status. Explicit `mcp stop` still requires a clean worker.

The editor and agents edit saved solids. Terrain is a read-only backdrop
in both the native viewport and MCP screenshots. Each screenshot uses
the requesting client's camera and waits for the initial terrain load.
The worker preserves standalone model and material rows without loading
their assets. Commands run synchronously. The worker has no script execution or resource
subscriptions. The standalone game may load its own assets and scripts.

## Networking and verification

- **Replicated state** consists of scene snapshots returned on request.
- **Authority** belongs to the project backend. The bridge checks the
  checkout and selection ID before it forwards a write.
- **Recovery** uses the journal for accepted edits and the prior worker
  for a failed activation. There is no client-side prediction.
- **Determinism** comes from serial dispatch per bridge and exclusive
  document access per call. Concurrent clients can arrive in either order.
- **Headless editing** needs no GPU, window or gameplay network. Captures need Vulkan.

Run `cargo test --locked -p genos-mcp -p genos-engine`. The process tests launch the real
binary, race clients, switch linked worktrees and compare the scene files.
One test kills the backend after a contested spawn, reopens the scene,
checks for one new solid and verifies the source stays unchanged until save.
Other tests cover private previews, undo, conflicting saves and preservation
of unrelated rows.


The upgrade tests run distinct artifacts built from the same revision and
exercise live replacement, rollback and a changed queued digest. Run
`cargo test --locked -p genos-engine --test project_server idle::` to exercise
the [idle probe](../../debug/project-server/idle.rs). It records status
snapshots and a durable receipt in `genos-debug/project-server/idle.json`.


Run `cargo test --locked -p genos-engine --test project_server captures::`
for display-free capture, idle measurements and failure cases. With Weston
and Vulkan installed, run
`cargo test --locked -p genos-engine --test project_server window:: -- --include-ignored`.
This opens a private compositor. It catches shutdown diagnostics corrupting
worker replies by checking the original connection after close, edit,
capture and reopen. The worker uses one duplex socket for commands and
replies. Window lifecycle messages on stdout stay outside that socket.

Run `cargo test --locked -p genos-engine --bin genos-engine server::viewport`
to check private settings, search, catalog navigation and preference
recovery. For a visual check, filter a long scene list down to one row.
The shorter panel must expose the scene below it. Stale overlay rectangles
once left the previous rows visible after filtering.
