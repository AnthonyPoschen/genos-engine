//! Animation clips: keyframes on the rig, sampled the same way the pose check skins.

use std::collections::BTreeMap;

use genos_meshcheck::skin::{skin_pose, SkinPose};

use crate::Mesh;

/// One rotation key: `time` in seconds, `rotation` euler degrees (X then Y then Z).
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub time: f64,
    pub rotation: [f64; 3],
}

/// The keys of one bone, in time order.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub bone: String,
    pub keys: Vec<Key>,
}

/// A named clip on the mesh. Kept with the document and undone with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub duration: f64,
    pub tracks: Vec<Track>,
}

impl Mesh {
    /// Add or replace a clip. `duration` 0 means the last key's time.
    ///
    /// # Errors
    /// The name is empty, a duration is negative or not finite, a track names a
    /// bone that is not on the mesh, a track has no keys, or a key's time is
    /// not finite or not in order.
    pub fn set_clip(
        &mut self,
        name: &str,
        duration: f64,
        tracks: Vec<Track>,
    ) -> Result<(), String> {
        let clip = build_clip(
            name,
            duration,
            tracks,
            &self.model.bones.iter().map(|b| b.name.as_str()).collect(),
        )?;
        self.clips.insert(clip.name.clone(), clip);
        Ok(())
    }

    /// Remove a clip by name.
    ///
    /// # Errors
    /// There is no clip of that name.
    pub fn remove_clip(&mut self, name: &str) -> Result<(), String> {
        self.clips
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| format!("there is no clip {name:?}"))
    }

    /// The clips, by name.
    #[must_use]
    pub fn clips(&self) -> Vec<&Clip> {
        self.clips.values().collect()
    }

    /// Sample `name` at `time` seconds. Time is held in `0..duration`, or wraps
    /// when `wrap` is true and duration is above zero. A bone with no track stays at rest.
    ///
    /// # Errors
    /// There is no clip of that name, or `time` is not finite.
    pub fn sample_clip(&self, name: &str, time: f64, wrap: bool) -> Result<SkinPose, String> {
        if !time.is_finite() {
            return Err("the sample time is a finite number of seconds".into());
        }
        let clip = self
            .clips
            .get(name)
            .ok_or_else(|| format!("there is no clip {name:?}"))?;
        let at = sample_time(time, clip.duration, wrap);
        let owned: BTreeMap<String, [f64; 3]> = clip
            .tracks
            .iter()
            .map(|track| (track.bone.clone(), rotation_at(&track.keys, at)))
            .collect();
        let rotations: BTreeMap<&str, [f64; 3]> = owned
            .iter()
            .map(|(bone, rotation)| (bone.as_str(), *rotation))
            .collect();
        Ok(skin_pose(&self.model, &rotations))
    }
}

fn build_clip(
    name: &str,
    duration: f64,
    tracks: Vec<Track>,
    bones: &std::collections::BTreeSet<&str>,
) -> Result<Clip, String> {
    if name.is_empty() {
        return Err("a clip needs a name".into());
    }
    if !duration.is_finite() || duration < 0.0 {
        return Err("the clip duration is a number of seconds, 0 or more".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut last: f64 = 0.0;
    for track in &tracks {
        if !bones.contains(track.bone.as_str()) {
            return Err(format!("bone {} does not exist", track.bone));
        }
        if !seen.insert(track.bone.as_str()) {
            return Err(format!("clip {name:?} repeats bone {}", track.bone));
        }
        if track.keys.is_empty() {
            return Err(format!("bone {} has no keys", track.bone));
        }
        let mut previous: Option<f64> = None;
        for key in &track.keys {
            if !key.time.is_finite() || key.time < 0.0 {
                return Err(format!(
                    "a key time on {} is a number of seconds, 0 or more",
                    track.bone
                ));
            }
            if key.rotation.iter().any(|c| !c.is_finite()) {
                return Err(format!(
                    "a rotation on {} is three finite degrees",
                    track.bone
                ));
            }
            if previous.is_some_and(|t| key.time <= t) {
                return Err(format!("keys on {} must be in increasing time", track.bone));
            }
            previous = Some(key.time);
            last = last.max(key.time);
        }
    }
    let duration = if duration > 0.0 { duration } else { last };
    Ok(Clip {
        name: name.to_owned(),
        duration,
        tracks,
    })
}

fn sample_time(time: f64, duration: f64, wrap: bool) -> f64 {
    if duration <= 0.0 {
        return 0.0;
    }
    if wrap {
        time.rem_euclid(duration)
    } else {
        time.clamp(0.0, duration)
    }
}

fn rotation_at(keys: &[Key], time: f64) -> [f64; 3] {
    let Some(first) = keys.first() else {
        return [0.0; 3];
    };
    if time <= first.time {
        return first.rotation;
    }
    let Some(last) = keys.last() else {
        return first.rotation;
    };
    if time >= last.time {
        return last.rotation;
    }
    for pair in keys.windows(2) {
        if time <= pair[1].time {
            let span = pair[1].time - pair[0].time;
            let t = if span > 0.0 {
                (time - pair[0].time) / span
            } else {
                0.0
            };
            return [
                pair[0].rotation[0] + (pair[1].rotation[0] - pair[0].rotation[0]) * t,
                pair[0].rotation[1] + (pair[1].rotation[1] - pair[0].rotation[1]) * t,
                pair[0].rotation[2] + (pair[1].rotation[2] - pair[0].rotation[2]) * t,
            ];
        }
    }
    last.rotation
}
