//! Preview equipment on a vehicle. The game supplies the complete set
//! of poses. Hinges and attachment clips animate in the vehicle frame.
mod clip;
use super::{number, Key, Mat4, Part, Path, Value, Vec3, World};
use clip::Clip;
use genos_json::{array, float, int, object, string};
use genos_load::GltfScene;
use std::collections::HashMap;

struct Track {
    pivot: Mat4,
    parts: Vec<Part>,
    angles: Vec<Option<f32>>,
    current: Option<f32>,
    clip: Option<Clip>,
}

pub(super) struct Group {
    key: Key,
    step: usize,
    tracks: Vec<Track>,
    axis: Axis,
    pub(super) while_driving: bool,
    sequence: Option<Sequence>,
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Z,
}

impl Axis {
    fn field(self) -> &'static str {
        match self {
            Self::X => "degrees_x",
            Self::Z => "degrees_z",
        }
    }

    fn vector(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Z => Vec3::Z,
        }
    }
}

fn flag(spec: &Value, key: &str) -> Result<bool, String> {
    spec.get(key)
        .map_or(Some(false), Value::as_bool)
        .ok_or_else(|| format!("vehicle pose {key} must be a boolean"))
}

struct Stage {
    start: f32,
    seconds: f32,
    from: f32,
    to: f32,
}

/// One clock keeps dependent hinges clear even when a toggle reverses them mid-swing.
#[derive(Default)]
struct Sequence {
    stages: Vec<Stage>,
    time: f32,
    duration: f32,
}

impl Sequence {
    fn push(&mut self, spec: &Value, angles: &[Option<f32>]) -> Result<(), String> {
        let [Some(from), Some(to)] = angles else {
            return Err("sequential hinges need two visible angles".into());
        };
        let seconds = super::positive(spec, "seconds")?;
        self.stages.push(Stage {
            start: self.duration,
            seconds,
            from: *from,
            to: *to,
        });
        self.duration += seconds;
        Ok(())
    }

    fn advance(&mut self, open: bool, dt: f32, tracks: &mut [Track]) {
        self.time = (self.time + if open { dt } else { -dt }).clamp(0., self.duration);
        for (track, stage) in tracks.iter_mut().zip(&self.stages) {
            let t = ((self.time - stage.start) / stage.seconds).clamp(0., 1.);
            track.current = Some(stage.from + (stage.to - stage.from) * t * t * (3. - 2. * t));
        }
    }
}

fn angles(spec: &Value, axis: Axis) -> Result<Vec<Option<f32>>, String> {
    if spec.get("degrees_x").is_some() && spec.get("degrees_z").is_some() {
        return Err("vehicle part needs a single hinge axis".into());
    }
    spec.get(axis.field())
        .and_then(Value::as_array)
        .filter(|a| a.len() >= 2)
        .ok_or_else(|| format!("vehicle poses need at least two {} entries", axis.field()))?
        .iter()
        .map(|v| {
            if matches!(v, Value::Null) {
                return Ok(None);
            }
            number(v)
                .filter(|a| a.abs() <= 360.)
                .map(Some)
                .ok_or_else(|| {
                    format!("{} must be null or an angle from -360 to 360", axis.field())
                })
        })
        .collect()
}

fn keyboard_key(spec: &Value) -> Result<Key, String> {
    spec.get("key")
        .and_then(Value::as_str)
        .filter(|s| s.starts_with("key_"))
        .and_then(genos_input::parse)
        .ok_or_else(|| "vehicle pose needs a keyboard key".into())
}

struct Model {
    parts: Vec<Part>,
    names: Vec<Option<String>>,
}

