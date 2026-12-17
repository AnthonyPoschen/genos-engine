//! A paced fake output lets the frame thread stop submitting without stopping the device.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use genos_audio::{
    calling_thread, start_spatial, Bus, Command, DevicePath, FakeDevice, Listener, OpenedDevice,
    SpatialFrame, Surface, Vec3,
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

pub fn run() -> Result<Value, String> {
    let (inner, capture) = FakeDevice::new(FRAMES, (UPDATES + STALL_PERIODS) * FRAMES);
    capture.hold();
    let device = Paced {
        inner,
        written: 0,
        deadline: None,
    };
    let clip = Pcm {
        sample_rate: RATE,
        channels: 1,
        samples: (0..480_i16).map(|i| 80 * (i - 240)).collect(),
    };
    let mut stream = start_spatial(device, vec![clip])?;
    let walls: Arc<[Surface]> = echo_walls().into();
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    let mut commands = (0..32_u8)
        .map(|voice| Command::Play {
            voice,
            clip: 0,
            bus: Bus::World,
            positional: true,
            looping: true,
            gain: 1.0 / 32.0,
            position: Vec3::new(2.5 + f32::from(voice) * 0.025, 0.0, -4.0),
            velocity: Vec3::ZERO,
        })
        .collect();
    let mut submit = Vec::new();
    let mut trace = Vec::new();
    for n in 1..=u64::from(UPDATES) {
        let start = Instant::now();
        let frame = SpatialFrame::new(listener, Arc::clone(&walls), std::mem::take(&mut commands));
        stream.try_submit(frame).map_err(|e| e.to_string())?;
        submit.push(elapsed(start));
        // Synchronize only in this harness to measure each update in isolation.
        wait(|| stream.stats().published == n)?;
        trace.push(
            f64::from(u32::try_from(stream.stats().last_trace_ns).unwrap_or(u32::MAX)) / 1000.0,
        );
        capture.release(1);
        wait(|| stream.stats().audio.periods_written == n)?;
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
    stream.stop();

    let frame = calling_thread();
    let mixer = capture.worker();
    let paths = stats.worker_thread;
    if frame == mixer || frame == paths || mixer == paths {
        return Err("expected three distinct threads".into());
    }
    let silent = capture
        .samples()
        .as_chunks::<960>()
        .0
        .iter()
        .rev()
        .take(usize::try_from(STALL_PERIODS).map_err(|e| e.to_string())?)
        .filter(|period| period.iter().all(|s| *s == 0))
        .count();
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
        ("frame_thread", counter(frame)),
        ("paths_thread", counter(paths)),
        ("mixer_thread", counter(mixer)),
        ("submit_us", summary(submit)),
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
