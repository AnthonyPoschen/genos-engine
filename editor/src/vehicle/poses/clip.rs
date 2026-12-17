//! A reversible clip on one attachment. Authored samples are equally spaced
//! in travel, with continuous angles so a spinning part can turn many times.
use super::{number, Key, Mat4, Value, Vec3};
use genos_json::{float, object, string};

struct Sample {
    at: f32,
    offset: Vec3,
    angle: f32,
    scale: Vec3,
}

impl Sample {
    fn parse(value: &Value, at: f32) -> Result<Self, String> {
        let Some([x, y, z, degrees, sx, sy, sz]) = value.as_array() else {
            return Err("pose sample needs [x,y,z,degrees_z,scale_x,scale_y,scale_z]".into());
        };
        let read = |v| number(v).ok_or("pose sample needs finite numbers");
        let scale = Vec3::new(read(sx)?, read(sy)?, read(sz)?);
        if scale.x <= 0. || scale.y <= 0. || scale.z <= 0. {
            return Err("pose sample scales must be positive".into());
        }
        Ok(Self {
            at,
            offset: Vec3::new(read(x)?, read(y)?, read(z)?),
            angle: read(degrees)?.to_radians(),
            scale,
        })
    }

    fn interpolate(&self, next: &Self, t: f32) -> Mat4 {
        Mat4::from_translation(self.offset.lerp(next.offset, t))
            * Mat4::from_axis_angle(Vec3::Z, self.angle + t * (next.angle - self.angle))
            * Mat4::from_scale(self.scale.lerp(next.scale, t))
    }
}

enum Channel {
    Reveal(f32),
    Motion(Vec<Sample>),
}

impl Channel {
    fn parse(spec: &Value) -> Result<Self, String> {
        if let Some(at) = spec.get("show_from") {
            return Ok(Self::Reveal(fraction(at)?));
        }
        let samples = spec
            .get("samples")
            .and_then(Value::as_array)
            .filter(|s| s.len() >= 2)
            .ok_or("pose channel needs show_from or at least two samples")?;
        let last = u16::try_from(samples.len() - 1).map_err(|_| "too many pose samples")?;
        let frames = samples
            .iter()
            .zip(0..=last)
            .map(|(v, i)| Sample::parse(v, f32::from(i) / f32::from(last)))
            .collect::<Result<_, _>>()?;
        Ok(Self::Motion(frames))
    }

    fn sample(&self, t: f32) -> Option<Mat4> {
        match self {
            Self::Reveal(at) => (t >= *at).then_some(Mat4::IDENTITY),
            Self::Motion(samples) => {
                let end = samples
                    .partition_point(|s| s.at < t)
                    .clamp(1, samples.len() - 1);
                let (a, b) = (&samples[end - 1], &samples[end]);
                Some(a.interpolate(b, (t - a.at) / (b.at - a.at)))
            }
        }
    }
}

fn fraction(v: &Value) -> Result<f32, String> {
    number(v)
        .filter(|t| (0.0..=1.).contains(t))
        .ok_or_else(|| "pose fraction must be in 0..=1".into())
}

pub(super) struct Clip {
    pub(super) key: Key,
    seconds: f32,
    time: f32,
    target: f32,
    channels: Vec<Channel>,
    bindings: Vec<Option<usize>>,
}

impl Clip {
    pub(super) fn load(spec: &Value, names: &[Option<String>]) -> Result<Self, String> {
        let key = super::keyboard_key(spec)?;
        let seconds = spec
            .get("seconds")
            .and_then(number)
            .filter(|s| *s > 0.)
            .ok_or("pose clip needs positive seconds")?;
        let time = spec.get("start").map_or(Ok(0.), fraction)?;
        let Some(Value::Object(nodes)) = spec.get("nodes") else {
            return Err("pose clip needs named nodes".into());
        };
        if nodes.is_empty() {
            return Err("empty pose clip".into());
        }
        let mut channels = Vec::new();
        let mut bindings = vec![None; names.len()];
        for (name, config) in nodes {
            let mut found = false;
            for (i, node) in names.iter().enumerate() {
                if node.as_ref() == Some(name) {
                    bindings[i] = Some(channels.len());
                    found = true;
                }
            }
            if !found {
                return Err(format!("pose clip needs attachment node {name}"));
            }
            channels.push(Channel::parse(config)?);
        }
        Ok(Self {
            key,
            seconds,
            time,
            target: time,
            channels,
            bindings,
        })
    }

    pub(super) fn advance(&mut self, toggle: bool, dt: f32) {
        if toggle {
            self.target = if self.target >= 0.5 { 0. } else { 1. };
        }
        let step = dt / self.seconds;
        self.time += (self.target - self.time).clamp(-step, step);
    }

    fn travel(&self) -> f32 {
        self.time * self.time * (3. - 2. * self.time)
    }

    pub(super) fn pose(&self, part: usize) -> Option<Mat4> {
        match self.bindings[part] {
            None => Some(Mat4::IDENTITY),
            Some(index) => self.channels[index].sample(self.travel()),
        }
    }

    pub(super) fn readout(&self) -> Value {
        object([
            ("key", string(genos_input::name(self.key))),
            ("time", float(self.time.into())),
            ("target", float(self.target.into())),
            ("travel", float(self.travel().into())),
        ])
    }
}
