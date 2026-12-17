use super::{Grass, Stroke};
use genos_json::{array, float, int, object, Value};
use genos_math::f32_from_f64;

impl Grass {
    /// Save the brush history. Ground heights and spring state stay local.
    #[must_use]
    pub fn to_json(&self) -> Value {
        object([(
            "strokes",
            array(self.strokes.iter().copied().map(Stroke::to_json).collect()),
        )])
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
        let mut grass = Self::default();
        for (index, value) in strokes.iter().enumerate() {
            Stroke::from_json(value)
                .and_then(|stroke| grass.apply(stroke, &height_at))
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
        let stroke = Self {
            center: pair("center")?,
            radius: number("radius")?,
            density: integer("density")?,
            length: pair("length")?,
            width: number("width")?,
            seed: integer("seed")?,
        };
        stroke.validate()?;
        Ok(stroke)
    }
}
