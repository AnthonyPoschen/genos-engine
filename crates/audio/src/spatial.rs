//! Live propagation. Only this worker publishes commands to its device stream.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use genos_load::Pcm;
use genos_physics::{water::Water, WidePos};

use crate::engine::VOICES;
use crate::{
    calling_thread, AcousticScene, AudioStats, Bus, Command, DevicePath, Listener, Stream, Surface,
    Vec3,
};

const COMMANDS_PER_FRAME: usize = 2 * VOICES;

/// One complete view of the nearby geometry and the changes to its sounds.
/// Positional World plays and moving loops use the propagation worker.
pub struct SpatialFrame {
    pub listener: Listener,
    pub surfaces: Arc<[Surface]>,
    pub commands: Vec<Command>,
    water: Option<Arc<Water>>,
    origin: WidePos,
    seconds: f32,
}

impl SpatialFrame {
    #[must_use]
    pub fn new(
        listener: Listener,
        surfaces: impl Into<Arc<[Surface]>>,
        commands: Vec<Command>,
    ) -> Self {
        Self {
            listener,
            surfaces: surfaces.into(),
            commands,
            water: None,
            origin: WidePos::ZERO,
            seconds: 0.0,
        }
    }

    /// Share unchanged regions. Pass the current physics origin and wave time for each frame.
    #[must_use]
    pub fn with_water(mut self, water: Arc<Water>, origin: WidePos, seconds: f32) -> Self {
        self.water = Some(water);
        self.origin = origin;
        self.seconds = seconds;
        self
    }

    fn prepare(
        &mut self,
        loops: &mut [Option<Vec3>; VOICES],
        clips: usize,
    ) -> Result<Option<genos_physics::water::WaterSample>, &'static str> {
        if self.commands.len() > VOICES {
            return Err("too many commands");
        }
        if !self.seconds.is_finite()
            || !self.listener.position.length_squared().is_finite()
            || !self.listener.facing.length_squared().is_finite()
            || !self.listener.velocity.length_squared().is_finite()
        {
            return Err("invalid clock or listener");
        }
        let mut scene = AcousticScene::new(&self.surfaces)?;
        if let Some(water) = &self.water {
            scene = scene.with_water(water, self.origin, self.seconds);
        }
        let mut refresh = [true; VOICES];
        for command in &mut self.commands {
            if let Command::Play { clip, .. } | Command::PlayPropagated { clip, .. } = *command {
                if usize::from(clip) >= clips {
                    return Err("unknown resident clip");
                }
            }
            let (voice, position) = match *command {
                Command::Play {
                    voice,
                    clip,
                    position,
                    bus: Bus::World,
                    positional: true,
                    looping,
                    gain,
                    ..
                } => {
                    let paths = scene.trace(position, &self.listener)?;
                    *command = Command::PlayPropagated {
                        voice,
                        clip,
                        looping,
                        gain,
                        paths,
                    };
                    (voice, looping.then_some(position))
                }
                Command::SetPose {
                    voice, position, ..
                } => {
                    if loops
                        .get(usize::from(voice))
                        .ok_or("unknown voice")?
                        .is_none()
                    {
                        continue;
                    }
                    let paths = scene.trace(position, &self.listener)?;
                    *command = Command::SetPaths { voice, paths };
                    (voice, Some(position))
                }
                Command::Stop { voice }
                | Command::Play { voice, .. }
                | Command::PlayPropagated { voice, .. }
                | Command::SetPaths { voice, .. } => (voice, None),
                Command::SetTransmission { voice, .. } => {
                    if usize::from(voice) >= VOICES {
                        return Err("unknown voice");
                    }
                    continue;
                }
                Command::Route { .. }
                | Command::Spatial { .. }
                | Command::Reverb { .. }
                | Command::Configure(_)
                | Command::Monitor(_)
                | Command::SetBusGain { .. } => continue,
            };
            let index = usize::from(voice);
            *loops.get_mut(index).ok_or("unknown voice")? = position;
            refresh[index] = false;
        }
        for (voice, (position, update)) in (0_u8..).zip(loops.iter().zip(refresh)) {
            if let (Some(position), true) = (position, update) {
                self.commands.push(Command::SetPaths {
                    voice,
                    paths: scene.trace(*position, &self.listener)?,
                });
            }
        }
        Ok(scene.water_sample(self.listener.position))
    }
}

#[derive(Default)]
struct Counters {
    worker: AtomicU64,
    published: AtomicU64,
    rejected: AtomicU64,
    busy: AtomicU64,
    last_trace_ns: AtomicU64,
    stop: AtomicBool,
}

#[derive(Debug, Clone, Copy)]
pub struct SpatialStats {
    pub audio: AudioStats,
    pub worker_thread: u64,
    pub published: u64,
    pub rejected: u64,
    pub busy: u64,
    pub last_trace_ns: u64,
}

type Work = (SpatialFrame, Option<crate::game::Snapshot>);

