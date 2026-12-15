# Audio in Ask

The Linux editor accepts a voice recording with or without text. Each
request keeps its own [scene and selection](agent-inspection.md#requests).

## Record a request

1. Open **Ask**.
2. Click the microphone in the message field.
3. Speak into the default microphone. The timer shows the captured duration.
4. Click the square to stop. The editor stops automatically after 1 minute.
5. Add text if needed.
6. Click the up arrow or press Enter. The arrow lights up when there is text or a recorded clip to send.

The **×** inside the field discards the recording and keeps your text.
The **×** beside a queued request cancels that request.
Closing Ask discards the draft. Losing window focus or
minimizing the window cancels active capture. A stopped clip survives focus
loss while Ask stays open.

Only a click in the focused editor window can start capture. A script,
project setting or MCP command cannot start the microphone or submit the
recording. The editor keeps audio in memory. It saves no recording to the
scene, project or debug output.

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

Audio reads do not renew agent registration. A claim reserves the work.
Any client with access to the editor's loopback endpoint can read queued
audio. Clients cannot read draft audio. Canceling a pending request,
acknowledging it or closing the editor removes the editor's copy.

## Probes and recovery

`editor.context` with `{}` reports `recording.state` as `idle`, `recording`,
`ready` or `error`. The active state includes `duration_ms`. The ready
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
the limits and verify cleanup without microphone access.

## Code and scope

`crates/editor-dock/src/window/workspace/audio.rs` owns the recorder and
WAV data. It reads the system ALSA recorder through a pipe on a worker
thread. The [native call policy](../../adr/0007-native-calls-go-to-the-system-and-vulkan.md)
applies. The [runtime mixer](../../adr/0041-one-audio-mix-device-outputs-only.md)
has no role in microphone capture.

- Replicated state is empty. A game has no access to Ask.
- The local editor has authority over each clip.
- Prediction and rollback do not apply.
- The same input samples produce the same WAV bytes.
- A headless game server has no editor or microphone path.
