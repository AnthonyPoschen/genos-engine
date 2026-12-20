//! Game controls for a resident stream. One bucket is required for every play.

mod voice;
use voice::Slot;
pub use voice::{PlaybackState, VoiceHandle};

use genos_physics::water::WaterSample;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use genos_load::Pcm;

use crate::engine::VOICES;
use crate::{Bus, Command, DevicePath, SpatialFrame, SpatialStats, SpatialStream, Vec3};

/// A rejected request leaves the previous controls unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioError {
    Closed,
    UnknownClip,
    NoFreeVoice,
    Finished,
    InvalidVolume,
    InvalidPitch,
    InvalidPosition,
    NotSpatialLoop,
    Busy,
    RawCommands,
    StaleTick,
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for AudioError {}

/// A shared linear amplitude dial. Muting preserves the selected level.
pub struct Volume {
    level: AtomicU32,
    muted: AtomicBool,
}

impl Volume {
    fn unity() -> Self {
        Self {
            level: AtomicU32::new(1.0f32.to_bits()),
            muted: AtomicBool::new(false),
        }
    }

    /// # Errors
    /// Rejects values outside 0..=1, including NaN.
    pub fn set(&self, level: f32) -> Result<(), AudioError> {
        if !(0.0..=1.0).contains(&level) {
            return Err(AudioError::InvalidVolume);
        }
        self.level.store(level.to_bits(), Ordering::Relaxed);
        Ok(())
    }

    #[must_use]
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn mute(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    #[must_use]
    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    fn gain(&self) -> f32 {
        if self.muted() {
            0.0
        } else {
            self.level()
        }
    }
}

struct Bucket {
    name: String,
    bus: Bus,
    volume: Volume,
}

pub(crate) struct Live {
    master: Volume,
    buckets: Vec<Bucket>,
    clips: usize,
    closed: AtomicBool,
    slots: [Slot; VOICES],
    last_tick: Mutex<Option<AudioTick>>,
}

// A tick owns any plays it claims until the whole batch reaches the command ring.
pub(crate) struct Snapshot {
    live: Arc<Live>,
    starts: [Option<voice::Request>; VOICES],
    positions: [Option<Vec3>; VOICES],
    published: bool,
    tick: Option<(u64, u64)>,
}

impl Snapshot {
    fn capture(live: &Arc<Live>, tick: Option<(u64, u64)>) -> Self {
        let mut positions = [None; VOICES];
        let starts = std::array::from_fn(|i| live.slots[i].collect(&mut positions[i]));
        Self {
            live: Arc::clone(live),
            starts,
            positions,
            published: false,
            tick,
        }
    }

    pub(crate) fn publish(&mut self, listener_water: Option<WaterSample>) {
        self.published = true;
        if let Some((generation, tick)) = self.tick {
            // Diagnostics may coalesce if a reader is active. Never hold up tracing.
            if let Ok(mut slot) = self.live.last_tick.try_lock() {
                *slot = Some(AudioTick {
                    generation,
                    tick,
                    listener_water,
                });
            }
        }
    }

    pub(crate) fn commands(&self, output: &mut Vec<Command>) -> [Option<Vec3>; VOICES] {
        for (index, request) in (0_u8..).zip(self.starts) {
            if let Some(play) = request {
                output.push(play.command(index));
            }
        }
        self.positions
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        if !self.published {
            for (request, slot) in self.starts.iter().zip(&self.live.slots) {
                if request.is_some() {
                    slot.rollback();
                }
            }
        }
    }
}

// Read the master once and each audible bucket once per quantum. There
// cannot be more active buckets than there are voices, even with a large registry.
pub(crate) struct Levels {
    master: f32,
    buckets: [(usize, f32); VOICES],
    count: usize,
}

impl Live {
    pub(crate) fn levels(&self) -> Levels {
        Levels {
            master: self.master.gain(),
            buckets: [(0, 0.0); VOICES],
            count: 0,
        }
    }

