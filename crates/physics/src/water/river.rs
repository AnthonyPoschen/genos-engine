use super::{Region, RiverPoint, Trail, Water, WaterSample, WidePos};
use genos_math::{f32_from_f64, Vec3};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Channel {
    points: Vec<RiverPoint>,
    bounds: Vec<[f64; 4]>,
    piers: Option<Vec<[f64; 3]>>,
}

impl Water {
    /// Enable moving water on one river. Each pier gives X, Z and radius in metres.
    ///
    /// # Errors
    /// Rejects another region type, invalid sizes and piers outside the channel.
    pub fn enable_river_motion(&mut self, index: usize, piers: &[[f64; 3]]) -> Result<(), String> {
        let Some(Region::River(channel)) = self.regions().get(index) else {
            return Err(format!("water motion needs a river at region {index}"));
        };
        if piers.len() > 64
            || piers.iter().any(|&[x, z, r]| {
                !x.is_finite()
                    || !z.is_finite()
                    || !(0.1..=10.).contains(&r)
                    || channel.column(WidePos::new(x, 0., z), index).is_none()
            })
        {
            return Err("river needs at most 64 wet pier centres with radii of 0.1 to 10 m".into());
        }
        if let Some(Region::River(channel)) = self
            .columns
            .as_mut()
            .and_then(|c| Arc::make_mut(c).regions.get_mut(index))
        {
            channel.piers = Some(piers.to_vec());
        }
        Ok(())
    }

    #[must_use]
    pub fn river_motion(&self, index: usize) -> Option<&[[f64; 3]]> {
        match self.regions().get(index)? {
            Region::River(channel) => channel.piers.as_deref(),
            Region::Lake { .. } | Region::Ocean { .. } => None,
        }
    }

    #[must_use]
    pub fn has_river_motion(&self) -> bool {
        self.regions()
            .iter()
            .any(|r| matches!(r,Region::River(c) if c.piers.is_some()))
    }
}

const SEGMENTS: usize = 6;

impl Channel {
    pub(super) fn overlaps(&self, eye: WidePos, r: f64) -> bool {
        self.bounds.iter().any(|&[x, z, e, s]| {
            x <= eye.x + r && z <= eye.z + r && e >= eye.x - r && s >= eye.z - r
        })
    }

    pub(super) fn new(points: Vec<RiverPoint>) -> Self {
        let bounds = (0..points.len() - 1)
            .step_by(SEGMENTS)
            .map(|start| {
                let mut b = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ];
                for p in &points[start..=(start + SEGMENTS).min(points.len() - 1)] {
                    let radius = 0.5 * f64::from(p.width);
                    b[0] = b[0].min(p.center.x - radius);
                    b[1] = b[1].min(p.center.z - radius);
                    b[2] = b[2].max(p.center.x + radius);
                    b[3] = b[3].max(p.center.z + radius);
                }
                b
            })
            .collect();
        Self {
            points,
            bounds,
            piers: None,
        }
    }

    pub(super) fn sample(
        &self,
        point: WidePos,
        region: usize,
        seconds: f32,
        trail: Option<&Trail>,
    ) -> Option<WaterSample> {
        let mut hit = self.column(point, region)?;
        if let Some(piers) = &self.piers {
            let flow = hit.velocity;
            let mut wave = ripples(point, seconds, flow);
            if let Some(trail) = trail {
                trail.sample(&mut wave, region, point, seconds);
            }
            for &pier in piers {
                wave.disturb(point, seconds, flow, pier);
            }
            wave.apply(&mut hit);
        }
        Some(hit)
    }

    fn column(&self, point: WidePos, region: usize) -> Option<WaterSample> {
        let mut nearest = f64::INFINITY;
        let mut hit = None;
        for (chunk, &[x0, z0, x1, z1]) in self.bounds.iter().enumerate() {
            if point.x < x0 || point.x > x1 || point.z < z0 || point.z > z1 {
                continue;
            }
            let start = chunk * SEGMENTS;
            for segment in
                self.points[start..=(start + SEGMENTS).min(self.points.len() - 1)].windows(2)
            {
                let (a, b) = (segment[0], segment[1]);
                let dx = b.center.x - a.center.x;
                let dz = b.center.z - a.center.z;
                let offset_x = point.x - a.center.x;
                let offset_z = point.z - a.center.z;
                let t = ((offset_x * dx + offset_z * dz) / (dx * dx + dz * dz)).clamp(0.0, 1.0);
                let distance_sq = (offset_x - dx * t).powi(2) + (offset_z - dz * t).powi(2);
                let lerp = |start: f32, end: f32| start + (end - start) * f32_from_f64(t);
                let radius = 0.5 * f64::from(lerp(a.width, b.width));
                if distance_sq >= nearest || distance_sq > radius * radius {
                    continue;
                }
                nearest = distance_sq;
                let dy = b.center.y - a.center.y;
                let tangent =
                    Vec3::new(f32_from_f64(dx), f32_from_f64(dy), f32_from_f64(dz)).normalize();
                hit = Some(WaterSample {
                    normal: (Vec3::Y - tangent * tangent.y).normalize(),
                    velocity: tangent * lerp(a.speed, b.speed),
                    ..WaterSample::still(region, point, a.center.y + t * dy, lerp(a.depth, b.depth))
                });
            }
        }
        hit
    }
}