fn attachment(
    spec: &Value,
    dir: &Path,
    world: &mut World,
    models: &mut HashMap<String, Model>,
) -> Result<(Mat4, Vec<Part>, Option<Clip>), String> {
    let file = spec
        .get("model")
        .and_then(Value::as_str)
        .ok_or("vehicle pose needs a node or model")?;
    let at = match spec.get("at").and_then(Value::as_array) {
        Some([x, y, z]) => number(x)
            .zip(number(y))
            .zip(number(z))
            .map(|((x, y), z)| Vec3::new(x, y, z)),
        _ => None,
    }
    .ok_or("vehicle pose needs at in metres [x,y,z]")?;
    let yaw = spec
        .get("yaw_degrees")
        .map_or(Some(0.), number)
        .ok_or("attachment yaw_degrees must be finite")?;
    let pivot = Mat4::from_translation(at) * Mat4::from_axis_angle(Vec3::Y, yaw.to_radians());
    let parts = if let Some(source) = models.get(file) {
        source.parts.iter().map(|p| p.instance(world)).collect()
    } else {
        let gltf = genos_load::load_gltf_file(dir.join(file))
            .map_err(|e| format!("vehicle pose {file}: {e}"))?;
        let (parts, names): (Vec<_>, Vec<_>) = world
            .add_gltf_instances(&gltf, &Mat4::IDENTITY.cols, false)
            .filter_map(|(i, obj)| {
                Some((Part::get(world, obj)?, gltf.instances[i].node_name.clone()))
            })
            .unzip();
        models.insert(
            file.to_owned(),
            Model {
                parts: parts.clone(),
                names,
            },
        );
        parts
    };
    let clip = spec
        .get("clip")
        .map(|c| Clip::load(c, &models[file].names))
        .transpose()?;
    Ok((pivot, parts, clip))
}

impl Group {
    pub(super) fn load(
        command: &Value,
        dir: &Path,
        body: &mut GltfScene,
        world: &mut World,
    ) -> Result<Vec<Self>, String> {
        let Some(groups) = command.get("pose_groups") else {
            return Ok(Vec::new());
        };
        let mut result = Vec::new();
        let mut models = HashMap::new();
        let mut keys = Vec::new();
        for group in groups
            .as_array()
            .ok_or("vehicle pose_groups must be an array")?
        {
            result.push(Self::load_group(
                group,
                dir,
                body,
                world,
                &mut models,
                &mut keys,
            )?);
        }
        Ok(result)
    }

