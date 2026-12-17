//! One generation per reservation. Only game systems
//! try to borrow a request. The device accesses fixed atomic controls only.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use super::{AudioBucket, AudioError, Bus, Command, Vec3};

const FREE: u64 = 0;
const PENDING: u64 = 1;
const SUBMITTED: u64 = 2;
const PLAYING: u64 = 3;
const STOPPING: u64 = 4;
const STATE: u64 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Queued,
    Playing,
    Stopping,
    Finished,
}

#[derive(Clone, Copy)]
pub(super) struct Request {
    clip: u16,
    looping: bool,
    position: Option<Vec3>,
    bus: Bus,
}

#[derive(Default)]
pub(super) struct Slot {
    token: AtomicU64,
    bucket: AtomicUsize,
    mix: AtomicU64,
    request: Mutex<Option<Request>>,
}

fn pack(volume: f32, pitch: f32) -> u64 {
    (u64::from(volume.to_bits()) << 32) | u64::from(pitch.to_bits())
}

fn unpack(bits: u64) -> (f32, f32) {
    let [p0, p1, p2, p3, v0, v1, v2, v3] = bits.to_le_bytes();
    (
        f32::from_le_bytes([v0, v1, v2, v3]),
        f32::from_le_bytes([p0, p1, p2, p3]),
    )
}

impl Request {
    pub(super) fn command(self, voice: u8) -> Command {
        Command::Play {
            voice,
            clip: self.clip,
            bus: self.bus,
            looping: self.looping,
            positional: self.position.is_some(),
            position: self.position.unwrap_or(Vec3::ZERO),
            velocity: Vec3::ZERO,
            gain: 1.0,
        }
    }
}

impl Slot {
    pub(super) fn reserve(
        &self,
        bucket: &AudioBucket,
        index: usize,
        clip: u16,
        looping: bool,
        position: Option<Vec3>,
    ) -> Option<VoiceHandle> {
        if self.token.load(Ordering::Acquire) & STATE != FREE {
            return None;
        }
        let mut request = self.request.try_lock().ok()?;
        let prior = self.token.load(Ordering::Acquire);
        if prior & STATE != FREE {
            return None;
        }
        let generation = prior.checked_add(STATE + 1)?;
        *request = Some(Request {
            clip,
            looping,
            position,
            bus: bucket.bus(),
        });
        self.bucket.store(bucket.index, Ordering::Relaxed);
        self.mix.store(pack(1.0, 1.0), Ordering::Relaxed);
        self.token.store(generation | PENDING, Ordering::Release);
        Some(VoiceHandle {
            bucket: bucket.clone(),
            index,
            generation,
            clip,
            looping,
            spatial: position.is_some(),
        })
    }

    pub(super) fn collect(&self, position: &mut Option<Vec3>) -> Option<Request> {
        if matches!(self.token.load(Ordering::Acquire) & STATE, FREE | STOPPING) {
            return None;
        }
        let request = self.request.try_lock().ok()?;
        let token = self.token.load(Ordering::Acquire);
        let play = (*request)?;
        match token & STATE {
            PENDING => {
                self.token
                    .compare_exchange(
                        token,
                        (token & !STATE) | SUBMITTED,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    )
                    .ok()?;
                Some(play)
            }
            SUBMITTED | PLAYING => {
                *position = play.position.filter(|_| play.looping);
                None
            }
            _ => None,
        }
    }

    pub(super) fn reset(&self) {
        self.stop(self.token.load(Ordering::Acquire) & !STATE);
    }

    fn stop(&self, generation: u64) -> bool {
        self.token
            .try_update(Ordering::AcqRel, Ordering::Acquire, |token| {
                if token & !STATE != generation {
                    return None;
                }
                match token & STATE {
                    PENDING => Some(generation | FREE),
                    SUBMITTED | PLAYING => Some(generation | STOPPING),
                    _ => None,
                }
            })
            .is_ok()
    }

    pub(super) fn rollback(&self) {
        // The failed frame owns this claim. It never reached the device.
        let _ = self
            .token
            .try_update(Ordering::AcqRel, Ordering::Acquire, |token| {
                match token & STATE {
                    SUBMITTED => Some((token & !STATE) | PENDING),
                    STOPPING => Some(token & !STATE),
                    _ => None,
                }
            });
    }

