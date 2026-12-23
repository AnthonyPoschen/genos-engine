//! Final device sum for projects with independently clocked playback streams.
//! Each producer has a two-period stereo FIFO. Only opening and closing a
//! connection takes the registry lock. The hardware never waits for a producer.
#[cfg(target_os = "linux")]
use crate::AlsaDevice as Native;
#[cfg(target_os = "macos")]
use crate::CoreAudioDevice as Native;
#[cfg(target_os = "windows")]
use crate::WasapiDevice as Native;
use crate::{dsp::Limiter, quantize_into, DevicePath, OpenedDevice};
use std::sync::{
    atomic::{
        AtomicBool, AtomicI16, AtomicU64, AtomicUsize,
        Ordering::{Acquire, Relaxed, Release},
    },
    Arc, Mutex, Weak,
};
use std::thread::{self, JoinHandle};

const LANES: usize = 8;
const SAMPLES: usize = 960;
const FORMAT: OpenedDevice = OpenedDevice {
    rate: 48000,
    period_frames: 480,
    channels: 2,
};
static ACTIVE: Mutex<Weak<Endpoint>> = Mutex::new(Weak::new());
static OPEN_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Last failed device startup, cleared when the shared endpoint opens.
#[must_use]
pub fn open_error() -> Option<String> {
    OPEN_ERROR.lock().ok()?.clone()
}
static SHARED: AtomicBool = AtomicBool::new(false);

/// Opt the project's environment bank into the same endpoint as its other
/// shared streams. Call before opening any project previews.
pub fn share_environment() {
    SHARED.store(true, Release);
}
pub(crate) fn shared_environment() -> bool {
    SHARED.load(Acquire)
}

#[derive(Default)]
struct Lane {
    occupied: AtomicBool,
    head: AtomicUsize,
    tail: AtomicUsize,
    started: AtomicBool,
    fifo: Vec<AtomicI16>,
}
impl Lane {
    fn full(&self) -> bool {
        self.head
            .load(Relaxed)
            .wrapping_sub(self.tail.load(Acquire))
            >= 2
    }
    fn push(&self, data: &[i16]) {
        let head = self.head.load(Relaxed);
        let offset = (head % 2) * SAMPLES;
        for (dst, sample) in self.fifo[offset..].iter().zip(data) {
            dst.store(*sample, Relaxed);
        }
        self.head.store(head.wrapping_add(1), Release);
    }
    fn sum(&self, acc: &mut [f32]) -> bool {
        let tail = self.tail.load(Relaxed);
        if self.head.load(Acquire) == tail {
            return false;
        }
        let offset = (tail % 2) * SAMPLES;
        for (dst, sample) in acc.iter_mut().zip(&self.fifo[offset..]) {
            *dst += f32::from(sample.load(Relaxed));
        }
        self.started.store(true, Relaxed);
        self.tail.store(tail.wrapping_add(1), Release);
        true
    }
}
struct State {
    lanes: [Lane; LANES],
    stop: AtomicBool,
    underruns: AtomicU64,
    xruns: AtomicU64,
    periods: AtomicU64,
    limited: AtomicU64,
}
impl State {
    fn new() -> Self {
        Self {
            lanes: std::array::from_fn(|_| Lane {
                fifo: (0..SAMPLES * 2).map(|_| AtomicI16::new(0)).collect(),
                ..Lane::default()
            }),
            stop: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            xruns: AtomicU64::new(0),
            periods: AtomicU64::new(0),
            limited: AtomicU64::new(0),
        }
    }
    fn period(&self, limiter: &mut Limiter, pcm: &mut [i16]) {
        let mut acc = [0.; SAMPLES];
        for lane in &self.lanes {
            if !lane.sum(&mut acc) && lane.occupied.load(Acquire) && lane.started.load(Relaxed) {
                self.underruns.fetch_add(1, Relaxed);
            }
        }
        if limiter.run(&mut acc, 0.76, &mut []) > 0. {
            self.limited.fetch_add(1, Relaxed);
        }
        quantize_into(&acc, pcm);
        self.periods.fetch_add(1, Relaxed);
    }
}

