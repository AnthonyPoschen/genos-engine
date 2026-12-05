//! A region scope with a soft edge for whole-volume warps: everything
//! inside the shape moves fully, the band `falloff` wide around it blends
//! from full to none (smoothstep), and the rest stays put.

use crate::vec3::{length, V3};

/// A scope shape in world units.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Sphere { center: V3, radius: f64 },
    Box { min: V3, max: V3 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scope {
    pub shape: Shape,
    pub falloff: f64,
}

impl Scope {
    /// How far `p` is outside the shape (0 inside).
    #[must_use]
    pub fn outside(&self, p: V3) -> f64 {
        match &self.shape {
            Shape::Sphere { center, radius } => (length([p[0] - center[0], p[1] - center[1], p[2] - center[2]]) - radius).max(0.0),
            Shape::Box { min, max } => {
                let d: Vec<f64> = (0..3).map(|k| (min[k] - p[k]).max(p[k] - max[k]).max(0.0)).collect();
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            }
        }
    }

    /// The share of a move `p` takes: 1 inside, smoothstep to 0 across the band.
    #[must_use]
    pub fn weight(&self, p: V3) -> f64 {
        let d = self.outside(p);
        if d <= 0.0 {
            return 1.0;
        }
        if self.falloff <= 0.0 || d >= self.falloff {
            return 0.0;
        }
        let t = 1.0 - d / self.falloff;
        t * t * (3.0 - 2.0 * t)
    }
}

#[cfg(test)]
mod tests {
    use super::{Scope, Shape};

    #[test]
    fn the_weight_is_full_inside_none_past_the_band_and_smooth_between() {
        let s = Scope { shape: Shape::Sphere { center: [0.0; 3], radius: 1.0 }, falloff: 0.5 };
        assert!((s.weight([0.5, 0.0, 0.0]) - 1.0).abs() < 1e-12);
        assert!(s.weight([1.6, 0.0, 0.0]).abs() < 1e-12);
        let mid = s.weight([1.25, 0.0, 0.0]);
        assert!((mid - 0.5).abs() < 1e-9, "{mid}");
        let b = Scope { shape: Shape::Box { min: [0.0; 3], max: [1.0; 3] }, falloff: 0.0 };
        assert!((b.weight([0.5, 0.5, 0.5]) - 1.0).abs() < 1e-12 && b.weight([1.1, 0.5, 0.5]).abs() < 1e-12);
    }
}
