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
                    let _ = tx.send(Soundscape::open(Output::new(), &bank));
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
