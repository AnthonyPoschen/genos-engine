use super::super::EditorInput;
use super::{index, Editor};
use genos_json::{base64, int, object, string, Value};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(all(test, target_os = "linux"))]
mod tests;

const HZ: u32 = 16_000;
const BYTE_RATE: u32 = HZ * 2;
const SECONDS: u32 = 60;
const MAX_PCM: u32 = SECONDS * BYTE_RATE;
const MAX_CLIPS: usize = 4;
const CHUNK: usize = 24 * 1024;
const HEADER: usize = 44;
const DEVICE_ERROR: &str = "Mic unavailable";

fn microphone() -> Command {
    let mut command = Command::new("/usr/bin/arecord");
    command
        .args([
            "-q",
            "-t",
            "raw",
            "-f",
            "S16_LE",
            "-c",
            "1",
            "--period-time=20000",
            "-r",
        ])
        .arg(HZ.to_string())
        .arg("-d")
        .arg(SECONDS.to_string());
    command
}

impl Editor {
    /// Process physical window input. Scripted presses must use `input`.
    ///
    /// # Errors
    /// The requested action failed.
    pub fn window_input(&mut self, input: &EditorInput) -> Result<(), String> {
        self.input_with_microphone(input, microphone)
    }

    fn input_with_microphone(
        &mut self,
        input: &EditorInput,
        source: fn() -> Command,
    ) -> Result<(), String> {
        self.record_input(input, source, &|_| None)
    }

    /// Process physical input with the terrain under the scene camera.
    ///
    /// # Errors
    /// The requested action failed.
    pub fn window_input_on_terrain(
        &mut self,
        input: &EditorInput,
        height: &dyn Fn(genos_scene::Vec3) -> Option<f32>,
    ) -> Result<(), String> {
        self.record_input(input, microphone, height)
    }

    fn record_input(
        &mut self,
        input: &EditorInput,
        source: fn() -> Command,
        height: &dyn Fn(genos_scene::Vec3) -> Option<f32>,
    ) -> Result<(), String> {
        if self.viewer.is_some() {
            self.cancel_recording();
        }
        let before = self.walkthrough_input(input);
        self.workspace.microphone = Some(source);
        let result = self.input_on_terrain(input, height);
        self.workspace.microphone = None;
        if self.viewer.is_some() {
            self.cancel_recording();
        }
        if let Some(frame) = before {
            self.log_walkthrough_input(&frame, input);
        }
        self.workspace.recording.poll();
        self.review_walkthrough();
        result
    }

    /// Drop live microphone input on focus loss. Leave stopped clips in the draft.
    pub fn cancel_recording(&mut self) {
        if matches!(self.workspace.recording, Recording::Active(_)) {
            self.discard_audio();
        }
    }

    pub(super) fn record_audio(&mut self) -> Result<(), String> {
        let source = self
            .workspace
            .microphone
            .ok_or("click the microphone in Ask")?;
        if !self.workspace.composing() || self.workspace.recording.has_audio() {
            return Err("open Ask without an attachment to record audio".into());
        }
        if self
            .workspace
            .requests
            .iter()
            .filter(|r| r.audio.is_some())
            .count()
            >= MAX_CLIPS
        {
            return Err("audio queue full - review pending requests".into());
        }
        self.workspace.recording = match Capture::start(source()) {
            Ok(capture) => {
                self.begin_recorded_request();
                Recording::Active(capture)
            }
            Err(message) => Recording::Error(message),
        };
        Ok(())
    }
}

#[derive(Default)]
pub(super) enum Recording {
    #[default]
    Idle,
    Active(Capture),
    Ready(Clip),
    Error(&'static str),
}

impl Recording {
    pub(super) fn has_audio(&self) -> bool {
        matches!(self, Self::Active(_) | Self::Ready(_))
    }

    pub(super) fn take_clip(&mut self) -> Option<Clip> {
        if let Self::Ready(clip) = std::mem::take(self) {
            Some(clip)
        } else {
            None
        }
    }

    fn poll(&mut self) {
        if let Self::Active(capture) = self {
            let elapsed = capture.started.elapsed();
            if elapsed >= Duration::from_secs(u64::from(SECONDS))
                || (capture.bytes() == 0 && elapsed >= Duration::from_secs(5))
                || capture.bytes() >= u64::from(MAX_PCM)
                || !matches!(capture.child.try_wait(), Ok(None))
            {
                self.stop();
            }
        }
    }

    pub(super) fn stop(&mut self) {
        if let Self::Active(capture) = self {
            *self = match capture.finish() {
                Ok(clip) => Self::Ready(clip),
                Err(message) => Self::Error(message),
            };
        }
    }

