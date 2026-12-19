# Agents in Ask

Ask shows how many agents have checked in, how many are listening for new
requests, and their names. An idle agent has `(idle)` beside its name. Click
the page count to cycle through long lists. When an agent claims a request,
the editor briefly shows who picked it up. Ask keeps the name beside the
request. An author can still cancel a claimed request.

You can queue work when no agent is listening. The editor holds the queue
and registrations in memory across scene switches. Closing the editor
clears both.

## Connect and take a request

For `genos-engine editor`, use the [project server queue](../project-server.md#ask-an-agent).
Both editors use `genos-ask` for registrations, leases and ownership.

Use `editor.context` on the editor's loopback MCP endpoint. Each row is a
separate call. Replace `ID` with the `agent` string from your registration
and `7` with the request id.

| Arguments | Effect |
|---|---|
| `{}` | Read the roster and queue without registering. |
| `{"register":"Ada"}` | Register as a listener. Add `"listening":false` to start idle. |
| `{"agent":"ID"}` | Check the queue and renew the registration. Repeat every 10 seconds. |
| `{"agent":"ID","claim":7}` | Reserve the request. Wait for success before starting work. |
| `{"agent":"ID","listening":false}` | Stay connected and pause new work. Continue to poll. Set the flag to `true` to listen again. |
| `{"agent":"ID","release":7}` | Return the request to the queue for another agent. |
| `{"audio":7}` | Read the first chunk of a queued recording. |
| `{"events":7}` | Read the first page of a walkthrough timeline. |
| `{"agent":"ID","ack":7}` | Remove the request, audio and timeline from the queue. |
| `{"agent":"ID","disconnect":true}` | Leave Ask and release all claims. |

Use the request's own [scene and selection](agent-inspection.md#requests).
Read [any audio and timeline](ask-audio.md) before acknowledgement. Each
stream has its own `next_offset`. Reads do not renew a registration.

## Limits and recovery

- Registration is explicit. Opening an MCP connection alone leaves Ask
  unchanged. Each agent reports its own listening state.
- The editor accepts up to 16 distinct names. Use 1 to 32 printable ASCII
  characters without outer spaces. Names that differ only by case count as the
  same name. Pick a different name if another agent already uses yours.
- After 30 seconds without a successful agent call, the editor removes the
  name and releases its claims. Register again and check ownership before
  continuing. An old id cannot renew the registration.
- Only the claimant can release or acknowledge a claimed request. The
  original `{"ack":7}` still works for unclaimed requests. If a request id
  disappears, read the queue again. The author can cancel at any time.

## Agent control and verification

Read `agents.connected`, `agents.listening`, `agents.clients`,
`agents.poll_s` and `agents.timeout_s` from the context reply.
Each client has a display name and a listening flag. A request's
`claimed_by` holds the display name or `null`. Only registration returns
the agent id.

Run `cargo test -p genos-editor-dock --lib workspace::agents` to check
two agents competing for a request, idle status, stale claims, acknowledgement
and invalid calls. The implementation lives in
`crates/editor-dock/src/window/workspace/agents.rs`.

## Game use and networking

- Replicated state is empty. Registrations belong to one editor.
- The editor process has authority over the queue and claims.
- No prediction or rollback applies.
- The order of successful calls and the local monotonic clock determine presence.
- Gameplay servers do not run Ask. A headless editor can exercise it through MCP.
