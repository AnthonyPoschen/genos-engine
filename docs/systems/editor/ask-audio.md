# Audio in Ask

The Linux editor accepts a voice recording with or without text. Where you
open **Ask** determines what the microphone captures.

- **Toolbar** records a walkthrough. Hover over the microphone to see the
  scene name. As you speak, you can select objects, use Find, inspect assets,
  move the camera and adjust controls. The timer, discard and stop controls
  stay visible. The recording follows you across the scene.
- **Selection or Inspect** records a message about that object, group or
  asset. The composer stays open and the request keeps the subject it had
  when recording started. There is no timeline.

Every audio request includes `pinned_panels` as they were when recording
started. Use those objects to interpret what the author is comparing.
A selection request still targets the chosen object, group or asset.
A walkthrough also tracks changes to the pins as the author speaks.

Text alone keeps the [selection at submission](agent-inspection.md#requests).

## Record a request

1. Open **Ask**.
2. Click the microphone in the message field.
3. Speak into the default microphone. The timer shows the captured duration.
4. Click the square to stop. The editor stops automatically after 1 minute.
   The same composer stays under the toolbar while recording and reviewing.
   Pinned panels stay open. Stopping the microphone leaves previews alone.
5. Add text if needed.
6. Click the up arrow or press Enter. The arrow lights up when there is text or a recorded clip to send.

The **×** inside the message field discards the recording and its timeline.
Discarding a recording leaves any scene edits in place.
The **×** beside a queued request cancels that request.
Closing Ask discards the draft. Losing window focus or
minimizing the window cancels active capture. A stopped clip survives focus
loss while Ask stays open. The settings panel hides Meshes during
a walkthrough to keep Stop in reach. Opening the mesh viewer externally
cancels active recording. Changing scenes clears the draft.

Only a click in the focused editor window can start capture. A script,
project setting or MCP command cannot start the microphone or submit the
recording. The editor keeps the clip and timeline in memory. It saves
neither to the scene, project or debug output.

## Read queued audio

The [agent queue](agent-presence.md) holds up to 32 requests. Up to 4 can
carry audio. A voice-only request has an empty `text` string. Its `audio`
object contains `mime_type` (`audio/wav`), `sample_rate_hz` (16000),
`channels` (1), `duration_ms` and `bytes` (including the WAV header).
Each clip contains up to 1,920,044 bytes of WAV data with signed 16-bit PCM.

Use separate `editor.context` calls to read a pending clip. For request 7,
the first call takes `{"audio":7}`. The reply contains `id`, `offset`,
`bytes`, `data_base64` and `next_offset`. Each chunk covers up to 24,576
bytes before Base64 encoding.

1. Decode `data_base64`.
2. Append those bytes to the previous bytes in order.
3. If `next_offset` is an integer, repeat with that byte offset, for example
   `{"audio":7,"offset":24576}`.
4. When `next_offset` is `null`, verify the total length against `bytes`.
5. Keep polling while you work. Acknowledge the request on completion.

Audio and timeline reads do not renew agent registration. A claim reserves the work.
Any client with access to the editor's loopback endpoint can read queued
audio and events. Clients can still inspect the live scene while you record,
but can only fetch the attached clip and timeline after you send them.
Canceling a pending request, acknowledging it or closing the editor removes both.

## Follow a walkthrough

A walkthrough request carries the scene name and starting camera. Its
top-level `selection` is empty and `asset` is null. Read the changing
subjects from `timeline`. Its `read` object gives the first `editor.context`
call, for example `{"events":7}`. Use the returned `next_offset` as the event
index in the next call, such as `{"events":7,"offset":24}`. Stop at null.
Each page contains up to 24 events. Audio offsets count bytes separately.

Read events in array order, including events with equal timestamps.
`at_ms` is the amount of audio received when the editor processed that input.
The recorder requests 20 ms periods. Device buffering can affect alignment.
`start` is at zero and `stop` is at the final WAV duration. For example,
if the author selects Light 1 at 250 ms and Wall 1 at 1000 ms, use the
light for “this” at 500 ms even if the wall is selected when you claim the request.

- Each event includes its `type`, `panel`, `camera`, `asset`, `selection_count`
  and the first 32 selected objects with their id, name and kind.
- Each event also keeps the full `pinned_panels` list at that instant. Each
  panel gives the object's `id`, `name`, `kind`, primary selection flag `active`,
  `page` (`selection` or `inspect`), `light_mode` (`white` or `rgb` on lights),
  screen `bounds` in pixels and projected `anchor` when visible. Older recordings
  can also contain a `light_settings` page. Use the pins
  to resolve “these lights”. For “this one”, check `target_id` on a panel or
  slider action and the actual `selection`. A pin alone never expands a move
  or authorizes a group edit. Later pin changes do not alter recorded events.
- `selection`, `panel`, `pins`, `click` and `edit` describe interactions. Button events
  can include `pointer` in window pixels and `viewport` dimensions. `action`
  names a control when available. `changes` lists up to 32 scene overrides
  from the edit. These describe what happened. Never replay them as commands.
- A gizmo press adds `drag: "start"` to the click. While the author holds
  the button, the first input frame after each 1,000 ms of audio adds a
  `drag` event with `drag: "held"`. The sample includes pauses. A late frame
  reports the current pose once. The editor does not invent missing poses.
- Each sample identifies the grabbed object by `target_id` and the handle
  by `action`, for example `translate.z`. Read `position` as world coordinates
  `[x, y, z]`. Rotation and scale handles also report the local `rotation`
  quaternion `[x, y, z, w]` or `scale` vector `[x, y, z]`.
- Release adds `drag: "end"` to the edit, even between samples. If the
  object returns to its starting pose, the release can be a `drag` event
  without an edit. Only `changes` describes a saved edit. The clip can end
  before release. The samples cannot show every reversal between them.
- Camera motion alone produces at most one `camera` sample per 250 ms.
  The timeline excludes raw keystrokes, search text, screen images and video.
- `count` includes up to 512 events. The editor reserves the last slot for
  `stop`. If `omitted` is positive, the end of the walkthrough has a gap.
  Confirm ambiguous references before editing.

## Probes and recovery

`editor.context` with `{}` reports `recording.state` as `idle`, `recording`,
`ready` or `error`. The `scope` is `walkthrough` for toolbar Ask and
`subject` otherwise. The active state includes `duration_ms`. The ready
state includes audio metadata. The error state includes `error`.

| Observation | Recovery |
|---|---|
| Ask reports `Install alsa-utils` | Install the Linux package that supplies `/usr/bin/arecord`. |
| Ask reports `Mic unavailable` or `No audio captured` | Check the default ALSA input and its permissions. Retry or queue text alone. Capture stops if no samples arrive within 5 seconds. |
| The audio queue is full | Cancel a pending clip or wait for an agent to acknowledge one. |
| A read fails | Check the request id and use the exact `next_offset` from the previous reply. A canceled or acknowledged id no longer has audio. |

Run `cargo test -p genos-editor-dock --lib workspace::audio` on Linux.
The tests use synthetic samples and recorder processes. They exercise
the window controls, reject scripted capture, reconstruct the WAV, check
the limits and verify cleanup without microphone access. Run the subset
`cargo test -p genos-editor-dock --lib walkthrough` to check timing against
known sample counts, subject scope, asset selection, edits, paging and discard.

In Sponza, a 29.76 s drag of Light 4 once reported only a click and the
final Z value, even with `omitted: 0`. Run
`cargo test -p genos-editor-dock --lib a_held_gizmo` to check a Z reversal,
a pause, the sample interval and a single edit on release.
`genos-editor-debug --check` also verifies that previews move the light
without a scene write and that the released position survives a reload.

## Code and scope

`crates/editor-dock/src/window/workspace/audio.rs` owns the recorder and
WAV data. Its sibling `timeline.rs` records editor actions and serves pages.
The recorder reads the system ALSA input through a pipe on a worker
thread. The [native call policy](../../adr/0007-native-calls-go-to-the-system-and-vulkan.md)
applies. The [runtime mixer](../../adr/0041-one-audio-mix-device-outputs-only.md)
has no role in microphone capture.

- Replicated state is empty. A game has no access to Ask.
- The local editor has authority over each clip.
- Prediction and rollback do not apply.
- The same input samples produce the same WAV bytes.
- A headless game server has no editor or microphone path.
