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
| `genos-engine mcp status --json` | Include the root, branch, commit, protocol and process ID when running. |
| `genos-engine mcp stop` | Stop only when all clients have disconnected and the scene has no unsaved changes. |

Use `--help` for command syntax. The launcher runs `mcp backend` internally.

## Choose the checkout before editing

1. Call `worktree.list`. Match the assigned checkout to an available absolute
   project path. A resumed chat can still have its original launch directory.
2. Call `worktree.select` with that `path`. Check the returned `root`, branch
   or detached HEAD and commit. Keep the new `selection_id` for this connection.
3. Call `editor.context` and `read_scene`. Verify the scene path and read the
   current handles. The resource `genos://scene` also returns the scene.
4. Include `selection_id` with every write. For example, call `set_object`
   with `{"selection_id":"…","handle":"solid:1","size":4}` if that handle
   exists. Use `spawn_object` with `kind` set to `solid` to add a solid.
5. Check the result in `read_scene`. Call `scene.save` with the selection ID
   to write the shared scene. A save includes edits by other clients.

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
five idle minutes with no clients and a clean document. Unsaved edits
stay in memory. A crash can lose them. If the source changes on disk,
saving fails. Resolve the conflict before retrying. A clean backend with
no clients reloads changed contents on the next attach.

This first [milestone](../plans/project-server.md) loads saved solid rows
and the first checkpoint. The floor is a placeholder. It preserves model
and material rows without loading their assets. It runs no scripts, opens
no window and sends no subscription updates. The GUI and existing HTTP
tools still use their own scene. Backend upgrades and crash recovery are
later milestones.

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
The library tests cover conflicting saves and preservation of unrelated rows.
