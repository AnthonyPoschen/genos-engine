//! Non-destructive grades in map metres, applied in ascending priority order.
use crate::collision::Surface;
use genos_json::{array, encode, float, int, object, parse, string, Value};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grades {
    pub modifiers: Vec<Modifier>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    pub id: String,
    pub points: Vec<[f32; 2]>,
    pub height: f32,
    pub relative: bool,
    pub slope: [f32; 2],
    pub falloff: f32,
    pub spacing: f32,
    pub priority: i32,
    pub surface: Option<Surface>,
    pub follow: Option<(String, [f32; 3])>,
    pub color: Option<[u8; 3]>,
}

impl Default for Modifier {
    fn default() -> Self {
        Self {
            id: String::new(),
            points: Vec::new(),
            height: 0.,
            relative: false,
            slope: [0.; 2],
            falloff: 2.,
            spacing: 0.3125,
            priority: 0,
            surface: None,
            follow: None,
            color: None,
        }
    }
}

fn number(v: &Value) -> Result<f32, String> {
    v.as_f64()
        .map(genos_math::f32_from_f64)
        .filter(|n| n.is_finite())
        .ok_or_else(|| "expected finite number".into())
}
fn pair(v: &Value) -> Result<[f32; 2], String> {
    let Some([x, z]) = v.as_array() else {
        return Err("expected [x,z]".into());
    };
    Ok([number(x)?, number(z)?])
}

impl Modifier {
    /// # Errors
    /// Returns an error if a required field is missing, a field has the wrong
    /// type or value, or the modifier fails validation.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let get = |key: &str| v.get(key).ok_or_else(|| format!("missing grade {key}"));
        let mut m = Self {
            id: get("id")?.as_str().ok_or("expected grade name")?.into(),
            height: number(get("height")?)?,
            points: get("points")?
                .as_array()
                .ok_or("expected polygon")?
                .iter()
                .map(pair)
                .collect::<Result<_, _>>()?,
            ..Self::default()
        };
        if let Some(value) = v.get("relative") {
            m.relative = value.as_bool().ok_or("expected relative boolean")?;
        }
        if let Some(s) = v.get("slope") {
            m.slope = pair(s)?;
        }
        if let Some(s) = v.get("spacing") {
            m.spacing = number(s)?;
        }
        if let Some(s) = v.get("falloff") {
            m.falloff = number(s)?;
        }
        if let Some(s) = v.get("priority") {
            m.priority = s
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or("invalid priority")?;
        }
        if let Some(s) = v.get("color").filter(|s| !s.is_null()) {
            let Some([r, g, b]) = s.as_array() else {
                return Err("expected RGB bytes".into());
            };
            let byte = |v: &Value| {
                v.as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or("invalid color")
            };
            m.color = Some([byte(r)?, byte(g)?, byte(b)?]);
        }
        if let Some(value) = v.get("surface").filter(|s| !s.is_null()) {
            m.surface = Some(
                value
                    .as_str()
                    .and_then(Surface::label)
                    .ok_or("unknown terrain surface")?,
            );
        }
        if let Some(value) = v.get("follow").filter(|s| !s.is_null()) {
            let source = value
                .get("source")
                .and_then(Value::as_str)
                .ok_or("expected terrain child source")?;
            let Some([x, y, z]) = value.get("anchor").and_then(Value::as_array) else {
                return Err("expected model anchor [x,y,z]".into());
            };
            m.follow = Some((source.into(), [number(x)?, number(y)?, number(z)?]));
        }
        m.validate()?;
        Ok(m)
    }

    /// # Errors
    /// Rejects a blank ID, an invalid polygon or anchor, non-finite values,
    /// negative falloff or spacing below 0.078125 metres. A relative grade
    /// cannot specify a surface or follow a model.
    pub fn validate(&self) -> Result<(), String> {
        if self.relative && (self.surface.is_some() || self.follow.is_some()) {
            return Err(
                "relative offsets inherit the underlying surface and cannot follow a model".into(),
            );
        }
        if self.follow.as_ref().is_some_and(|(id, a)| {
            !id.starts_with("terrain-child:") || a.iter().any(|v| !v.is_finite())
        }) {
            return Err("invalid terrain child anchor".into());
        }
        if self.id.trim().is_empty()
            || !(3..=4096).contains(&self.points.len())
            || !self
                .points
                .iter()
                .flatten()
                .chain(&self.slope)
                .chain([&self.height, &self.spacing, &self.falloff])
                .all(|v| v.is_finite())
            || self.falloff < 0.
            || self.spacing < 0.078_125
        {
            return Err(format!("invalid grade {:?}: need id, polygon, finite plane, spacing >= 0.078125 and nonnegative falloff",self.id));
        }
        let [x, z] = self.points[0];
        let area: f64 = self
            .points
            .windows(2)
            .map(|p| {
                f64::from(p[0][0] - x) * f64::from(p[1][1] - z)
                    - f64::from(p[0][1] - z) * f64::from(p[1][0] - x)
            })
            .sum();
        if area.abs() < 1e-6 {
            return Err(format!("empty polygon for {}", self.id));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        let num = |v: f32| float(f64::from(v));
        let coords = |v: [f32; 2]| array(v.map(num).to_vec());
        object([
            ("id", string(&self.id)),
            ("height", num(self.height)),
            ("relative", genos_json::bool(self.relative)),
            (
                "surface",
                self.surface.map_or(Value::Null, |s| string(s.as_str())),
            ),
            (
                "follow",
                self.follow.as_ref().map_or(Value::Null, |(id, p)| {
                    object([
                        ("source", string(id)),
                        ("anchor", array(p.map(num).to_vec())),
                    ])
                }),
            ),
            (
                "points",
                array(self.points.iter().copied().map(coords).collect()),
            ),
            ("slope", coords(self.slope)),
            ("falloff", num(self.falloff)),
            ("spacing", num(self.spacing)),
            ("priority", int(i64::from(self.priority))),
            (
                "color",
                self.color.map_or(Value::Null, |c| {
                    array(c.map(|n| int(i64::from(n))).to_vec())
                }),
            ),
        ])
    }
}