pub struct SpatialStream {
    stream: Arc<Stream>,
    sender: Option<mpsc::SyncSender<Work>>,
    counters: Arc<Counters>,
    worker: Option<JoinHandle<()>>,
}

/// Start a device thread and a separate path worker for resident sounds.
///
/// # Errors
/// Returns a device or thread startup error.
pub fn start_spatial<D: DevicePath + 'static>(
    device: D,
    clips: Vec<Pcm>,
) -> Result<SpatialStream, String> {
    start(device, clips, None)
}

pub(crate) fn start<D: DevicePath + 'static>(
    device: D,
    clips: Vec<Pcm>,
    live: Option<Arc<crate::game::Live>>,
) -> Result<SpatialStream, String> {
    let count = clips.len();
    let stream = Arc::new(crate::engine::start_resident(device, clips, &[], live)?);
    let counters = Arc::new(Counters::default());
    let (sender, receiver) = mpsc::sync_channel(1);
    let output = Arc::clone(&stream);
    let stats = Arc::clone(&counters);
    let worker = thread::Builder::new()
        .name("genos-audio-paths".into())
        .spawn(move || run(&receiver, &output, &stats, count))
        .map_err(|e| e.to_string())?;
    Ok(SpatialStream {
        stream,
        sender: Some(sender),
        counters,
        worker: Some(worker),
    })
}

impl SpatialStream {
    /// At most one frame waits behind the active calculation.
    ///
    /// # Errors
    /// Returns the untouched frame if busy or disconnected. Keep unsubmitted events for retry.
    pub fn try_submit(
        &mut self,
        frame: SpatialFrame,
    ) -> Result<(), mpsc::TrySendError<SpatialFrame>> {
        self.try_submit_with(frame, None)
    }

    pub(crate) fn try_submit_with(
        &mut self,
        frame: SpatialFrame,
        snapshot: Option<crate::game::Snapshot>,
    ) -> Result<(), mpsc::TrySendError<SpatialFrame>> {
        let Some(sender) = &self.sender else {
            return Err(mpsc::TrySendError::Disconnected(frame));
        };
        // Reserve room for the active calculation, one queued frame and this submission.
        let result =
            if self.stream.commands.ready() > crate::ring::CAPACITY - 3 * COMMANDS_PER_FRAME {
                Err(mpsc::TrySendError::Full(frame))
            } else {
                sender.try_send((frame, snapshot)).map_err(|e| match e {
                    mpsc::TrySendError::Full((frame, _)) => mpsc::TrySendError::Full(frame),
                    mpsc::TrySendError::Disconnected((frame, _)) => {
                        mpsc::TrySendError::Disconnected(frame)
                    }
                })
            };
        if matches!(result, Err(mpsc::TrySendError::Full(_))) {
            self.counters.busy.fetch_add(1, Ordering::Relaxed);
        }
        result
    }

    /// Set the transient low-pass intensity on this stream. Zero bypasses it.
    pub fn set_muffle(&self, amount: f32) {
        self.stream.set_muffle(amount);
    }

    #[must_use]
    pub fn stats(&self) -> SpatialStats {
        let c = &self.counters;
        SpatialStats {
            published: c.published.load(Ordering::Acquire),
            rejected: c.rejected.load(Ordering::Acquire),
            busy: c.busy.load(Ordering::Relaxed),
            worker_thread: c.worker.load(Ordering::Relaxed),
            last_trace_ns: c.last_trace_ns.load(Ordering::Relaxed),
            audio: self.stream.stats(),
        }
    }

    /// Finish the active calculation, discard queued work and join both threads.
    pub fn stop(self) {
        drop(self);
    }
}

impl Drop for SpatialStream {
    fn drop(&mut self) {
        self.counters.stop.store(true, Ordering::Release);
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run(receiver: &mpsc::Receiver<Work>, stream: &Stream, counters: &Counters, clips: usize) {
    counters.worker.store(calling_thread(), Ordering::Relaxed);
    let mut loops = [None; VOICES];
    while let Ok((mut frame, mut batch)) = receiver.recv() {
        if counters.stop.load(Ordering::Acquire) {
            return;
        }
        let mut next = loops;
        let start = Instant::now();
        if let Some(snapshot) = &batch {
            next = snapshot.commands(&mut frame.commands);
        }
        let Ok(listener_water) = frame.prepare(&mut next, clips) else {
            drop(batch);
            counters.rejected.fetch_add(1, Ordering::Release);
            continue;
        };
        let ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        stream.set_listener(frame.listener);
        if !stream.commands.try_publish(&frame.commands) {
            drop(batch);
            counters.rejected.fetch_add(1, Ordering::Release);
            continue;
        }
        if let Some(snapshot) = &mut batch {
            snapshot.publish(listener_water);
        }
        loops = next;
        counters.last_trace_ns.store(ns, Ordering::Relaxed);
        counters.published.fetch_add(1, Ordering::Release);
    }
}
