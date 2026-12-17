//! Preview equipment on a parked vehicle. The game supplies the complete set
//! of poses. The editor only steps through them and interpolates the hinges.
use super::{number, Key, Mat4, Part, Path, Value, Vec3, World};
use genos_json::{array, float, int, object, string};
use genos_load::GltfScene;
use std::collections::HashMap;

struct Track {
    pivot: Mat4,
    parts: Vec<Part>,
    angles: Vec<Option<f32>>,
    current: Option<f32>,
}

pub(super) struct Group {
    key: Key,
    step: usize,
    tracks: Vec<Track>,
}

fn angles(spec: &Value) -> Result<Vec<Option<f32>>, String> {
    spec.get("degrees_z")
        .and_then(Value::as_array)
        .filter(|a| a.len() >= 2)
        .ok_or("vehicle poses need at least two degrees_z entries")?
        .iter()
        .map(|v| match v {
            Value::Null => Ok(None),
            _ => number(v)
                .filter(|a| a.abs() <= 360.)
                .map(Some)
                .ok_or_else(|| "degrees_z must be null or an angle from -360 to 360".to_owned()),
        })
        .collect()
}

fn attachment(
    spec: &Value,
    dir: &Path,
    world: &mut World,
    models: &mut HashMap<String, Vec<Part>>,
) -> Result<(Mat4, Vec<Part>), String> {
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
    let parts = if let Some(source) = models.get(file) {
        source.iter().map(|p| p.instance(world)).collect()
    } else {
        let gltf = genos_load::load_gltf_file(dir.join(file))
            .map_err(|e| format!("vehicle pose {file}: {e}"))?;
        let parts = Part::load(world, &gltf);
        models.insert(file.to_owned(), parts.clone());
        parts
    };
    Ok((Mat4::from_translation(at), parts))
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
        for group in groups
            .as_array()
            .ok_or("vehicle pose_groups must be an array")?
        {
            let key = group
                .get("key")
                .and_then(Value::as_str)
                .filter(|s| s.starts_with("key_"))
                .and_then(genos_input::parse)
                .ok_or("vehicle pose group needs a keyboard key")?;
            if result.iter().any(|g: &Self| g.key == key) {
                return Err(format!(
                    "duplicate vehicle pose key {}",
                    genos_input::name(key)
                ));
            }
            let step = group
                .get("start")
                .map_or(Some(0), Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("invalid vehicle pose start")?;
            let mut tracks = Vec::new();
            for spec in group
                .get("parts")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
                .ok_or("vehicle pose group needs parts")?
            {
                let angles = angles(spec)?;
                if tracks
                    .first()
                    .is_some_and(|t: &Track| t.angles.len() != angles.len())
                {
                    return Err("vehicle pose tracks need equal lengths".into());
                }
                let current = *angles.get(step).ok_or("vehicle pose start out of range")?;
                let (pivot, parts) = if let Some(node) = spec.get("node").and_then(Value::as_str) {
                    Part::take_node(world, body, node)
                        .ok_or_else(|| format!("vehicle pose needs body node {node}"))?
                } else {
                    attachment(spec, dir, world, &mut models)?
                };
                if parts.is_empty() {
                    return Err("empty vehicle pose model".into());
                }
                tracks.push(Track {
                    pivot,
                    parts,
                    angles,
                    current,
                });
            }
            result.push(Self { key, step, tracks });
        }
        Ok(result)
    }

    pub(super) fn advance(&mut self, pressed: impl Fn(Key) -> bool, reverse: bool, dt: f32) {
        if pressed(self.key) {
            let n = self.tracks[0].angles.len();
            self.step = (self.step + if reverse { n - 1 } else { 1 }) % n;
        }
        let mut moving = false;
        for t in &mut self.tracks {
            match (&mut t.current, t.angles[self.step]) {
                (Some(a), Some(goal)) => {
                    let limit = 180. * dt;
                    *a += (goal - *a).clamp(-limit, limit);
                    moving |= *a != goal;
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
                * Mat4::from_axis_angle(Vec3::Z, t.current.unwrap_or_default().to_radians());
            t.parts.iter().all(|part| {
                let Some(object) = world.objects.get_mut(part.index) else {
                    return false;
                };
                object.hidden = t.current.is_none();
                part.place(world, pose).is_some()
            })
        })
    }

    pub(super) fn readout(&self) -> Value {
        object([
            ("key", string(genos_input::name(self.key))),
            ("step", int(self.step as i64)),
            (
                "degrees_z",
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
mod tests {
    use super::*;
    fn group() -> Group {
        let track = |angles: Vec<Option<f32>>| Track {
            pivot: Mat4::IDENTITY,
            parts: vec![],
            current: angles[0],
            angles,
        };
        Group {
            key: Key::key_b,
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
    fn invalid_track_never_becomes_a_hidden_part() {
        for spec in [
            r#"{"degrees_z":[0,"off"]}"#,
            r#"{"degrees_z":[0,361]}"#,
            r#"{"degrees_z":[90]}"#,
        ] {
            assert!(angles(&genos_json::parse(spec).unwrap()).is_err());
        }
    }
}
