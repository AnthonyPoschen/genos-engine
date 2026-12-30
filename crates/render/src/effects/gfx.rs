use super::Emitter;
use std::str::FromStr;

fn values<const N: usize>(mut fields: std::str::SplitWhitespace<'_>) -> Option<[f32; N]> {
    let mut result = [0.; N];
    for value in &mut result {
        *value = fields
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())?;
    }
    fields.next().is_none().then_some(result)
}

impl FromStr for Emitter {
    type Err = String;
    fn from_str(data: &str) -> Result<Self, String> {
        let mut e = Self::default();
        let mut seen = std::collections::BTreeSet::new();
        for (index, line) in data.lines().enumerate() {
            let mut fields = line
                .split_once('#')
                .map_or(line, |(prefix, _)| prefix)
                .split_whitespace();
            let Some(name) = fields.next() else {
                continue;
            };
            let invalid = || format!("invalid .gfx field {name} at line {}", index + 1);
            if !seen.insert(name) {
                return Err(invalid());
            }
            let scalar = || values::<1>(fields.clone()).map(|[v]| v).ok_or_else(invalid);
            let vector = || values::<3>(fields.clone()).ok_or_else(invalid);
            let positive = || {
                vector().and_then(|v| v.iter().all(|x| *x >= 0.).then_some(v).ok_or_else(invalid))
            };
            match name {
                "shape" => {
                    e.shape = match (fields.next(), fields.next()) {
                        (Some("smooth"), None) => super::Shape::Smooth,
                        (Some("billow"), None) => super::Shape::Billow,
                        (Some("shard"), None) => super::Shape::Shard,
                        _ => return Err(invalid()),
                    };
                }
                "origin" => e.origin = vector()?,
                "velocity" => e.velocity = vector()?,
                "spread" => e.spread = positive()?,
                "spawn_radius" => e.spawn_radius = scalar()?,
                "gravity" => e.gravity = scalar()?,
                "drag" => e.drag = scalar()?,
                "life" => e.life = scalar()?,
                "radius" => e.radius = positive()?,
                "opacity" => e.opacity = positive()?,
                "color" => e.color = positive()?,
                "end_color" => e.end_color = Some(positive()?),
                "density" => e.density = scalar()?,
                "emission" => e.emission = scalar()?,
                "spin" => e.spin = scalar()?,
                "bounce" => e.bounce = scalar()?,
                _ => return Err(invalid()),
            }
            if e.life <= 0.
                || e.spawn_radius < 0.
                || e.drag < 0.
                || e.density < 0.
                || e.emission < 0.
                || !(0.0..=1.0).contains(&e.bounce)
                || e.opacity.iter().any(|v| *v > 1.)
            {
                return Err(invalid());
            }
        }
        if seen.is_empty() {
            return Err("empty .gfx".into());
        }
        Ok(e)
    }
}