    fn load_group(
        group: &Value,
        dir: &Path,
        body: &mut GltfScene,
        world: &mut World,
        models: &mut HashMap<String, Model>,
        keys: &mut Vec<Key>,
    ) -> Result<Self, String> {
        let key = keyboard_key(group)?;
        if keys.contains(&key) {
            return Err(format!(
                "duplicate vehicle pose key {}",
                genos_input::name(key)
            ));
        }
        keys.push(key);
        let step = group
            .get("start")
            .map_or(Some(0), Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("invalid vehicle pose start")?;
        let mut tracks = Vec::new();
        let specs = group
            .get("parts")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .ok_or("vehicle pose group needs parts")?;
        let axis = if specs[0].get("degrees_x").is_some() {
            Axis::X
        } else {
            Axis::Z
        };
        let mut sequence = flag(group, "sequential")?.then(Sequence::default);
        for spec in specs {
            let angles = angles(spec, axis)?;
            if tracks
                .first()
                .is_some_and(|t: &Track| t.angles.len() != angles.len())
            {
                return Err("vehicle pose tracks need equal lengths".into());
            }
            let current = *angles.get(step).ok_or("vehicle pose start out of range")?;
            let (pivot, parts, clip) = if let Some(node) = spec.get("node").and_then(Value::as_str)
            {
                if spec.get("clip").is_some() {
                    return Err("pose clips require an attachment model".into());
                }
                let optional = flag(spec, "optional")?;
                let Some((pivot, parts)) = Part::take_node(world, body, node) else {
                    if optional {
                        continue;
                    }
                    return Err(format!("vehicle pose needs body node {node}"));
                };
                (pivot, parts, None)
            } else {
                attachment(spec, dir, world, models)?
            };
            if let Some(c) = &clip {
                if keys.contains(&c.key) {
                    return Err(format!(
                        "duplicate vehicle pose key {}",
                        genos_input::name(c.key)
                    ));
                }
                keys.push(c.key);
            }
            if parts.is_empty() {
                return Err("empty vehicle pose model".into());
            }
            if let Some(sequence) = &mut sequence {
                sequence.push(spec, &angles)?;
            }
            tracks.push(Track {
                pivot,
                parts,
                angles,
                current,
                clip,
            });
        }
        if tracks.is_empty() {
            return Err("vehicle pose group needs at least one fitted part".into());
        }
        if let Some(sequence) = &mut sequence {
            if step == 1 {
                sequence.time = sequence.duration;
            }
        }
        let while_driving = flag(group, "while_driving")?;
        Ok(Self {
            key,
            step,
            tracks,
            axis,
            while_driving,
            sequence,
        })
    }

    pub(super) fn step_for(&self, key: Key) -> Option<usize> {
        (self.key == key).then_some(self.step)
    }

    pub(super) fn moving(&self) -> bool {
        if let Some(sequence) = &self.sequence {
            return if self.step == 1 {
                sequence.time < sequence.duration
            } else {
                sequence.time > 0.
            };
        }
        self.tracks
            .iter()
            .any(|track| track.current != track.angles[self.step])
    }

    pub(super) fn cycle(&mut self, reverse: bool) {
        let n = self.tracks[0].angles.len();
        self.step = (self.step + if reverse { n - 1 } else { 1 }) % n;
    }

    pub(super) fn advance(&mut self, pressed: impl Fn(Key) -> bool, reverse: bool, dt: f32) {
        if pressed(self.key) {
            self.cycle(reverse);
        }
        if let Some(sequence) = &mut self.sequence {
            sequence.advance(self.step == 1, dt, &mut self.tracks);
        } else {
            self.move_together(dt);
        }
        for t in &mut self.tracks {
            if let (Some(_), Some(clip)) = (t.current, &mut t.clip) {
                clip.advance(pressed(clip.key), dt);
            }
        }
    }

    fn move_together(&mut self, dt: f32) {
        let mut moving = false;
        for t in &mut self.tracks {
            match (&mut t.current, t.angles[self.step]) {
                (Some(a), Some(goal)) => {
                    let limit = 180. * dt;
                    let remaining = goal - *a;
                    moving |= remaining.abs() > limit;
                    *a += remaining.clamp(-limit, limit);
                }
                (_, None) => t.current = None,
                _ => (),
            }
        }
        // New attachments appear only after the hinges have cleared them.
        if !moving {
            for t in &mut self.tracks {
                t.current = t.angles[self.step];
            }
        }
    }

    pub(super) fn place(&self, body: Mat4, world: &mut World) -> bool {
        self.tracks.iter().all(|t| {
            let pose = body
                * t.pivot
                * Mat4::from_axis_angle(
                    self.axis.vector(),
                    t.current.unwrap_or_default().to_radians(),
                );
            t.parts.iter().enumerate().all(|(i, part)| {
                let Some(object) = world.objects.get_mut(part.index) else {
                    return false;
                };
                let local = t.current.and_then(|_| match &t.clip {
                    None => Some(pose),
                    Some(clip) => clip.pose(i).map(|offset| pose * offset),
                });
                object.hidden = local.is_none();
                local.is_none_or(|matrix| part.place(world, matrix).is_some())
            })
        })
    }

    pub(super) fn readout(&self) -> Value {
        object([
            ("key", string(genos_input::name(self.key))),
            ("step", int(i64::try_from(self.step).unwrap_or(i64::MAX))),
            ("while_driving", genos_json::bool(self.while_driving)),
            (
                "clips",
                array(
                    self.tracks
                        .iter()
                        .filter_map(|t| t.clip.as_ref().map(Clip::readout))
                        .collect(),
                ),
            ),
            (
                self.axis.field(),
                array(
                    self.tracks
                        .iter()
                        .map(|t| t.current.map_or(Value::Null, |a| float(f64::from(a))))
                        .collect(),
                ),
            ),
        ])
    }
}

#[cfg(test)]
mod hinges;

#[cfg(test)]
mod tests {
    use super::*;
    fn group() -> Group {
        let track = |angles: Vec<Option<f32>>| Track {
            pivot: Mat4::IDENTITY,
            parts: vec![],
            current: angles[0],
            clip: None,
            angles,
        };
        Group {
            key: Key::key_b,
            axis: Axis::Z,
            sequence: None,
            while_driving: false,
            step: 0,
            tracks: vec![
                track(vec![Some(0.), Some(90.), Some(90.)]),
                track(vec![Some(0.), Some(0.), Some(-90.)]),
                track(vec![None, Some(0.), Some(0.)]),
            ],
        }
    }