impl Grades {
    /// # Errors
    /// Returns an error if a modifier is invalid or two modifiers share an ID.
    pub fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for m in &self.modifiers {
            m.validate()?;
            if !ids.insert(&m.id) {
                return Err(format!("duplicate grade {}", m.id));
            }
        }
        Ok(())
    }
    /// # Errors
    /// Returns an error if the file cannot be read or contains invalid JSON
    /// or grades. A missing file gives an empty set of grades.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(s) => Self::from_json(&parse(&s)?).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
    /// # Errors
    /// Returns an error if `modifiers` is missing or is not an array, or if
    /// the array contains invalid modifiers or duplicate IDs.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let modifiers = v
            .get("modifiers")
            .and_then(Value::as_array)
            .ok_or("expected modifiers array")?
            .iter()
            .map(Modifier::from_json)
            .collect::<Result<_, _>>()?;
        let grades = Self { modifiers };
        grades.validate()?;
        Ok(grades)
    }
    pub fn to_json(&self) -> Value {
        object([(
            "modifiers",
            array(self.modifiers.iter().map(Modifier::to_json).collect()),
        )])
    }
    /// # Errors
    /// Returns an error if the grades fail validation or the temporary file
    /// cannot be created, written or renamed to `path`.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        writeln!(file, "{}", encode(&self.to_json()))
            .and_then(|()| fs::rename(&tmp, path))
            .inspect_err(|_| {
                let _ = fs::remove_file(&tmp);
            })
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

impl Modifier {
    /// Signed distance in metres. Concave polygons use the even/odd fill rule.
    pub fn distance(&self, [x, z]: [f32; 2]) -> f32 {
        let Some(&[mut a, mut b]) = self.points.last() else {
            return f32::INFINITY;
        };
        let mut inside = false;
        let mut best = f32::INFINITY;
        for &[u, v] in &self.points {
            let (dx, dz) = (u - a, v - b);
            if (b > z) != (v > z) && x - a < (z - b) * dx / dz {
                inside = !inside;
            }
            let (rx, rz) = (x - a, z - b);
            let len = dx * dx + dz * dz;
            if len > 0. {
                let t = ((rx * dx + rz * dz) / len).clamp(0., 1.);
                best = best.min((rx - t * dx).powi(2) + (rz - t * dz).powi(2));
            }
            (a, b) = (u, v);
        }
        if inside {
            -best.sqrt()
        } else {
            best.sqrt()
        }
    }

    pub fn weight(&self, p: [f32; 2]) -> f32 {
        let d = self.distance(p);
        if d <= 0. {
            return 1.;
        }
        if d >= self.falloff {
            return 0.;
        }
        let t = 1. - d / self.falloff;
        t * t * (3. - 2. * t)
    }

    pub fn graded_height(&self, p: [f32; 2], base: f32, w: f32) -> f32 {
        let target = self.plane(p);
        if self.relative {
            base + w * target
        } else {
            base + w * (target - base)
        }
    }

    pub fn plane(&self, [x, z]: [f32; 2]) -> f32 {
        self.height
            + (x - self.points[0][0]) * self.slope[0]
            + (z - self.points[0][1]) * self.slope[1]
    }
}

impl Grades {
    pub fn height(&self, p: [f32; 2], mut base: f32) -> f32 {
        let mut layers: Vec<_> = self.modifiers.iter().collect();
        layers.sort_by_key(|m| m.priority);
        for layer in layers {
            let w = layer.weight(p);
            if w > 0. {
                base = layer.graded_height(p, base, w);
            }
        }
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grade_order_falloff_and_removal_survive_round_trip() {
        let mut pad = Modifier {
            id: "dock".into(),
            height: 4.,
            slope: [0.1, 0.],
            points: vec![[0., 0.], [10., 0.], [10., 8.], [0., 8.]],
            ..Modifier::default()
        };
        let mut road = pad.clone();
        road.id = "road".into();
        road.height = 3.;
        road.priority = 1;
        pad.color = Some([20, 80, 10]);
        let g = Grades {
            modifiers: vec![road, pad],
        };
        let mut loaded = Grades::from_json(&parse(&encode(&g.to_json())).unwrap()).unwrap();
        assert_eq!(loaded, g);
        assert_eq!(loaded.height([5., 4.], 1.), 3.5);
        loaded.modifiers.remove(0);
        assert_eq!(loaded.height([5., -1.], 1.), 2.75);
        assert_eq!(loaded.height([5., -2.], 1.), 1.);
        loaded.modifiers[0].relative = true;
        loaded.modifiers[0].slope = [0.; 2];
        loaded.modifiers[0].height = -1.;
        assert_eq!(loaded.height([5., 4.], 10.), 9.);
        loaded.modifiers.clear();
        assert_eq!(loaded.height([5., 4.], 1.), 1.);
    }
}
