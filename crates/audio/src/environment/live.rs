use super::{Environment, Soundscape};
#[cfg(target_os = "linux")]
use crate::AlsaDevice as Output;
#[cfg(target_os = "macos")]
use crate::CoreAudioDevice as Output;
#[cfg(target_os = "windows")]
use crate::WasapiDevice as Output;
use crate::{AudioError, SpatialFrame};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// Open the device and decode the bank off the caller's thread, on first use.
pub struct LiveAudio {
    bank: PathBuf,
    loading: Option<Receiver<Result<Soundscape, String>>>,
    playing: Option<Soundscape>,
    muted: Cell<bool>,
    failed: bool,
}

impl LiveAudio {
    /// Without an explicit bank, projects opt in by supplying assets/audio.json.
    #[must_use]
    pub fn project(explicit: Option<&Path>) -> Option<Self> {
        let path = explicit.unwrap_or_else(|| Path::new(super::DEFAULT_BANK));
        if explicit.is_none() && !path.is_file() {
            return None;
        }
        Some(Self {
            bank: path.to_path_buf(),
            loading: None,
            playing: None,
            muted: Cell::new(false),
            failed: false,
        })
    }

    /// Apply the current frame's listener filter when the project bank is ready.
    pub fn set_muffle(&self, amount: f32) {
        if let Some(sound) = &self.playing {
            sound.audio().set_muffle(amount);
        }
    }

    pub fn mute(&self, muted: bool) {
        self.muted.set(muted);
        if let Some(sound) = &self.playing {
            sound.audio().master().mute(muted);
        }
    }

    pub fn update(&mut self, generation: u64, dt: f32, frame: SpatialFrame, env: Environment) {
        self.update_with_gain(generation, dt, frame, env, 1.0);
    }

    /// Set the environment mix's linear amplitude before submitting its sources,
    /// including the first frame after the asynchronous bank load. Muting is separate.
    pub fn update_with_gain(
        &mut self,
        generation: u64,
        dt: f32,
        frame: SpatialFrame,
        env: Environment,
        gain: f32,
    ) {
        if self.failed {
            return;
        }
        if let Some(rx) = &self.loading {
            let result = match rx.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("audio loader stopped".into()),
            };
            self.loading = None;
            match result {
                Ok(sound) => {
                    sound.audio().master().mute(self.muted.get());
                    self.playing = Some(sound);
                }
                Err(reason) => {
                    self.fail(&reason);
                    return;
                }
            }
        }
        if let Some(sound) = &mut self.playing {
            let level = if gain.is_finite() {
                gain.clamp(0.0, 1.0)
            } else {
                0.0
            };
            if let Err(reason) = sound.audio().master().set(level) {
                self.fail(&reason.to_string());
                return;
            }
            match sound.update(generation, dt, frame, env) {
                Ok(()) | Err(AudioError::Busy) => {}
                Err(reason) => eprintln!("audio update: {reason}"),
            }
        } else if env.drive.is_some()
            || env.boat.is_some()
            || env.shore.is_some()
            || env.tree.is_some_and(|t| t.wind_mps > 4.0)
        {
            let bank = self.bank.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            self.loading = Some(rx);
            if let Err(e) = std::thread::Builder::new()
                .name("genos-audio-load".into())
                .spawn(move || {
                    let result = if crate::output::shared_environment() {
                        Soundscape::open(crate::output::SharedOutput::default(), &bank)
                    } else {
                        Soundscape::open(Output::new(), &bank)
                    };
                    let _ = tx.send(result);
                })
            {
                self.fail(&e.to_string());
            }
        }
    }

    fn fail(&mut self, reason: &str) {
        self.failed = true;
        eprintln!("field audio unavailable: {reason}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{start_audio, Bus, Listener, NullDevice, Vec3};

    #[test]
    fn environment_level_applies_on_load_and_preserves_mute() -> Result<(), String> {
        let audio = start_audio(NullDevice, vec![], &[("wind", Bus::World)])?;
        let mut live =
            LiveAudio::project(Some(Path::new("unused"))).ok_or("missing project audio")?;
        let (tx, rx) = mpsc::sync_channel(1);
        live.loading = Some(rx);
        live.mute(true);
        tx.send(Ok(Soundscape::new((
            audio,
            super::super::bank::Layout::default(),
        ))))
        .map_err(|e| e.to_string())?;
        let frame = || {
            SpatialFrame::new(
                Listener {
                    position: Vec3::ZERO,
                    facing: Vec3::Z,
                    velocity: Vec3::ZERO,
                },
                Vec::new(),
                Vec::new(),
            )
        };
        for gain in [0.25_f32, 0.0, 1.0] {
            live.update_with_gain(1, 0.016, frame(), Environment::default(), gain);
            let master = live
                .playing
                .as_ref()
                .ok_or("audio did not load")?
                .audio()
                .master();
            assert_eq!(master.level().to_bits(), gain.to_bits());
            assert!(master.muted());
        }
        Ok(())
    }
}
