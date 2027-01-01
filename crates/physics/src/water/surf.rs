use super::{Region, Water, WaterSample, WidePos};
use genos_math::{f32_from_f64, Vec3};
use std::sync::Arc;

pub const BED_SIDE: usize = 65;
pub const BED_STEP: f32 = 4.;
const HALF: f32 = 32.;

#[derive(Debug, PartialEq)]
pub struct Seabed {
    pub origin: [f32; 2],
    pub heights: Vec<f32>,
}

impl Water {
    #[must_use]
    pub fn seabed(&self) -> Option<&Seabed> {
        self.bed.as_deref()
    }

    pub fn follow_coast(
        &mut self,
        eye: [f32; 3],
        refresh: bool,
        height: impl Fn(f32, f32) -> Option<f32>,
    ) {
        let Some(region) = self.ocean_region() else {
            return;
        };
        let Region::Ocean { waves, .. } = &self.regions()[region] else {
            return;
        };
        if waves.is_empty() {
            return;
        }
        let origin = [eye[0], eye[2]].map(|x| (x / 32.).round() * 32. - HALF * BED_STEP);
        if !refresh && self.bed.as_ref().is_some_and(|b| b.origin == origin) {
            return;
        }
        let mut heights = Vec::with_capacity(BED_SIDE * BED_SIDE);
        for row in 0..BED_SIDE {
            for col in 0..BED_SIDE {
                let x = origin[0] + f32::from(col as u16) * BED_STEP;
                let z = origin[1] + f32::from(row as u16) * BED_STEP;
                heights.push(height(x, z).unwrap_or(-1000.));
            }
        }
        self.bed = Some(Arc::new(Seabed { origin, heights }));
    }

    #[must_use]
    pub fn ocean_in_view(
        &self,
        eye: WidePos,
        radius: f64,
        seconds: f32,
    ) -> Option<(usize, f64, f32, &[super::GerstnerWave])> {
        let mut ocean = None;
        for (index, region) in self.regions().iter().enumerate() {
            match region {
                Region::Ocean {
                    level,
                    depth,
                    waves,
                    tide,
                } => {
                    let rise = tide.map_or(0., |t| t.motion(seconds).0);
                    ocean = Some((
                        index,
                        *level + f64::from(rise),
                        *depth + rise,
                        waves.as_slice(),
                    ));
                }
                Region::Lake { polygon, .. } => {
                    if ![eye.x, eye.z].into_iter().enumerate().any(|(i, c)| {
                        polygon.iter().all(|p| p[i] < c - radius)
                            || polygon.iter().all(|p| p[i] > c + radius)
                    }) {
                        return None;
                    }
                }
                Region::River(channel) => {
                    if channel.overlaps(eye, radius) {
                        return None;
                    }
                }
            }
        }
        ocean
    }
}

fn ramp(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Seabed {
    pub(super) fn shoal(
        &self,
        point: WidePos,
        seconds: f32,
        level: f64,
        amplitude: f32,
        sample: &mut WaterSample,
    ) {
        let [x, z] = [point.x, point.z].map(f32_from_f64);
        let u = (x - self.origin[0]) / BED_STEP;
        let v = (z - self.origin[1]) / BED_STEP;
        if !(1.0..63.).contains(&u) || !(1.0..63.).contains(&v) {
            return;
        }
        let i = u as usize + BED_SIDE * (v as usize);
        let h = |j: usize| self.heights[j];
        let a = u.fract();
        let b = v.fract();
        let dx = h(i + 1) - h(i);
        let dz = h(i + BED_SIDE) - h(i);
        let cross = h(i + BED_SIDE + 1) - h(i) - dx - dz;
        let bed = h(i) + dx * a + dz * b + cross * a * b;
        let depth = f32_from_f64(level) - bed;
        let gradient = Vec3::new(dx + cross * b, 0., dz + cross * a) / BED_STEP;
        let weight = (1. - ramp(1., 4., depth))
            * (1. - ramp(21., 30., (u - HALF).abs().max((v - HALF).abs())))
            * ramp(0.002, 0.012, gradient.length());
        if weight <= 0. {
            return;
        }
        let direction = gradient.normalize();
        // Compress the last part of the wave into a single sheet of run-up.
        // Integrating a linear phase gradient avoids a kink at either end.
        let travel = ((depth - 0.42) / 0.44).clamp(0., 1.);
        let phase_bed = bed - (0.42 - depth).max(0.) - 0.22 * (1. - travel).powi(2);
        let phase = phase_bed * 10.
            + 0.55 * (x * 0.081 + z * 0.046).sin()
            + 0.33 * (z * 0.143 - x * 0.025).sin()
            - seconds * 1.32;
        let (s, c) = phase.sin_cos();
        let (s2, c2) = (phase * 2. + 0.8).sin_cos();
        let scale = amplitude.min(0.65) * (0.28 + 0.72 * ramp(0.42, 1.04, depth));
        let height = scale * (s - 0.29 * s2);
        let derivative = scale * (c - 0.58 * c2);
        let delta = (height - sample.displacement) * weight;
        sample.surface_y += f64::from(delta);
        sample.immersion += delta;
        sample.depth += delta;
        sample.displacement += delta;
        sample.normal = (sample.normal * (1. - weight)
            + (Vec3::Y - gradient * (10. * travel * derivative)) * weight)
            .normalize();
        sample.velocity = sample.velocity * (1. - weight)
            + (direction * (scale * s * 1.6) - Vec3::Y * (1.32 * derivative)) * weight;
    }
}

impl Water {
    /// Limit sandy terrain to an ocean region and a height above mean water.
    ///
    /// # Errors
    /// Requires an ocean, ordered finite XZ bounds, positive height and linear RGB.
    pub fn set_beach(
        &mut self,
        bounds: [f32; 4],
        height: f32,
        color: [f32; 3],
    ) -> Result<(), String> {
        if self.ocean_region().is_none()
            || !bounds.into_iter().all(f32::is_finite)
            || bounds[0] >= bounds[2]
            || bounds[1] >= bounds[3]
            || !height.is_finite()
            || height <= 0.
            || !color.into_iter().all(|v| (0.0..=1.).contains(&v))
        {
            return Err("invalid ocean beach bounds, height or sand color".into());
        }
        self.beach = Some((bounds, [color[0], color[1], color[2], height]));
        Ok(())
    }

    /// Bounds, sand and sea state for the terrain material at the water clock.
    #[must_use]
    pub fn beach_at(&self, seconds: f32) -> Option<[[f32; 4]; 3]> {
        let (bounds, sand) = self.beach?;
        let Region::Ocean {
            level, waves, tide, ..
        } = &self.regions()[self.ocean_region()?]
        else {
            return None;
        };
        let mean = f32_from_f64(*level);
        let rise = tide.map_or(0., |t| t.motion(seconds).0);
        let amplitude = waves.iter().map(|w| w.amplitude).sum::<f32>().min(0.65);
        Some([bounds, sand, [mean, mean + rise, amplitude, seconds]])
    }
}