    pub(super) fn json(&self) -> Value {
        match self {
            Self::Idle => object([("state", string("idle"))]),
            Self::Active(capture) => object([
                ("state", string("recording")),
                ("duration_ms", int(capture.duration_ms())),
            ]),
            Self::Ready(clip) => object([("state", string("ready")), ("audio", clip.metadata())]),
            Self::Error(message) => {
                object([("state", string("error")), ("error", string(*message))])
            }
        }
    }
}

pub(super) struct Capture {
    started: Instant,
    child: Child,
    received: Arc<AtomicUsize>,
    reader: Option<JoinHandle<Result<Clip, &'static str>>>,
}

impl Capture {
    fn start(mut source: Command) -> Result<Self, &'static str> {
        let child = source
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    "Install alsa-utils"
                } else {
                    DEVICE_ERROR
                }
            })?;
        let mut capture = Self {
            started: Instant::now(),
            child,
            received: Arc::default(),
            reader: None,
        };
        let stdout = capture.child.stdout.take().ok_or(DEVICE_ERROR)?;
        let received = Arc::clone(&capture.received);
        let reader = thread::Builder::new()
            .name("ask-audio".into())
            .spawn(move || Clip::read(stdout, &received))
            .map_err(|_| DEVICE_ERROR)?;
        capture.reader = Some(reader);
        Ok(capture)
    }

    fn bytes(&self) -> u64 {
        u64::try_from(self.received.load(Ordering::Relaxed)).unwrap_or(0)
    }

    pub(super) fn duration_ms(&self) -> i64 {
        i64::try_from(self.bytes() * 1000 / u64::from(BYTE_RATE)).unwrap_or(0)
    }

    fn finish(&mut self) -> Result<Clip, &'static str> {
        let failed = self
            .child
            .try_wait()
            .is_ok_and(|status| status.is_some_and(|s| !s.success()));
        let _ = self.child.kill();
        self.child.wait().map_err(|_| DEVICE_ERROR)?;
        let audio = self
            .reader
            .take()
            .ok_or(DEVICE_ERROR)?
            .join()
            .map_err(|_| DEVICE_ERROR)?;
        if failed && self.bytes() < u64::from(MAX_PCM) {
            return Err(DEVICE_ERROR);
        }
        audio
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if self.reader.is_some() || !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.finish();
        }
    }
}

pub(super) struct Clip(Vec<u8>);

impl Clip {
    fn read(input: impl Read, received: &AtomicUsize) -> Result<Self, &'static str> {
        let mut input = input.take(u64::from(MAX_PCM));
        let mut wav = vec![0; HEADER];
        let mut buffer = [0; 4096];
        loop {
            let n = input.read(&mut buffer).map_err(|_| DEVICE_ERROR)?;
            if n == 0 {
                break;
            }
            wav.extend_from_slice(&buffer[..n]);
            received.store(wav.len() - HEADER, Ordering::Relaxed);
        }
        let bytes = u32::try_from(wav.len() - HEADER).map_err(|_| DEVICE_ERROR)?;
        if bytes == 0 || bytes % 2 != 0 {
            return Err("No audio captured");
        }
        wav[..4].copy_from_slice(b"RIFF");
        wav[4..8].copy_from_slice(&(36 + bytes).to_le_bytes());
        wav[8..16].copy_from_slice(b"WAVEfmt ");
        wav[16..20].copy_from_slice(&16u32.to_le_bytes());
        wav[20..24].copy_from_slice(&[1, 0, 1, 0]);
        wav[24..28].copy_from_slice(&HZ.to_le_bytes());
        wav[28..32].copy_from_slice(&BYTE_RATE.to_le_bytes());
        wav[32..36].copy_from_slice(&[2, 0, 16, 0]);
        wav[36..40].copy_from_slice(b"data");
        wav[40..44].copy_from_slice(&bytes.to_le_bytes());
        Ok(Self(wav))
    }

    pub(super) fn duration_ms(&self) -> i64 {
        i64::try_from(self.0.len() - HEADER).unwrap_or(0) * 1000 / i64::from(BYTE_RATE)
    }

    pub(super) fn metadata(&self) -> Value {
        object([
            ("mime_type", string("audio/wav")),
            ("sample_rate_hz", int(i64::from(HZ))),
            ("channels", int(1)),
            ("duration_ms", int(self.duration_ms())),
            ("bytes", index(self.0.len())),
        ])
    }

    pub(super) fn chunk(&self, id: i64, offset: usize) -> Result<Value, String> {
        if offset >= self.0.len() {
            return Err("audio offset is past the last byte".into());
        }
        let end = (offset + CHUNK).min(self.0.len());
        let next = if end < self.0.len() {
            index(end)
        } else {
            Value::Null
        };
        Ok(object([
            ("id", int(id)),
            ("offset", index(offset)),
            ("bytes", index(self.0.len())),
            ("data_base64", string(base64(&self.0[offset..end]))),
            ("next_offset", next),
        ]))
    }
}

pub(super) fn timer(ms: i64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}