    #[test]
    fn attachments_wait_for_hinges_and_disappear_before_they_return() {
        let mut g = group();
        g.advance(|k| k == Key::key_b, false, 0.25);
        assert_eq!(g.tracks[0].current, Some(45.));
        assert_eq!(g.tracks[2].current, None);
        g.advance(|_| false, false, 0.25);
        assert_eq!(g.tracks[2].current, Some(0.));
        g.advance(|_| true, true, 0.1);
        assert_eq!(g.tracks[0].current, Some(72.));
        assert_eq!(g.tracks[2].current, None);
        g.advance(|_| true, true, 0.5);
        assert_eq!(g.tracks[0].current, Some(90.));
        assert_eq!(g.tracks[1].current, Some(-90.));
        assert_eq!(g.tracks[2].current, Some(0.));
        g.advance(|_| true, false, 1.);
        assert_eq!(g.readout().get("step"), Some(&int(0)));
    }

    #[test]
    fn invalid_track_never_becomes_a_hidden_part() -> Result<(), String> {
        for spec in [
            r#"{"degrees_z":[0,"off"]}"#,
            r#"{"degrees_z":[0,361]}"#,
            r#"{"degrees_z":[90]}"#,
        ] {
            assert!(angles(&genos_json::parse(spec)?, Axis::Z).is_err());
        }
        Ok(())
    }

    #[test]
    fn clips_reverse_in_place_and_pause_while_detached() -> Result<(), String> {
        let spec = genos_json::parse(
            r#"{"key":"key_t","seconds":1,"nodes":{
            "moving":{"samples":[[0,0,0,0,1,1,1],[0,-1,0,720,0.5,0.5,1]]},
            "panel":{"show_from":0.4}
        }}"#,
        )?;
        let names = [Some("moving".to_owned()), Some("panel".to_owned())];
        assert!(Clip::load(&spec, &names[..1]).is_err());
        let mut g = group();
        g.tracks[2].clip = Some(Clip::load(&spec, &names)?);
        let pose = |g: &Group, index| g.tracks[2].clip.as_ref().and_then(|c| c.pose(index));
        g.advance(|k| k == Key::key_t, false, 1.);
        g.advance(|k| k == Key::key_b, false, 1.);
        assert!(pose(&g, 1).is_none());
        g.advance(|k| k == Key::key_t, false, 0.5);
        let mid = pose(&g, 0).ok_or("missing halfway transform")?;
        assert!((mid.cols[13] + 0.5).abs() < 1e-5 && (mid.cols[0] - 0.75).abs() < 1e-5);
        assert!(pose(&g, 1).is_some());
        g.advance(|k| k == Key::key_b, true, 1.);
        g.advance(|k| k == Key::key_t, false, 1.);
        assert_eq!(pose(&g, 0).map(|m| m.cols), Some(mid.cols));
        // A newly fitted attachment must wait for the hinge to clear.
        g.advance(|k| k == Key::key_b, false, 0.25);
        assert_eq!(g.tracks[2].current, None);
        assert_eq!(pose(&g, 0).map(|m| m.cols), Some(mid.cols));
        g.advance(|k| k == Key::key_t, false, 0.25);
        assert_eq!(g.tracks[2].current, Some(0.));
        let returning = pose(&g, 0).ok_or("missing return transform")?;
        assert!((-0.5..0.).contains(&returning.cols[13]));
        assert!(returning.cols[0] < 0. && pose(&g, 1).is_none());
        g.advance(|_| false, false, 1.);
        assert_eq!(pose(&g, 0).map(|m| m.cols), Some(Mat4::IDENTITY.cols));
        Ok(())
    }
}
