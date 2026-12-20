//! Keep each recording paired with its mixer bucket and its resident clip ID.

use crate::{
    start_audio, AudioError, Bus, DevicePath, GameAudio, PlaybackState, Vec3, VoiceHandle,
};
use genos_json::Value;
use genos_load::{load_pcm, FileSource};
use genos_math::f32_from_f64;
use std::path::{Component, Path};

const BUCKETS: &[(&str, Bus)] = &[
    ("engine", Bus::World),
    ("cab", Bus::World),
    ("wind", Bus::World),
    ("trees", Bus::World),
    ("water", Bus::World),
    ("outboard", Bus::World),
    ("propeller", Bus::World),
];

macro_rules! recordings {
    ($($sound:ident: $name:literal => $bucket:literal),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq)]
        #[repr(usize)]
        pub(super) enum Clip { $($sound),+ }
        impl Clip {
            #[expect(clippy::as_conversions, reason = "repr(usize) indexes the role table declared here")]
            const fn index(self) -> usize { self as usize }

            const fn bucket(self) -> &'static str {
                match self { $(Self::$sound => $bucket),+ }
            }
        }
        const ROLES: &[&str] = &[$($name),+];
    };
}

recordings! {
    Fan: "fan" => "engine", Run: "run" => "engine", Start: "start" => "engine", Release: "release" => "engine",
    Crank: "crank" => "engine", Starter: "starter" => "engine", Idle: "idle" => "engine",
    Rev: "rev" => "engine", Load: "load" => "engine",
    Stop: "stop" => "engine", Cab: "cab" => "cab", Glass: "glass" => "wind",
    Leaves: "leaves" => "trees", Creak: "creak" => "trees",
    Waves: "waves" => "water", River: "river" => "water", Wash: "wash" => "water",
    Outboard: "outboard" => "outboard", Power: "power" => "outboard", Prop: "prop" => "propeller",
}

#[derive(Clone, Copy, Default)]
pub(super) struct Layout {
    ids: [Option<u16>; ROLES.len()],
    pub rpm: Option<[f32; 3]>,
    pub correlation: [f32; 2],
}

fn numbers<const N: usize>(config: &Value, key: &str) -> Result<[f32; N], String> {
    let values = config
        .get(key)
        .and_then(Value::as_array)
        .filter(|v| v.len() == N)
        .ok_or_else(|| format!("expected {N} values in {key}"))?;
    let mut result = [0.0; N];
    for (out, item) in result.iter_mut().zip(values) {
        *out = f32_from_f64(item.as_f64().ok_or_else(|| format!("invalid {key}"))?);
    }
    Ok(result)
}

pub(super) fn open(
    device: impl DevicePath + 'static,
    path: &Path,
) -> Result<(GameAudio, Layout), String> {
    let config = genos_json::parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)?;
    let Some(Value::Object(files)) = config.get("clips") else {
        return Err("expected a clips object".into());
    };
    if files.is_empty() {
        return Err("empty clips object".into());
    }
    let optional = match config.get("optional_clips") {
        Some(Value::Object(entries)) => entries.as_slice(),
        None => &[],
        Some(_) => return Err("expected an optional_clips object".into()),
    };
    let mut layout = Layout::default();
    let mut clips = Vec::with_capacity(files.len() + optional.len());
    for (index, (name, value)) in files.iter().chain(optional).enumerate() {
        let Some(slot) = ROLES.iter().position(|role| role == name) else {
            if index >= files.len() {
                continue;
            }
            return Err(format!("unknown sound role {name}"));
        };
        if layout.ids[slot].is_some() {
            return Err(format!("duplicate sound role {name}"));
        }
        let file = Path::new(
            value
                .as_str()
                .ok_or_else(|| format!("expected a WAV path for {name}"))?,
        );
        if file.as_os_str().is_empty()
            || file
                .components()
                .any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
        {
            return Err(format!(
                "{name} needs a relative path inside the bank directory"
            ));
        }
        let wav = path.with_file_name(file);
        let pcm = load_pcm(&FileSource::new(&wav))
            .map_err(|e| format!("{name} ({}): {e}", wav.display()))?;
        layout.ids[slot] = Some(u16::try_from(clips.len()).map_err(|e| e.to_string())?);
        clips.push(pcm);
    }
    let running =
        [Clip::Idle, Clip::Rev, Clip::Load].map(|role| layout.ids[role.index()].is_some());
    if running.contains(&true) {
        if running.contains(&false) {
            return Err("running engine needs idle, rev and load together".into());
        }
        let rpm = numbers::<3>(&config, "rpm")?;
        if !(0.0 < rpm[0] && rpm[0] < rpm[1] && rpm[1] < rpm[2] && rpm[2].is_finite()) {
            return Err("rpm must list three increasing positive reference speeds".into());
        }
        layout.rpm = Some(rpm);
        layout.correlation = numbers(&config, "correlation")?;
        if layout.correlation.iter().any(|c| !(0.0..=1.0).contains(c)) {
            return Err("correlation must be in 0..=1".into());
        }
    }
    Ok((start_audio(device, clips, BUCKETS)?, layout))
}

