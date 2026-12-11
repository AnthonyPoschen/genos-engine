//! Animation clips: keyframes on the rig, sampled the same way the pose check skins.

use std::collections::BTreeMap;

use genos_json::{array, float, object, string, Value};
use genos_meshcheck::skin::{skin_bone_palette_moved, skin_pose_moved_from, BonePosePalette, SkinPose};

use crate::Mesh;

/// A value per bone name: Euler degrees or an offset in metres.
pub type BoneValues<'a> = BTreeMap<&'a str, [f64; 3]>;

/// One key: `time` in seconds, `rotation` euler degrees (X then Y then Z)
/// about the bone's head, and `offset`, metres in the parent's frame that
/// move the head (and the children) after the turn. A clip that moves the
/// hips (the pelvis bob) keys `offset` on `pelvis`; most keys leave it zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub time: f64,
    pub rotation: [f64; 3],
    pub offset: [f64; 3],
}

impl Key {
    /// A turn with no move.
    #[must_use]
    pub fn turn(time: f64, rotation: [f64; 3]) -> Key {
        Key { time, rotation, offset: [0.0; 3] }
    }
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
        self.sample_clip_worn(name, time, wrap, &BTreeMap::new())
    }

    /// As [`Mesh::sample_clip`], with the slot shapes of the options `choices`
    /// equips (slot to option; a slot left out keeps its active option) on
    /// the rest positions before skinning.
    ///
    /// # Errors
    /// There is no clip of that name, or `time` is not finite.
    pub fn sample_clip_worn(&self, name: &str, time: f64, wrap: bool, choices: &BTreeMap<String, String>) -> Result<SkinPose, String> {
        if !time.is_finite() {
            return Err("the sample time is a finite number of seconds".into());
        }
        let clip = self
            .clips
            .get(name)
            .ok_or_else(|| format!("there is no clip {name:?}"))?;
        let at = sample_time(time, clip.duration, wrap);
        let (rotations, offsets) = clip.pose_at(at);
        let rest = self.worn_rest(&self.shape_weights(choices));
        Ok(skin_pose_moved_from(&self.model, &rest, &rotations, &offsets))
    }

    /// The keyed turns of `name` at `time` seconds (Euler degrees X then Y
    /// then Z per bone; a bone with no track is at rest), with the time held
    /// or wrapped as [`Mesh::sample_clip`] does.
    ///
    /// # Errors
    /// There is no clip of that name, or `time` is not finite.
    pub fn clip_turns(&self, name: &str, time: f64, wrap: bool) -> Result<BTreeMap<String, [f64; 3]>, String> {
        if !time.is_finite() {
            return Err("the sample time is a finite number of seconds".into());
        }
        let clip = self.clips.get(name).ok_or_else(|| format!("there is no clip {name:?}"))?;
        let (rotations, _) = clip.pose_at(sample_time(time, clip.duration, wrap));
        Ok(rotations.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }

    /// Sample `name` at `time` seconds and return only the per-bone dual quaternions
    /// and posed bone endpoints for GPU skinning (0 vertex iterations).
    ///
    /// # Errors
    /// There is no clip of that name, or `time` is not finite.
    pub fn sample_clip_palette(
        &self,
        name: &str,
        time: f64,
        wrap: bool,
    ) -> Result<BonePosePalette, String> {
        if !time.is_finite() {
            return Err("the sample time is a finite number of seconds".into());
        }
        let clip = self
            .clips
            .get(name)
            .ok_or_else(|| format!("there is no clip {name:?}"))?;
        let at = sample_time(time, clip.duration, wrap);
        let (rotations, offsets) = clip.pose_at(at);
        Ok(skin_bone_palette_moved(&self.model, &rotations, &offsets))
    }
}

impl Clip {
    /// Each track's rotation at `time` seconds (held at the ends), and the
    /// offsets of the tracks that move.
    #[must_use]
    pub fn pose_at(&self, time: f64) -> (BoneValues<'_>, BoneValues<'_>) {
        let rotations = self.tracks.iter().map(|t| (t.bone.as_str(), rotation_at(&t.keys, time))).collect();
        let offsets = self
            .tracks
            .iter()
            .filter(|t| t.moves())
            .map(|t| (t.bone.as_str(), offset_at(&t.keys, time)))
            .collect();
        (rotations, offsets)
    }
}

impl Track {
    /// True when a key moves the bone's head.
    #[must_use]
    pub fn moves(&self) -> bool {
        self.keys.iter().any(|k| k.offset.iter().any(|c| c.abs() > 0.0))
    }
}