pub(super) struct Wave {
    pub height: f32,
    pub gradient: Vec3,
    pub vertical: f32,
    pub foam: f32,
}

fn ripples(p: WidePos, time: f32, flow: Vec3) -> Wave {
    let mut wave = Wave {
        height: 0.,
        gradient: Vec3::ZERO,
        vertical: 0.,
        foam: 0.,
    };
    let gain = flow.length().min(1.);
    for (kx, kz, frequency, amplitude) in [
        (0.31, 0.49, 1.72, 0.012),
        (-0.58, 0.94, 2.39, 0.008),
        (1.19, 0.37, 2.83, 0.005),
    ] {
        let phase = kx * p.x + kz * p.z - frequency * f64::from(time);
        let (sin, cos) = phase.sin_cos();
        let slope = amplitude * gain * f32_from_f64(cos);
        let k = Vec3::new(f32_from_f64(kx), 0., f32_from_f64(kz));
        wave.height += amplitude * gain * f32_from_f64(sin);
        wave.gradient += k * slope;
        wave.vertical += (flow.dot(k) - f32_from_f64(frequency)) * slope;
    }
    wave
}

impl Wave {
    fn disturb(&mut self, point: WidePos, time: f32, flow: Vec3, [x, z, r]: [f64; 3]) {
        let dx = point.x - x;
        let dz = point.z - z;
        if dx.abs() > 12. * r || dz.abs() > 12. * r {
            return;
        }
        let delta = Vec3::new(f32_from_f64(dx), 0., f32_from_f64(dz));
        let speed = flow.x.hypot(flow.z);
        if speed < 0.05 {
            return;
        }
        let axis = Vec3::new(flow.x, 0., flow.z) / speed;
        let side = Vec3::new(-axis.z, 0., axis.x);
        let radius = f32_from_f64(r);
        let aft = delta.dot(axis) / radius;
        let beam = delta.dot(side) / radius;
        let dist = delta.length().max(0.05);
        let radial = delta / dist;
        let edge = (dist / radius - 1.).max(0.);
        let near = (1. - edge * 0.25).max(0.).powi(2);
        let gain = (speed * 0.8).min(1.);
        let (ring, slope) = (3.1 * edge - 3.45 * time).sin_cos();
        let incident = self.height;
        let swell = 0.024 * gain * ring + 0.55 * incident * slope;
        self.height += near * swell;
        self.gradient +=
            radial * (near * 3.1 * (0.024 * gain * slope - 0.55 * incident * ring) / radius);
        self.vertical += near
            * (0.55 * self.vertical * slope
                - 3.45 * (0.024 * gain * slope - 0.55 * incident * ring));
        let along = (1. - ((aft - 3.) / 7.).powi(2)).max(0.);
        let across = (1. - (beam / (2. + 0.16 * aft.max(0.))).powi(2)).max(0.);
        let strength = gain * along * across;
        let (eddy, tilt) = (1.8 * aft - 3.1 * time + 1.6 * beam).sin_cos();
        self.height += 0.026 * strength * eddy;
        self.gradient += (axis * 1.8 + side * 1.6) * (0.026 * strength * tilt / radius);
        self.vertical += 0.026 * strength * tilt * (1.8 * speed / radius - 3.1);
        self.foam += gain * near * 0.42 + strength * 0.22 * (1. + eddy);
    }

    fn apply(self, hit: &mut WaterSample) {
        let limit = 0.22_f32.min(hit.depth * 0.33);
        let scale = 1. / (1. + (self.height / limit).powi(2)).sqrt();
        let offset = self.height * scale;
        hit.displacement = offset;
        hit.surface_y += f64::from(offset);
        hit.depth += offset;
        hit.immersion += offset;
        hit.normal = (hit.normal - self.gradient * scale.powi(3) * hit.normal.y).normalize();
        hit.velocity.y += (self.vertical * scale.powi(3)).clamp(-1., 1.);
        hit.foam = self.foam.clamp(0., 1.);
    }
}