#[derive(Default)]
pub(super) struct Voices {
    pub layout: Layout,
    slots: [Option<VoiceHandle>; ROLES.len()],
    active: [bool; ROLES.len()],
}

impl Voices {
    pub fn sound(
        &mut self,
        audio: &GameAudio,
        clip: Clip,
        at: Option<Vec3>,
        gain: f32,
        pitch: f32,
    ) -> Result<(), AudioError> {
        // Keep the three engine loops on the same crank angle through
        // crossfades. Starting a muted layer later would reset its phase.
        if gain <= 0.0001 && !matches!(clip, Clip::Idle | Clip::Rev | Clip::Load) {
            return Ok(());
        }
        let index = clip.index();
        let Some(id) = self.layout.ids[index] else {
            return Ok(());
        };
        let slot = &mut self.slots[index];
        if let Some(voice) = slot
            .as_ref()
            .filter(|v| v.state() != PlaybackState::Finished)
        {
            if let Some(position) = at {
                voice.set_position(position)?;
            }
        } else {
            let bucket = audio.bucket(clip.bucket()).ok_or(AudioError::UnknownClip)?;
            *slot = Some(if let Some(p) = at {
                bucket.play_loop_at(id, p)?
            } else {
                bucket.play_loop(id)?
            });
        }
        self.active[index] = true;
        slot.as_ref()
            .ok_or(AudioError::Finished)?
            .set_mix(gain.min(1.0), pitch)
    }

    pub fn trigger(
        &mut self,
        audio: &GameAudio,
        clip: Clip,
        at: Vec3,
        gain: f32,
        pitch: f32,
    ) -> Result<(), AudioError> {
        let index = clip.index();
        let Some(id) = self.layout.ids[index] else {
            return Ok(());
        };
        self.stop(clip);
        let voice = audio
            .bucket(clip.bucket())
            .ok_or(AudioError::UnknownClip)?
            .play_at(id, at)?;
        voice.set_mix(gain, pitch)?;
        self.slots[index] = Some(voice);
        Ok(())
    }

    pub fn stop(&mut self, clip: Clip) {
        if let Some(voice) = self.slots[clip.index()].take() {
            let _ = voice.stop();
        }
    }

    pub fn finish(&mut self) {
        for (slot, active) in self.slots.iter_mut().zip(&mut self.active) {
            if !*active && slot.as_ref().is_some_and(VoiceHandle::looping) {
                if let Some(voice) = slot.take() {
                    let _ = voice.stop();
                }
            }
            *active = false;
        }
    }
}

#[cfg(test)]
pub(super) fn fixture(device: impl DevicePath + 'static) -> Result<(GameAudio, Layout), String> {
    // Tests must run in an LFS pointer checkout too.
    let clips = ROLES
        .iter()
        .map(|&name| genos_load::Pcm {
            sample_rate: 48_000,
            channels: 1,
            // Distinct DC levels let the stepped mixer identify the running
            // loop from its output even without any game files.
            samples: vec![
                match name {
                    "rev" => -8000,
                    "load" => 4000,
                    _ => 10_000,
                };
                480
            ],
        })
        .collect();
    let layout = Layout {
        ids: std::array::from_fn(|index| u16::try_from(index).ok()),
        rpm: Some([620.0, 920.0, 1380.0]),
        correlation: [0.28, 0.56],
    };
    Ok((start_audio(device, clips, BUCKETS)?, layout))
}
