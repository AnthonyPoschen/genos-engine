# Genos project server

Use this Linux server to read and edit saved solids in a shared scene.
Each project root has a separate backend. A chat can change its target
without moving another chat or restarting Codex.

## Connect

Build the command in the engine checkout.

```sh
cargo build --release --locked --bin genos-engine
```

Put the directory that contains the built binary on PATH for Codex.
In each game checkout, create `.genos/project.toml` with one entry.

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
| `genos-engine mcp stop` | Stop only when all clients have disconnected and the scene has no unsaved changes. |

Use `--help` for command syntax. The launcher runs `mcp backend` internally.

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
reserved `capture_dir`. Rendering still requires the separate editor.

Use `scene.undo` to reverse your most recent outstanding edit. A later
change to another field survives. A later change to the same field blocks
undo, as does any outstanding edit to a solid you want to remove by undoing
its creation. Reselecting the same worktree on one stdio connection retains
authorship. A new bridge receives a new identity.

## Recover unsaved edits

Before acknowledging an edit, the backend writes the full scene and edit
history to a private journal under `genos-debug/project-server/` in the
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

## Ownership and limits

The launcher derives the socket name from the canonical root under
`$XDG_RUNTIME_DIR/genos-projects/`. Linux uses `/run/user/<uid>` if the
environment omits the variable. Both directories must be private to the
current user. Keep the same runtime directory across clients.
The existing HTTP discovery directory stays separate.

A startup lock serializes cold starts. The server holds a writer lock,
checks Unix peer credentials and verifies the root, protocol and scene.
If startup fails, inspect the log path in `worktree.current`.
Closing a stdio connection releases its socket. The server exits after
five idle minutes when no clients remain and all open documents are clean.
A dirty backend stays available after the last client disconnects.
On attach, the server checks every open scene for external changes.
It reloads a clean workspace when all previous clients have disconnected.

The first two [milestones](../plans/project-server.md) cover saved solid
rows and the first checkpoint. The floor is a placeholder. The backend
preserves model and material rows without loading their assets. It runs no
scripts, opens no window and sends no subscription updates. The GUI and
HTTP tools still use a separate scene and save policy. Backend upgrades
and GUI attachment come later.

## Networking and verification

- **Replicated state** consists of scene snapshots returned on request.
- **Authority** belongs to the project backend. The bridge checks the
  checkout and selection ID before it forwards a write.
- **Prediction and rollback** are absent. After a lost reply, inspect the
  scene before retrying a mutation.
- **Determinism** comes from serial dispatch per bridge and exclusive
  document access per call. Concurrent clients can arrive in either order.
- **Headless operation** needs no GPU, window or gameplay network.

Run `cargo test --locked -p genos-mcp`. The process tests launch the real
binary, race clients, switch linked worktrees and compare the scene files.
One test kills the backend after a contested spawn, reopens the scene,
checks for one new solid and verifies the source stays unchanged until save.
Other tests cover private previews, undo, conflicting saves and preservation
of unrelated rows.
