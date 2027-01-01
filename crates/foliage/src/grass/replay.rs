use super::{Grass, Stroke};
use genos_json::{array, float, int, object, Value};
use genos_math::f32_from_f64;

/// Read the optional ground material on a foliage stroke.
///
/// # Errors
/// Refuses unknown materials and non-string values.
pub fn parse_litter(stroke: &Value) -> Result<bool, String> {
    match stroke.get("ground") {
        None => Ok(false),
        Some(id) if id.as_str() == Some("litter") => Ok(true),
        Some(_) => Err("expected grass ground material litter or omit ground".into()),
    }
}

impl Grass {
    /// Apply one JSON stroke, including authored corners and scale ranges.
    ///
    /// # Errors
    /// Rejects malformed brush settings or invalid outlines.
    pub fn apply_json(
        &mut self,
        value: &Value,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<(), String> {
        let stroke = Stroke::from_json(value)?;
        let id = self.strokes.len();
        if value.get("plants").is_some() {
            self.append_plants(value, stroke)?;
            if let Some(eye) = self.focus {
                if self.refresh_scatter(eye, &ground, true, None) {
                    self.tiles.advance_revision();
                }
            }
            return Ok(());
        }
        self.bind(id, value, stroke)?;
        let result = self.apply_zone(
            stroke,
            super::parse_mix(value)?,
            parse_litter(value)?,
            super::palette::scales(value)?,
            super::zone::parse(value)?,
            ground,
        );
        if result.is_err() {
            self.stamps.remove(&id);
            self.mixes.remove(&id);
        }
        result
    }

    /// Save the brush history. Ground heights and spring state stay local.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut doc = object([(
            "strokes",
            array(
                self.strokes
                    .iter()
                    .enumerate()
                    .map(|(id, stroke)| {
                        let mut value = stroke.to_json();
                        if let (Some(stamp), Value::Object(fields)) =
                            (self.stamps.get(&id), &mut value)
                        {
                            fields.push(("template".into(), Value::String(stamp.name.clone())));
                            if stamp.scale.to_bits() != 1f32.to_bits() {
                                fields.push(("patch_scale".into(), float(stamp.scale.into())));
                            }
                        } else if let (Some(mix), Value::Object(fields)) =
                            (self.mixes.get(&id), &mut value)
                        {
                            fields.push(("mix".into(), mix.to_json()));
                        }
                        if let (Some(points), Value::Object(fields)) =
                            (self.polygon(id), &mut value)
                        {
                            fields.push((
                                "polygon".into(),
                                array(points.iter().copied().map(super::zone::json).collect()),
                            ));
                        }
                        if let (Some(plants), Value::Object(fields)) =
                            (self.plants.get(&id), &mut value)
                        {
                            if let Some(formation) = self.zone_formation(id) {
                                fields.push(("formation".into(), formation.json()));
                            }
                            fields.push(("plants".into(), super::plants::json(plants)));
                        }
                        if self.is_litter(id) {
                            if let Value::Object(fields) = &mut value {
                                fields.push(("ground".into(), Value::String("litter".into())));
                            }
                        }
                        value
                    })
                    .collect(),
            ),
        )]);
        if let (Some(e), Value::Object(fields)) = (&self.exclusions, &mut doc) {
            fields.push(("exclusions".into(), e.source.clone()));
        }
        self.library.write(&mut doc);
        doc
    }

    /// Rebuild the same distribution on the supplied ground.
    ///
    /// # Errors
    /// Rejects malformed brush history or invalid strokes.
    pub fn from_json(
        value: &Value,
        height_at: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<Self, String> {
        let strokes = value
            .get("strokes")
            .and_then(Value::as_array)
            .ok_or("expected grass strokes")?;
        let mut grass = Self {
            exclusions: super::exclusion::Exclusions::read(value)?,
            library: super::terrain::Library::read(value)?,
            ..Self::default()
        };
        for (index, value) in strokes.iter().enumerate() {
            grass
                .apply_json(value, &height_at)
                .map_err(|error| format!("grass stroke {index}: {error}"))?;
        }
        Ok(grass)
    }
}

impl Stroke {
    #[must_use]
    pub fn to_json(self) -> Value {
        let pair = |[a, b]: [f32; 2]| array(vec![float(a.into()), float(b.into())]);
        object([
            ("center", pair(self.center)),
            ("radius", float(self.radius.into())),
            ("density", int(self.density.into())),
            ("length", pair(self.length)),
            ("width", float(self.width.into())),
            ("seed", int(self.seed.into())),
        ])
    }

    /// Read one brush stroke in the same format as the saved history.
    ///
    /// # Errors
    /// Rejects missing fields, malformed numbers and strokes outside the paint limits.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let number = |key| {
            value
                .get(key)
                .and_then(Value::as_f64)
                .map(f32_from_f64)
                .ok_or_else(|| format!("expected numeric {key}"))
        };
        let integer = |key| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("expected unsigned {key}"))
        };
        let pair = |key| {
            if let Some([a, b]) = value.get(key).and_then(Value::as_array) {
                if let (Some(a), Some(b)) = (a.as_f64(), b.as_f64()) {
                    return Ok([f32_from_f64(a), f32_from_f64(b)]);
                }
            }
            Err(format!("expected two numbers for {key}"))
        };
        let polygon = super::zone::parse(value)?;
        let (center, radius) = if polygon.is_empty() {
            (pair("center")?, number("radius")?)
        } else {
            super::zone::bounds(&polygon)?
        };
        let stroke = Self {
            center,
            radius,
            density: integer("density")?,
            length: pair("length")?,
            width: number("width")?,
            seed: integer("seed")?,
        };
        stroke.validate()?;
        Ok(stroke)
    }
}