    pub(crate) fn parameters(&self, index: usize, levels: &mut Levels) -> (f32, f32, bool) {
        let (bucket, gain, pitch, stopping) = self.slots[index].parameters();
        let level = if let Some((_, value)) = levels.buckets[..levels.count]
            .iter()
            .find(|(id, _)| *id == bucket)
        {
            *value
        } else {
            let value = self.buckets[bucket].volume.gain() * levels.master;
            levels.buckets[levels.count] = (bucket, value);
            levels.count += 1;
            value
        };
        (gain * level, pitch, stopping)
    }

    pub(crate) fn finish(&self, index: usize) {
        self.slots[index].finish();
    }
}

/// The latest published simulation update, including the physics sample at the listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioTick {
    pub generation: u64,
    pub tick: u64,
    pub listener_water: Option<WaterSample>,
}

/// Owns both audio threads. Clone bucket handles for independent game systems.
pub struct GameAudio {
    stream: SpatialStream,
    tick: Option<(u64, u64)>,
    submitted: bool,
    live: Arc<Live>,
}

/// Open a stream for a game-defined list of (bucket name, bus) pairs.
///
/// # Errors
/// Rejects empty or duplicate names, an empty bucket list, invalid resident
/// clips and device or worker startup failures.
pub fn start_audio<D: DevicePath + 'static>(
    device: D,
    clips: Vec<Pcm>,
    buckets: &[(&str, Bus)],
) -> Result<GameAudio, String> {
    if buckets.is_empty() {
        return Err("register at least one audio bucket".into());
    }
    let mut registered = Vec::with_capacity(buckets.len());
    for &(name, bus) in buckets {
        let name = name.trim();
        if name.is_empty() || registered.iter().any(|b: &Bucket| b.name == name) {
            return Err(format!("empty or duplicate audio bucket '{name}'"));
        }
        registered.push(Bucket {
            name: name.into(),
            bus,
            volume: Volume::unity(),
        });
    }
    if clips.len() > usize::from(u16::MAX) + 1
        || clips.iter().any(|clip| {
            !matches!(clip.channels, 1 | 2)
                || clip.sample_rate == 0
                || clip.samples.is_empty()
                || !clip
                    .samples
                    .len()
                    .is_multiple_of(usize::from(clip.channels))
        })
    {
        return Err("invalid resident audio library".into());
    }
    let live = Arc::new(Live {
        master: Volume::unity(),
        buckets: registered,
        clips: clips.len(),
        closed: AtomicBool::new(false),
        slots: std::array::from_fn(|_| Slot::default()),
        last_tick: Mutex::new(None),
    });
    let stream = crate::spatial::start(device, clips, Some(Arc::clone(&live)))?;
    Ok(GameAudio {
        stream,
        live,
        tick: None,
        submitted: false,
    })
}

impl GameAudio {
    /// Optionally stamp simulation updates. Call before requesting sounds for this tick.
    /// A newer generation cancels pending sounds and fades active ones, keeping the dials.
    ///
    /// # Errors
    /// Rejects duplicate or older (generation, tick) pairs.
    pub fn begin_tick(&mut self, generation: u64, tick: u64) -> Result<(), AudioError> {
        if let Some(prior) = self.tick {
            if (generation, tick) <= prior {
                return Err(AudioError::StaleTick);
            }
            if generation != prior.0 {
                for slot in &self.live.slots {
                    slot.reset();
                }
            }
        }
        self.tick = Some((generation, tick));
        self.submitted = false;
        Ok(())
    }

    /// Last published tick in this generation. May be absent while the worker publishes.
    #[must_use]
    pub fn last_tick(&self) -> Option<AudioTick> {
        let (generation, _) = self.tick?;
        self.live
            .last_tick
            .try_lock()
            .ok()?
            .filter(|stamp| stamp.generation == generation)
    }

    #[must_use]
    pub fn master(&self) -> &Volume {
        &self.live.master
    }

