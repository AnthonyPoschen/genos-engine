//! A paced fake output lets the frame thread stop submitting without stopping the device.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use genos_audio::{
    calling_thread, start_audio, Bus, DevicePath, FakeDevice, Listener, OpenedDevice, SpatialFrame,
    Surface, Vec3,
};
use genos_json::{float, int, object, Value};
use genos_load::Pcm;

use crate::{echo_walls, elapsed, output, summary, RATE};

const UPDATES: u32 = 100;
const STALL_PERIODS: u32 = 12;
const FRAMES: u32 = 480;

struct Paced {
    inner: FakeDevice,
    written: u32,
    deadline: Option<Instant>,
}

impl DevicePath for Paced {
    fn open(&mut self) -> Result<OpenedDevice, String> {
        self.inner.open()
    }

    fn ready(&mut self) -> bool {
        self.inner.ready()
    }

    fn write(&mut self, samples: &[i16]) -> Result<(), &'static str> {
        // Only the stall portion models a blocking output running at 48 kHz.
        if self.written >= UPDATES {
            // Model a frame stall beginning halfway through a device period.
            let next = self
                .deadline
                .get_or_insert_with(|| Instant::now() + Duration::from_millis(5));
            while let Some(left) = next.checked_duration_since(Instant::now()) {
                thread::park_timeout(left);
            }
            *next += Duration::from_millis(10);
        }
        self.written += 1;
        self.inner.write(samples)
    }

    fn close(&mut self) {
        self.inner.close();
    }
}

fn wait(done: impl Fn() -> bool) -> Result<(), String> {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > Duration::from_secs(3) {
            return Err("audio worker timed out".into());
        }
        thread::yield_now();
    }
    Ok(())
}

fn device() -> (Paced, genos_audio::FakeCapture) {
    let (inner, capture) = FakeDevice::new(FRAMES, (UPDATES + STALL_PERIODS) * FRAMES);
    capture.hold();
    let device = Paced {
        inner,
        written: 0,
        deadline: None,
    };
    (device, capture)
}

pub fn run() -> Result<Value, String> {
    let (device, capture) = device();
    let clip = Pcm {
        sample_rate: RATE,
        channels: 1,
        samples: (0..480_i16).map(|i| 80 * (i - 240)).collect(),
    };
    let mut stream = start_audio(device, vec![clip], &[("effects", Bus::World)])?;
    let walls: Arc<[Surface]> = echo_walls().into();
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    let bucket = stream.bucket("effects").ok_or("missing effects bucket")?;
    let voices = (0..32_u8)
        .map(|n| bucket.play_loop_at(0, Vec3::new(2.5 + f32::from(n) * 0.025, 0.0, -4.0)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut submit = Vec::new();
    let mut controls = Vec::new();
    let mut trace = Vec::new();
    let mut mix = Vec::new();
    for n in 1..=u64::from(UPDATES) {
        stream.begin_tick(0, n).map_err(|e| e.to_string())?;
        let pitch = 1.0 + f32::from(u16::try_from(n).map_err(|e| e.to_string())?) * 0.005;
        let start = Instant::now();
        for voice in &voices {
            voice
                .set_mix(1.0 / 32.0, pitch)
                .map_err(|e| e.to_string())?;
        }
        controls.push(elapsed(start));
        let start = Instant::now();
        let frame = SpatialFrame::new(listener, Arc::clone(&walls), vec![]);
        stream.update(frame).map_err(|e| e.to_string())?;
        submit.push(elapsed(start));
        // Synchronize only in this harness to measure each update in isolation.
        wait(|| stream.stats().published == n)?;
        trace.push(
            f64::from(u32::try_from(stream.stats().last_trace_ns).unwrap_or(u32::MAX)) / 1000.0,
        );
        let start = Instant::now();
        capture.release(1);
        wait(|| stream.stats().audio.periods_written == n)?;
        mix.push(elapsed(start));
    }

    let start = Instant::now();
    capture.release(usize::try_from(STALL_PERIODS).map_err(|e| e.to_string())?);
    let duration = Duration::from_millis(u64::from(STALL_PERIODS) * 10);
    while let Some(left) = duration.checked_sub(start.elapsed()) {
        thread::park_timeout(left);
    }
    let stall_ms = elapsed(start) / 1000.0;
    let during = stream.stats().audio.periods_written - u64::from(UPDATES);
    wait(|| stream.stats().audio.periods_written == u64::from(UPDATES + STALL_PERIODS))?;
    let stats = stream.stats();
    let last = stream
        .last_tick()
        .ok_or("missing published simulation tick")?;
    if last.tick != u64::from(UPDATES) {
        return Err("stale simulation tick".into());
    }
    drop(stream);

    let frame = calling_thread();
    let mixer = capture.worker();
    let paths = stats.worker_thread;
    if frame == mixer || frame == paths || mixer == paths {
        return Err("expected three distinct threads".into());
    }
    let silent = silent_periods(&capture)?;
    if during == 0
        || silent != 0
        || stats.audio.device_xrun != 0
        || stats.audio.audio_command_drop != 0
    {
        return Err("audio did not survive the stall".into());
    }
    let counter = |n| int(i64::try_from(n).unwrap_or(i64::MAX));
    Ok(object([
        ("voices", int(32)),
        ("last_tick", counter(last.tick)),
        ("frame_thread", counter(frame)),
        ("paths_thread", counter(paths)),
        ("mixer_thread", counter(mixer)),
        ("controls_us", summary(controls)),
        ("submit_us", summary(submit)),
        ("device_round_trip_us", summary(mix)),
        (
            "pitch_history_misses",
            counter(stats.audio.audio_pitch_history_misses),
        ),
        ("trace_us", summary(trace)),
        ("frame_stall_ms", float(stall_ms)),
        ("periods_at_resume", counter(during)),
        ("periods_checked", int(i64::from(STALL_PERIODS))),
        ("silent_periods", output::number(silent)),
        ("device_xruns", counter(stats.audio.device_xrun)),
        ("command_drops", counter(stats.audio.audio_command_drop)),
        ("busy", counter(stats.busy)),
        ("rejected", counter(stats.rejected)),
    ]))
}

fn silent_periods(capture: &genos_audio::FakeCapture) -> Result<usize, String> {
    let silent = capture
        .samples()
        .as_chunks::<960>()
        .0
        .iter()
        .rev()
        .take(usize::try_from(STALL_PERIODS).map_err(|e| e.to_string())?)
        .filter(|period| period.iter().all(|s| *s == 0))
        .count();
    Ok(silent)
}
