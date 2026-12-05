//! How a brush dab fades from its centre to its rim.
//!
//! A dab's weight at distance `d` from its centre is `falloff(u)` with
//! `u = 1 − d / radius` (1 at the centre, 0 at the rim). Feathering keeps a
//! solid core and fades only the outer band: with `feather` f, every point
//! inside `(1 − f) × radius` gets full weight and the falloff runs over the
//! last `f × radius`. The default (smooth falloff, feather 1) is the
//! smoothstep the brushes always used.

/// The shape of a dab's fade, as Blender's brush falloff presets.
#[derive(Clone, Debug, PartialEq)]
pub enum Falloff {
    /// Smoothstep: flat at the centre and at the rim.
    Smooth,
    /// A hemisphere: full almost to the rim, then a steep drop.
    Sphere,
    /// Quadratic: a pointed centre that fades fast.
    Sharp,
    /// A straight cone.
    Linear,
    /// Full weight to the rim.
    Constant,
    /// Weights sampled evenly from the centre (first) to the rim (last),
    /// joined by straight lines; at least two, each 0 to 1.
    Custom(Vec<f64>),
}

/// A brush tip: its falloff and feathering.
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub falloff: Falloff,
    /// The faded share of the radius, above 0 up to 1.
    pub feather: f64,
}

impl Default for Tip {
    fn default() -> Self {
        Self {
            falloff: Falloff::Smooth,
            feather: 1.0,
        }
    }
}

impl Falloff {
    /// # Errors
    /// An unknown name, or custom weights that are fewer than two or outside
    /// 0 to 1.
    pub fn parse(name: &str, custom: Option<&[f64]>) -> Result<Self, String> {
        match name {
            "smooth" => Ok(Self::Smooth),
            "sphere" => Ok(Self::Sphere),
            "sharp" => Ok(Self::Sharp),
            "linear" => Ok(Self::Linear),
            "constant" => Ok(Self::Constant),
            "custom" => {
                let weights = custom
                    .ok_or("a custom falloff needs curve: weights from the centre to the rim")?;
                if weights.len() < 2 || weights.iter().any(|w| !(0.0..=1.0).contains(w)) {
                    return Err("a custom curve is two or more weights, each 0 to 1".into());
                }
                Ok(Self::Custom(weights.to_vec()))
            }
            other => Err(format!(
                "falloff is smooth, sphere, sharp, linear, constant or custom, not {other}"
            )),
        }
    }

    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Sphere => "sphere",
            Self::Sharp => "sharp",
            Self::Linear => "linear",
            Self::Constant => "constant",
            Self::Custom(_) => "custom",
        }
    }

    /// The weight at `u` (1 at the centre, 0 at the rim).
    #[must_use]
    pub fn at(&self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Self::Smooth => u * u * (3.0 - 2.0 * u),
            Self::Sphere => (u * (2.0 - u)).sqrt(),
            Self::Sharp => u * u,
            Self::Linear => u,
            Self::Constant => 1.0,
            Self::Custom(weights) => {
                // weights[0] is the centre (u = 1), the last is the rim.
                let last = weights.len() - 1;
                let along = (1.0 - u) * crate::reference::count(last);
                let mut k = 0;
                while k + 1 < last && crate::reference::count(k + 1) <= along {
                    k += 1;
                }
                let t = along - crate::reference::count(k);
                weights[k] + (weights[k + 1] - weights[k]) * t.clamp(0.0, 1.0)
            }
        }
    }
}

impl Tip {
    /// # Errors
    /// A feather outside (0, 1].
    pub fn new(falloff: Falloff, feather: f64) -> Result<Self, String> {
        if !(feather.is_finite() && feather > 0.0 && feather <= 1.0) {
            return Err("feather is above 0, up to 1".into());
        }
        Ok(Self { falloff, feather })
    }

    /// The weight of a point `d` from the centre of a dab of `radius`, or
    /// `None` outside it.
    #[must_use]
    pub fn weight(&self, d: f64, radius: f64) -> Option<f64> {
        if d >= radius {
            return None;
        }
        let u = 1.0 - d / radius;
        if (self.feather - 1.0).abs() < f64::EPSILON {
            return Some(self.falloff.at(u));
        }
        Some(self.falloff.at((u / self.feather).min(1.0)))
    }
}