struct Endpoint {
    state: Arc<State>,
    worker: Option<JoinHandle<()>>,
}
impl Endpoint {
    fn start(mut device: impl DevicePath + 'static) -> Result<Arc<Self>, String> {
        let state = Arc::new(State::new());
        let output = Arc::clone(&state);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("genos-output".into())
            .spawn(move || {
                let result = device.open().and_then(|f| {
                    if f.rate != FORMAT.rate
                        || f.period_frames != FORMAT.period_frames
                        || f.channels != 2
                    {
                        device.close();
                        return Err("shared output needs 48 kHz stereo with 480 frames".into());
                    }
                    Ok(())
                });
                let failed = result.is_err();
                if tx.send(result).is_err() || failed {
                    return;
                }
                let mut pcm = [0; SAMPLES];
                let mut limiter = Limiter::default();
                while !output.stop.load(Acquire) {
                    if !device.ready() {
                        thread::yield_now();
                        continue;
                    }
                    output.period(&mut limiter, &mut pcm);
                    if device.write(&pcm).is_err() {
                        output.xruns.fetch_add(1, Relaxed);
                    }
                }
                device.close();
            })
            .map_err(|e| e.to_string())?;
        rx.recv().map_err(|_| "output startup interrupted")??;
        Ok(Arc::new(Self {
            state,
            worker: Some(worker),
        }))
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.state.stop.store(true, Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// One independent stereo stream feeding the process-wide desktop output.
#[derive(Default)]
pub struct SharedOutput {
    connection: Option<(Arc<Endpoint>, usize)>,
}
impl SharedOutput {
    fn connect(&mut self, endpoint: Arc<Endpoint>) -> Result<OpenedDevice, String> {
        let i = endpoint
            .state
            .lanes
            .iter()
            .position(|l| !l.occupied.load(Acquire) && l.head.load(Acquire) == l.tail.load(Acquire))
            .ok_or("shared audio output is full")?;
        let lane = &endpoint.state.lanes[i];
        lane.started.store(false, Relaxed);
        lane.occupied.store(true, Release);
        self.connection = Some((endpoint, i));
        Ok(FORMAT)
    }
}
impl DevicePath for SharedOutput {
    fn open(&mut self) -> Result<OpenedDevice, String> {
        if self.connection.is_some() {
            return Err("output already open".into());
        }
        let mut registry = ACTIVE.lock().map_err(|_| "output registry poisoned")?;
        let endpoint = if let Some(active) = registry.upgrade() {
            active
        } else {
            let result = Endpoint::start(Native::new());
            if let Ok(mut error) = OPEN_ERROR.lock() {
                *error = result.as_ref().err().cloned();
            }
            let active = result?;
            *registry = Arc::downgrade(&active);
            active
        };
        self.connect(endpoint)
    }
    fn ready(&mut self) -> bool {
        if let Some((e, i)) = &self.connection {
            if e.state.lanes[*i].full() {
                thread::park_timeout(std::time::Duration::from_micros(250));
                return false;
            }
        }
        true
    }
    fn write(&mut self, data: &[i16]) -> Result<(), &'static str> {
        let (endpoint, i) = self.connection.as_ref().ok_or("closed")?;
        let lane = &endpoint.state.lanes[*i];
        if data.len() != SAMPLES || lane.full() {
            return Err("invalid or full output period");
        }
        lane.push(data);
        Ok(())
    }
    fn close(&mut self) {
        if let Some((e, i)) = self.connection.take() {
            let _guard = ACTIVE.lock().ok();
            e.state.lanes[i].occupied.store(false, Release);
            drop(e);
        }
    }
}
impl Drop for SharedOutput {
    fn drop(&mut self) {
        self.close();
    }
}

/// Hardware and feeder failures are distinct from individual stream drops.
#[derive(Debug, Clone, Copy)]
pub struct OutputStats {
    pub periods: u64,
    pub underruns: u64,
    pub xruns: u64,
    pub limited_periods: u64,
}
#[must_use]
pub fn stats() -> Option<OutputStats> {
    let endpoint = ACTIVE.lock().ok()?.upgrade()?;
    let s = &endpoint.state;
    Some(OutputStats {
        periods: s.periods.load(Relaxed),
        underruns: s.underruns.load(Relaxed),
        xruns: s.xruns.load(Relaxed),
        limited_periods: s.limited.load(Relaxed),
    })
}

#[cfg(test)]
mod tests;
