//! Live client handoff. The simulation owns its world and never lends it to a draw.
//! Replays and servers continue to step the world directly.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Latest held controls. Increment generation to reset the world and its clock.
/// One-shot events must be latched by the caller until acknowledged.
#[derive(Clone, Debug, PartialEq)]
pub struct WaterRequest<I> {
    pub input: I,
    pub generation: u64,
    pub paused: bool,
    pub stop_at: Option<u32>,
}

/// Run exactly `steps` ordinary 60 Hz physics steps, then capture one coherent
/// snapshot. A change to the view or appearance can request zero steps.
#[derive(Clone, Copy, Debug)]
pub struct WaterBatch {
    pub reset: bool,
    pub steps: u32,
    pub tick: u32,
}

/// Completed simulation and presentation data from the same tick.
pub struct WaterUpdate<F> {
    pub frame: F,
    pub tick: u32,
    pub generation: u64,
    pub compute: Duration,
    pub replaced: u64,
}

struct Mailbox<I, F> {
    request: WaterRequest<I>,
    latest: Option<Result<WaterUpdate<F>, String>>,
}

/// One named, long-lived CPU thread. Input and output each occupy one slot.
/// A stalled consumer skips pictures, never physics steps. Only shutdown joins.
pub struct WaterThread<I, F> {
    shared: Arc<Mutex<Mailbox<I, F>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl<I: Clone + PartialEq + Send + 'static, F: Send + 'static> WaterThread<I, F> {
    /// The callback owns the live simulation, including the water clock. It is
    /// called first with zero steps and then on ticks and changes to the input.
    ///
    /// # Errors
    /// Returns the OS error if a dedicated thread cannot be started.
    pub fn start(
        initial: WaterRequest<I>,
        capture: impl FnMut(&I, WaterBatch) -> Result<F, String> + Send + 'static,
    ) -> Result<Self, String> {
        let shared = Arc::new(Mutex::new(Mailbox {
            request: initial.clone(),
            latest: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let mailbox = Arc::clone(&shared);
        let stopping = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("genos-water".into())
            .spawn(move || run(&mailbox, &stopping, initial, capture))
            .map_err(|e| format!("starting water thread: {e}"))?;
        Ok(Self {
            shared,
            stop,
            worker: Some(worker),
        })
    }

    /// Offer the current controls on every frame. A busy mailbox returns
    /// immediately. Keep presenting the last snapshot on `None`.
    ///
    /// # Errors
    /// Reports a failed simulation, a poisoned mailbox or a worker that exited.
    pub fn poll(&self, request: &WaterRequest<I>) -> Result<Option<WaterUpdate<F>>, String> {
        let mut mail = match self.shared.try_lock() {
            Ok(mail) => mail,
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Poisoned(_)) => return Err("water mailbox poisoned".into()),
        };
        let worker = self.worker.as_ref().ok_or("water thread stopped")?;
        let changed = mail.request != *request;
        if changed {
            mail.request.clone_from(request);
        }
        let finished = worker.is_finished();
        let ready = mail.latest.take();
        drop(mail);
        if changed {
            worker.thread().unpark();
        }
        let update = ready.transpose()?;
        if finished {
            return Err("water thread exited unexpectedly".into());
        }
        Ok(update.filter(|u| u.generation == request.generation))
    }
}

impl<I, F> Drop for WaterThread<I, F> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

const PERIOD: Duration = Duration::from_nanos(16_666_667);
const BATCH_LIMIT: u32 = 4;

fn run<I: Clone + PartialEq, F>(
    shared: &Mutex<Mailbox<I, F>>,
    stop: &AtomicBool,
    mut request: WaterRequest<I>,
    mut capture: impl FnMut(&I, WaterBatch) -> Result<F, String>,
) {
    let mut tick = 0;
    let mut replaced = 0;
    let mut next = Instant::now() + PERIOD;
    let mut first = true;
    while !stop.load(Ordering::Acquire) {
        let Ok(mail) = shared.lock() else { return };
        let changed = request != mail.request;
        let reset = request.generation != mail.request.generation;
        let resumed = request.paused && !mail.request.paused;
        if changed {
            request.clone_from(&mail.request);
        }
        drop(mail);

        let now = Instant::now();
        if reset {
            tick = 0;
        }
        if reset || resumed {
            next = now + PERIOD;
        }
        let limit = request.stop_at.unwrap_or(u32::MAX);
        let mut steps = 0;
        if !request.paused {
            // Keep time debt on slow ticks. Recheck controls and shutdown
            // between batches even if the worker falls behind.
            while now >= next && tick < limit && steps < BATCH_LIMIT {
                steps += 1;
                tick += 1;
                next += PERIOD;
            }
        }
        if first || changed || steps > 0 {
            let frame = capture(&request.input, WaterBatch { reset, steps, tick });
            let compute = now.elapsed();
            if first || reset {
                next = Instant::now() + PERIOD;
            }
            first = false;
            let failed = frame.is_err();
            let Ok(mut mail) = shared.lock() else { return };
            let old = mail.latest.take();
            replaced += u64::from(old.is_some());
            mail.latest = Some(frame.map(|frame| WaterUpdate {
                frame,
                tick,
                generation: request.generation,
                compute,
                replaced,
            }));
            drop(mail);
            drop(old);
            if failed {
                return;
            }
        }
        if request.paused || tick >= limit {
            thread::park();
        } else if let Some(wait) = next.checked_duration_since(Instant::now()) {
            thread::park_timeout(wait);
        }
    }
}