    pub fn buckets(&self) -> impl Iterator<Item = AudioBucket> + '_ {
        (0..self.live.buckets.len()).map(|index| AudioBucket {
            live: Arc::clone(&self.live),
            index,
        })
    }

    #[must_use]
    pub fn bucket(&self, name: &str) -> Option<AudioBucket> {
        self.buckets().find(|b| b.name() == name)
    }

    /// Call once per game tick with an empty command list. Capture pending
    /// plays and poses from the buckets. Volume, pitch and stop work between ticks.
    ///
    /// # Errors
    /// A busy worker keeps pending requests for the next update. Raw commands
    /// would bypass bucket membership and are rejected.
    pub fn update(&mut self, frame: SpatialFrame) -> Result<(), AudioError> {
        if !frame.commands.is_empty() {
            return Err(AudioError::RawCommands);
        }
        if self.submitted && self.tick.is_some() {
            return Err(AudioError::StaleTick);
        }
        let snapshot = Snapshot::capture(&self.live, self.tick);
        self.stream
            .try_submit_with(frame, Some(snapshot))
            .map_err(|e| match e {
                mpsc::TrySendError::Full(_) => AudioError::Busy,
                mpsc::TrySendError::Disconnected(_) => AudioError::Closed,
            })?;
        self.submitted = true;
        Ok(())
    }

    /// Set the transient low-pass intensity on this stream. Zero bypasses it.
    pub fn set_muffle(&self, amount: f32) {
        self.stream.set_muffle(amount);
    }

    #[must_use]
    pub fn stats(&self) -> SpatialStats {
        self.stream.stats()
    }
}

impl Drop for GameAudio {
    fn drop(&mut self) {
        self.live.closed.store(true, Ordering::Release);
    }
}

/// A shared game-defined bucket. All its voices also follow the master volume.
#[derive(Clone)]
pub struct AudioBucket {
    live: Arc<Live>,
    index: usize,
}

impl AudioBucket {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.live.buckets[self.index].name
    }

    #[must_use]
    pub fn bus(&self) -> Bus {
        self.live.buckets[self.index].bus
    }

    #[must_use]
    pub fn volume(&self) -> &Volume {
        &self.live.buckets[self.index].volume
    }

    /// # Errors
    /// Returns a closed stream, unknown clip or voice capacity error.
    pub fn play(&self, clip: u16) -> Result<VoiceHandle, AudioError> {
        self.reserve(clip, false, None)
    }

    /// # Errors
    /// Returns a closed stream, unknown clip or voice capacity error.
    pub fn play_loop(&self, clip: u16) -> Result<VoiceHandle, AudioError> {
        self.reserve(clip, true, None)
    }

    /// # Errors
    /// Requires a World bucket, a finite position, a clip and an available voice.
    pub fn play_at(&self, clip: u16, position: Vec3) -> Result<VoiceHandle, AudioError> {
        self.reserve(clip, false, Some(position))
    }

    /// # Errors
    /// Requires a World bucket, a finite position, a clip and an available voice.
    pub fn play_loop_at(&self, clip: u16, position: Vec3) -> Result<VoiceHandle, AudioError> {
        self.reserve(clip, true, Some(position))
    }

    fn reserve(
        &self,
        clip: u16,
        looping: bool,
        position: Option<Vec3>,
    ) -> Result<VoiceHandle, AudioError> {
        if self.live.closed.load(Ordering::Acquire) {
            return Err(AudioError::Closed);
        }
        if usize::from(clip) >= self.live.clips {
            return Err(AudioError::UnknownClip);
        }
        if position.is_some_and(|p| self.bus() != Bus::World || !p.length_squared().is_finite()) {
            return Err(AudioError::InvalidPosition);
        }
        for (index, slot) in self.live.slots.iter().enumerate() {
            if let Some(handle) = slot.reserve(self, index, clip, looping, position) {
                return Ok(handle);
            }
        }
        Err(AudioError::NoFreeVoice)
    }
}
