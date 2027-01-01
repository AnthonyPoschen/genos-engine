//! Roll the tyre over the actual tread edge. A single height sample under
//! the hub teleports the whole wheel up the riser in a single substep.
use super::{Axles, Ground, Vec3};

impl Axles {
    #[cfg(test)]
    pub(super) fn rolling_height(
        &self,
        center: Vec3,
        forward: Vec3,
        ground: &Ground<'_>,
    ) -> Option<f32> {
        Some(self.rolling_contact(center, forward, ground)?.0)
    }
    pub(super) fn rolling_contact(
        &self,
        center: Vec3,
        forward: Vec3,
        ground: &Ground<'_>,
    ) -> Option<(f32, Vec3)> {
        let middle = ground(center)?;
        let mut best = middle + self.radius;
        let mut at = Vec3::new(center.x, middle, center.z);
        for direction in [forward, -forward] {
            let mut last = middle;
            for i in 1_i16..=10 {
                let d = self.radius * f32::from(i) * 0.1;
                let Some(height) = ground(center + direction * d) else {
                    break;
                };
                let mut edge = d;
                // Bisect an abrupt rise so changing which sample first
                // reaches a kerb does not kick the spring a second time.
                if height - last > self.radius * 0.1 {
                    let mut lo = edge - self.radius * 0.1;
                    for _ in 0..5 {
                        let mid = f32::midpoint(lo, edge);
                        if ground(center + direction * mid)
                            .is_some_and(|y| y > f32::midpoint(last, height))
                        {
                            edge = mid;
                        } else {
                            lo = mid;
                        }
                    }
                }
                let y = height + (self.radius.powi(2) - edge.powi(2)).max(0.).sqrt();
                if y > best {
                    best = y;
                    at = center + direction * edge;
                    at.y = height;
                }
                last = height;
            }
        }
        Some((best, at))
    }
}