impl Mesh {
    /// Every clip posed at each of its key times, named `clip@time`: the
    /// frames an animator set, which the layer check judges besides the
    /// one-bone stress poses.
    #[must_use]
    pub fn clip_frames(&self) -> Vec<(String, BTreeMap<u64, [f64; 3]>)> {
        let mut out = Vec::new();
        for clip in self.clips.values() {
            let mut times: Vec<f64> = clip
                .tracks
                .iter()
                .flat_map(|t| t.keys.iter().map(|k| k.time))
                .filter(|t| *t <= clip.duration)
                .collect();
            times.sort_by(f64::total_cmp);
            times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            for time in times {
                if let Ok(pose) = self.sample_clip(&clip.name, time, false) {
                    out.push((format!("{}@{time}", clip.name), pose.vertices));
                }
            }
        }
        out
    }
}

/// The clips as saved with the document.
pub(crate) fn clips_value(mesh: &Mesh) -> Value {
    array(
        mesh.clips
            .values()
            .map(|clip| {
                let tracks = clip
                    .tracks
                    .iter()
                    .map(|track| {
                        let keys = track
                            .keys
                            .iter()
                            .map(|key| {
                                let mut fields = vec![
                                    ("time", float(key.time)),
                                    ("rotation", array(key.rotation.iter().copied().map(float).collect())),
                                ];
                                if key.offset.iter().any(|c| c.abs() > 0.0) {
                                    fields.push(("offset", array(key.offset.iter().copied().map(float).collect())));
                                }
                                Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
                            })
                            .collect();
                        object([("bone", string(track.bone.clone())), ("keys", array(keys))])
                    })
                    .collect();
                object([
                    ("name", string(clip.name.clone())),
                    ("duration", float(clip.duration)),
                    ("tracks", array(tracks)),
                ])
            })
            .collect(),
    )
}

/// Read the saved clips back, checked as `set_clip` checks them. A document
/// saved before clips were kept has none.
///
/// # Errors
/// A clip that is malformed or names a bone the rig does not have.
pub(crate) fn clips_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    let Some(list) = value.get("clips").and_then(Value::as_array) else {
        return Ok(());
    };
    for clip in list {
        let name = clip.get("name").and_then(Value::as_str).ok_or("a saved clip needs a name")?;
        let duration = clip.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        let mut tracks = Vec::new();
        for track in clip.get("tracks").and_then(Value::as_array).map_or(&[][..], |t| t) {
            let bone = track.get("bone").and_then(Value::as_str).ok_or("a saved track needs a bone")?;
            let mut keys = Vec::new();
            for key in track.get("keys").and_then(Value::as_array).map_or(&[][..], |k| k) {
                let time = key.get("time").and_then(Value::as_f64).ok_or("a saved key needs a time")?;
                let r = key.get("rotation").and_then(Value::as_array).map_or(&[][..], |r| r);
                let axis = |i: usize| r.get(i).and_then(Value::as_f64).ok_or("a saved rotation is three numbers");
                keys.push(Key { time, rotation: [axis(0)?, axis(1)?, axis(2)?], offset: offset_of(key)? });
            }
            tracks.push(Track { bone: bone.to_owned(), keys });
        }
        mesh.set_clip(name, duration, tracks)?;
    }
    Ok(())
}

/// A key's optional `offset`: three metres, or zero when it is absent.
///
/// # Errors
/// `offset` is there and is not three numbers.
pub fn offset_of(key: &Value) -> Result<[f64; 3], String> {
    let Some(value) = key.get("offset") else {
        return Ok([0.0; 3]);
    };
    let o = value.as_array().filter(|o| o.len() == 3).ok_or("a key's offset is three numbers: metres x, y, z")?;
    let axis = |i: usize| o[i].as_f64().ok_or("a key's offset is three numbers: metres x, y, z");
    Ok([axis(0)?, axis(1)?, axis(2)?])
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
            if key.offset.iter().any(|c| !c.is_finite()) {
                return Err(format!("an offset on {} is three finite metres", track.bone));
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

/// The offset of a track's `keys` at `time` seconds: held before the first
/// key and after the last, linear between keys.
#[must_use]
pub fn offset_at(keys: &[Key], time: f64) -> [f64; 3] {
    let Some(first) = keys.first() else {
        return [0.0; 3];
    };
    if time <= first.time {
        return first.offset;
    }
    for pair in keys.windows(2) {
        if time <= pair[1].time {
            let span = pair[1].time - pair[0].time;
            let t = if span > 0.0 { (time - pair[0].time) / span } else { 0.0 };
            return [0, 1, 2].map(|i| pair[0].offset[i] + (pair[1].offset[i] - pair[0].offset[i]) * t);
        }
    }
    keys.last().map_or(first.offset, |k| k.offset)
}

/// The Euler rotation of a track's `keys` at `time` seconds: held before the
/// first key and after the last, linear in each angle between keys.
#[must_use]
pub fn rotation_at(keys: &[Key], time: f64) -> [f64; 3] {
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
