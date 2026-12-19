# One Genos server per project

Proposed implementation plan for Linux. The commands, project file and panel below are design targets.

An author opens the editor while two Codex chats work on the same project.
One agent adjusts a wheel. The other inspects terrain. The author follows
the wheel edit, closes the window, and returns later. Both agents keep their
views and continue working. A second game has its own server, even if both
games use the same engine build.

## What to build first

Start with two native clients and a small test project. Prove that they
find one server, keep distinct identities and survive a backend replacement.
Use a real scene read and edit before moving the renderer. This separates
process and recovery failures from Vulkan and window lifecycle failures.

Keep the current editor and HTTP entry points available throughout migration.
Switch a game to the new commands only after its project-specific Play mode,
scene paths and editor tools pass the same checks.

## How Codex finds the game

Put the built `genos-engine` binary on PATH. Use the same project-local
`.codex/config.toml` in each trusted game checkout.

```toml
[mcp_servers.genos-editor]
command = "genos-engine"
args = ["mcp", "serve"]
```

Leave `cwd` unset. In a local Codex 0.177.4 app-server test, a chat in
`assault-element/src` started the stdio child there. The app server ran
in a separate directory under `/tmp`. A relative `cwd = ".."` in the
project config resolved against the app server's directory in that test.
[Codex documents cwd as optional](https://developers.openai.com/codex/mcp).
Treat the initial directory as a search location. Verify the project
independently on every connection.

1. Use `--project PATH` when present. Require a project file at that root.
   Otherwise walk up from the canonical working directory to the nearest
   `.genos/project.toml`. Stop at the checkout boundary, including a Git
   worktree's `.git` file. Report the searched path on failure.
2. Resolve the configured backend executable, scene directory and initial
   scene relative to the root. Start the backend there. Allow a game to
   supply a linked editor binary for its Play callbacks. Keep machine paths
   out of tracked configuration. Only launch code from a trusted project.
3. Derive the socket name from a stable digest of the canonical root path.
   Keep builds out of the name. Symlinks converge, separate worktrees diverge,
   and a rebuild still finds the old owner.
4. Use a private per-user directory under `$XDG_RUNTIME_DIR/genos`. Check
   directory ownership, peer credentials, full root, protocol version and
   backend identity before admitting a client. Reject mismatches. Never
   select the first live PID, a default port or an engine sample scene.
5. Pin that root for the connection. Return it in status and editor context.
   An explicit project switch opens another connection.

Test the actual Codex desktop client with a root chat, a nested chat and two
worktrees. Count physical MCP connections. If Codex pools a connection across
chats, require an explicit session handle for independent views on that
connection. Never infer a chat ID from an agent name.

## Implementation sequence

### 1. Establish ownership and discovery

Keep all MCP commands under `genos-engine mcp` in the existing binary.
Run `genos-engine mcp` without arguments to list its subcommands.

| Command | Behavior |
| --- | --- |
| `genos-engine mcp serve` | Attach to the project backend or start it. Serve MCP over stdio for this client. |
| `genos-engine mcp status` | Inspect the project backend without starting it or loading assets. |
| `genos-engine mcp restart` | Replace the project backend under the rules in step 3. |

The separate GUI command `genos-engine editor` attaches to the same backend
or starts it. Neither entry point requires a separate launcher binary.

Serialize startup with a per-project lock. Probe again under the lock.
Only the lock owner can clear a stale socket. Start a detached backend with
its own process group, logs and closed client pipes. Hold an exclusive
writer lock for the backend lifetime. Publish readiness after the backend
can service requests. Bound startup waits and return the log path on failure.
Test the real Codex process tree for cleanup when the first chat exits.

Use stdio for Codex, with protocol messages alone on stdout. Forward requests
over the local socket. Keep the tool catalog and dispatch in
`crates/mcp/src/rpc.rs`. Reuse the existing command names, schemas, errors,
resources and notifications. Keep the PID records in
`crates/mcp/src/discover.rs` for existing HTTP clients.

**Exit check.** Race two cold starts. Both report the same backend instance
and distinct client IDs. Stop the first stdio client. The second still reads the
scene. A second project with the same scene name returns different content.

### 2. Give the backend ownership of edits and recovery

Extract document ownership and command processing from `editor/src/lib.rs`
into a service that runs without window events. Today `Session` owns the
window lifecycle and MCP server together. The frame loop drains commands.
`crates/mcp/src/open_scenes.rs` also holds copies of scenes outside the
current view. Give each open document one authoritative revision and route
both visible and background edits through the same owner.

Carry the server-issued client ID through RPC dispatch, `command::Pending`,
edit records and replies. Keep document contents shared. Keep selection,
camera, active document, tool previews and capture destinations per client.
For each edit, check the expected revision, apply atomically and return the
new revision. Reject stale writes with the current revision and changed
targets. An agent can undo its own change only if later edits remain intact.

Journal accepted edits before acknowledgment. Preserve unsaved work in
project-specific recovery storage outside the tracked asset tree. Record
base file fingerprints and schema versions. On restart, detect external
file changes before replay. Preserve both versions for review on conflict.
Keep explicit saves separate from recovery.

**Exit check.** Two clients edit the same fixture from one revision.
Exactly one succeeds. Reopen after a crash and verify the accepted edit
appears once. The original asset stays unchanged until an explicit save.

### 3. Make disconnect and replacement safe

Count live transports separately from [Ask registrations](../systems/editor/agent-presence.md).
A GUI window counts as one client. Stdio EOF closes that client's socket.
A dead client releases previews and claims. Retain acknowledged edits.
An idle connected chat keeps the service available without a render loop.

| Event | Backend action |
| --- | --- |
| Last client leaves with active jobs | Finish durable jobs and cancel abandoned previews. |
| No clients or jobs remain | Stop rendering and start a five-minute grace period. |
| A client returns during the grace period | Cancel shutdown and reuse the instance. |
| The deadline expires | Recheck under the startup lock, checkpoint, release resources and exit. |
| A checkpoint fails | Keep the owner alive, report the error and block replacement. |

Use a build identity from the actual backend artifact, including linked game
code. A Git revision alone misses local rebuilds. Report the running and
requested builds, instance ID, protocol range, recovery format and tool
catalog digest. Give lifecycle commands a small versioned control protocol
that remains usable across changes to the MCP tools.

- On attach, reuse an identical build. Automatically replace an idle stale
  build after the recovery check. For a busy server, report the pending
  update and allow compatible clients to continue on the current build.
- Offer `genos-engine mcp restart` for an explicit same-build restart or an immediate
  upgrade. Show affected clients and jobs first. Require explicit confirmation
  to interrupt active work. An incompatible client gets an actionable error.
- Offer `genos-engine mcp restart --when-idle` to queue a replacement after a rebuild.
  Pin the requested artifact digest and expose it in status. Recheck it
  before activation. If another build replaced it, report the change and
  keep the current owner until the caller selects a build.
- Serialize replacement with startup. Prepare the candidate and validate its
  recovery reader before retiring the owner. Stop new writes, finish or
  reject in-flight work, and checkpoint the final revision. Defer replacement
  if a job or unsaved document cannot resume safely.
- Keep a runnable copy of the previous build and its checkpoint. Release the
  old writer lock before activating the candidate. Verify project identity,
  restored revisions and readiness before admitting writes. On failure,
  restore the prior build. If rollback fails, preserve recovery data and
  report both failures. Never allow two writers.
- Keep each stdio client alive across a compatible swap. Reattach with a
  resume token and restore view state. Resolve interrupted edits by durable
  request ID. Never blindly resend a mutation. Restore any open GUI and
  its view. Recheck subscriptions and tool schemas.
- When tools change, send `notifications/tools/list_changed` if negotiated.
  Verify Codex refreshes the list. If the client caches tools or the stdio
  executable itself needs replacement, report that the MCP connection needs
  a reload. Test that a new client sees the new schemas.

**Exit check.** Exercise builds A and B from the same Git revision. Replace
A with two agents connected, then repeat with an invalid B and a failed
checkpoint. Verify one writer, no lost or repeated edits, correct tool lists
and a useful status result in every case.

### 4. Separate the window from rendering

First prove a display-free capture with both Wayland and X11 unavailable.
The existing `--headless` opens a proof window. Split offscreen targets
from presentation in `crates/render`. Load GPU resources on demand. Keep
inspection and editing available if GPU initialization fails.

For the first GUI, have `genos-engine editor` request a native window in the
running backend. The launcher can exit once the window opens. This keeps
Vulkan resources in one process and avoids streaming frames between
processes. The backend owns the window only while the author wants it.
Use the GUI client's display connection details when the backend started
without a display. Check presentation support on the selected GPU before
opening the window. A failed attach must leave active agents connected.
Keep input and focus on that window under [ADR 0004](../adr/0004-window-owns-focus-and-the-frame-pulls-state.md).
A GUI crash can still affect the backend in this design. Use the recovery
path from step 2. Revisit process isolation if crash testing warrants it.

Render the author's view continuously while active. Render other views on
capture or while watched. Share immutable assets and bound concurrent
render targets. Keep temporal history per view. Wake on commands and active
jobs. Measure idle frames and GPU memory before choosing eviction limits.

**Exit check.** Start through MCP without a window, capture, open the GUI,
close it, edit and capture again. Reopen and check the same backend ID,
revision and author camera. Verify no background frames during idle time.

### 5. Let the author watch agents

Extend the existing Ask roster with the agent's active scene, asset,
selection, last completed action and current job. Distinguish an attached
agent from an Ask listener. Label stale previews with the captured revision.

- **Preview** requests a thumbnail without moving the author's camera.
- **Jump** copies the current agent view once.
- **Follow** tracks the agent's view and selection. Keep the author's prior
  view so Stop or a disconnect can restore it. Leave control with the author.

**Exit check.** Watch one agent change a mesh while another moves a terrain
camera. Inspect saved before and after captures from all three views.
Verify that following the mesh never redirects the terrain agent's commands.

### 6. Adopt in Assault Element

Build the release editor in Genos. In a separate game change, configure
the game-linked backend, `assets/scenes` and `ae-world`. Preserve
`ae-marah`, named views and the existing preview preparation. Verify
`editor.context`, Play, captures and asset paths from a fresh Codex chat.
Replace the fixed HTTP registration only after this passes. Keep a tested
way to launch the existing editor during rollout.

## Agent control and verification

Expose the same status through `genos-engine mcp status --json` and MCP. Include root,
instance, builds, client and job counts, document revisions, active views,
idle deadline, frame count, GPU bytes, recovery state and last failure.
Expose per-client activity and view requests through the same commands the
GUI uses. Exclude connection secrets and chat text.

Add a Rust process harness under `debug/` with temporary projects, real
stdio clients and a controllable idle clock. Save event traces, status
snapshots and captures under `genos-debug/project-server/`. Include a
negative control that drops an edit before dispatch. The harness must fail
on the unchanged revision and content even if the transport returned success.

Run the affected crate tests and `cargo build --workspace` at each engine
milestone. Run `cargo test --locked` in the game for adoption. Keep the
existing HTTP session tests green until migration is complete.