    pub(super) fn parameters(&self) -> (usize, f32, f32, bool) {
        let token = self.token.load(Ordering::Acquire);
        let stopping = match token & STATE {
            SUBMITTED => self
                .token
                .compare_exchange(
                    token,
                    (token & !STATE) | PLAYING,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_err(),
            STOPPING => true,
            _ => false,
        };
        let (volume, pitch) = unpack(self.mix.load(Ordering::Relaxed));
        (
            self.bucket.load(Ordering::Relaxed),
            if stopping { 0.0 } else { volume },
            pitch,
            stopping,
        )
    }

    pub(super) fn finish(&self) {
        self.token.fetch_and(!STATE, Ordering::Release);
    }
}

/// A handle to one play. Clones share one voice. Dropping a handle lets the sound continue.
#[derive(Clone)]
pub struct VoiceHandle {
    bucket: AudioBucket,
    index: usize,
    generation: u64,
    clip: u16,
    looping: bool,
    spatial: bool,
}

impl VoiceHandle {
    fn slot(&self) -> &Slot {
        &self.bucket.live.slots[self.index]
    }

    #[must_use]
    pub fn bucket(&self) -> &AudioBucket {
        &self.bucket
    }

    #[must_use]
    pub fn clip(&self) -> u16 {
        self.clip
    }

    #[must_use]
    pub fn looping(&self) -> bool {
        self.looping
    }

    #[must_use]
    pub fn state(&self) -> PlaybackState {
        let token = self.slot().token.load(Ordering::Acquire);
        if self.bucket.live.closed.load(Ordering::Acquire) || token & !STATE != self.generation {
            return PlaybackState::Finished;
        }
        match token & STATE {
            PENDING | SUBMITTED => PlaybackState::Queued,
            PLAYING => PlaybackState::Playing,
            STOPPING => PlaybackState::Stopping,
            _ => PlaybackState::Finished,
        }
    }

    /// True from the first mixed buffer until a stop or natural completion.
    /// A muted or delayed voice is still playing.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.state() == PlaybackState::Playing
    }

    /// Return the target volume and playback speed, before bucket and master volume.
    #[must_use]
    pub fn settings(&self) -> Option<(f32, f32)> {
        let controls = unpack(self.slot().mix.load(Ordering::Acquire));
        (self.state() != PlaybackState::Finished).then_some(controls)
    }

    /// # Errors
    /// Returns an error for non-finite levels or values outside 0..=1,
    /// an ended voice or a concurrent edit.
    pub fn set_volume(&self, volume: f32) -> Result<(), AudioError> {
        self.adjust(Some(volume), None)
    }

    /// # Errors
    /// Accepts playback speed ratios from 0.125 to 8 on live voices.
    pub fn set_pitch(&self, pitch: f32) -> Result<(), AudioError> {
        self.adjust(None, Some(pitch))
    }

    /// Set both targets in one operation, for example after an RPM change.
    ///
    /// # Errors
    /// Rejects invalid levels or ratios, an ended voice or a concurrent edit.
    pub fn set_mix(&self, volume: f32, pitch: f32) -> Result<(), AudioError> {
        self.adjust(Some(volume), Some(pitch))
    }

    fn adjust(&self, volume: Option<f32>, pitch: Option<f32>) -> Result<(), AudioError> {
        let slot = self.slot();
        let _guard = slot.request.try_lock().map_err(|_| AudioError::Busy)?;
        self.check_live()?;
        let (level, ratio) = unpack(slot.mix.load(Ordering::Relaxed));
        let level = volume.unwrap_or(level);
        let ratio = pitch.unwrap_or(ratio);
        if !(0.0..=1.0).contains(&level) {
            return Err(AudioError::InvalidVolume);
        }
        if !(0.125..=8.0).contains(&ratio) {
            return Err(AudioError::InvalidPitch);
        }
        slot.mix.store(pack(level, ratio), Ordering::Release);
        Ok(())
    }

    fn check_live(&self) -> Result<(), AudioError> {
        match self.state() {
            PlaybackState::Queued | PlaybackState::Playing => Ok(()),
            PlaybackState::Stopping | PlaybackState::Finished => Err(AudioError::Finished),
        }
    }

    /// # Errors
    /// Only live spatial loops accept finite positions. Concurrent edits can return Busy.
    pub fn set_position(&self, position: Vec3) -> Result<(), AudioError> {
        if !self.looping || !self.spatial {
            return Err(AudioError::NotSpatialLoop);
        }
        if !position.length_squared().is_finite() {
            return Err(AudioError::InvalidPosition);
        }
        let mut request = self
            .slot()
            .request
            .try_lock()
            .map_err(|_| AudioError::Busy)?;
        self.check_live()?;
        request.as_mut().ok_or(AudioError::Finished)?.position = Some(position);
        Ok(())
    }

    /// Cancel an unsubmitted play or fade an active voice to silence. False if already stopped.
    #[must_use]
    pub fn stop(&self) -> bool {
        if self.bucket.live.closed.load(Ordering::Acquire) {
            return false;
        }
        self.slot().stop(self.generation)
    }
}
