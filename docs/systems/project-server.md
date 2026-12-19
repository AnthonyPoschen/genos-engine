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

## Resolve an interrupted call

For a spawn, edit or undo, supply an optional unique `request_id` of 1 to
128 bytes. The bridge generates one if omitted. The server journals the
ID with the edit and returns it on success. After a lost reply, check
`scene.request_status` with that ID in the same scene. You can do this
from a fresh connection after checking the worktree.

A committed receipt includes the original client, handle and revision,
even after a later undo. Reusing a committed ID in that document returns
the receipt as a tool error without applying a change. An `unknown`
outcome means the current history has no receipt. Inspect the document
before deciding what to do. For an interrupted save, check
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
clients the supervisor rechecks under the startup lock, checkpoints even
unsaved scenes and exits. A checkpoint failure keeps it alive with an
error in status. Explicit `mcp stop` still requires a clean worker.

The first three [milestones](../plans/project-server.md) support saved
solids and the first checkpoint. The floor is a placeholder. The worker
preserves model and material rows without loading their assets. Commands
run synchronously, so the job count stays zero. There is no renderer,
script execution, GUI client or resource subscription yet. The HTTP
editor still owns its own scene and save policy.

## Networking and verification

- **Replicated state** consists of scene snapshots returned on request.
- **Authority** belongs to the project backend. The bridge checks the
  checkout and selection ID before it forwards a write.
- **Recovery** uses the journal for accepted edits and the prior worker
  for a failed activation. There is no client-side prediction.
- **Determinism** comes from serial dispatch per bridge and exclusive
  document access per call. Concurrent clients can arrive in either order.
- **Headless operation** needs no GPU, window or gameplay network.

Run `cargo test --locked -p genos-mcp`. The process tests launch the real
binary, race clients, switch linked worktrees and compare the scene files.
One test kills the backend after a contested spawn, reopens the scene,
checks for one new solid and verifies the source stays unchanged until save.
Other tests cover private previews, undo, conflicting saves and preservation
of unrelated rows.


The upgrade tests run distinct artifacts built from the same revision and
exercise live replacement, rollback and a changed queued digest. Run
`cargo test --locked -p genos-mcp --test project_server idle::` to exercise
the [idle probe](../../debug/project-server/idle.rs). It records status
snapshots and a durable receipt in `genos-debug/project-server/idle.json`.
