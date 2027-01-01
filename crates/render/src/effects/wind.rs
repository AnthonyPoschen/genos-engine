use super::{vec, xyz, Vec3};

#[derive(Clone, Copy, Debug, Default)]
pub struct Wind {
    pub velocity: [f32; 3],
    pub gust: f32,
    pub turbulence: f32,
    pub seed: u32,
}

impl From<genos_foliage::Wind> for Wind {
    fn from(w: genos_foliage::Wind) -> Self {
        Self {
            velocity: xyz(w.velocity),
            gust: w.gust,
            seed: w.seed,
            turbulence: 0.,
        }
    }
}

impl Wind {
    #[must_use]
    pub fn sample(&self, position: [f32; 3], time_s: f32) -> [f32; 3] {
        let wind = genos_foliage::Wind::new(vec(self.velocity), self.gust, self.seed);
        let v = wind.sample(vec(position), time_s);
        if self.turbulence == 0. {
            return xyz(v);
        }
        let p = vec(position) - wind.velocity * time_s;
        let phase = wind.phase() + time_s;
        let eddy = Vec3::new(
            (p.z * 2. + phase).sin(),
            (p.x + p.z - phase).sin() * 0.5,
            (p.y * 3. + p.x + phase).cos(),
        );
        xyz(v + eddy * self.turbulence)
    }
}

/// A spherical field. Both accelerations fall to zero at the boundary.
#[derive(Clone, Copy, Debug)]
pub struct ForceField {
    pub center: [f32; 3],
    pub radius: f32,
    pub radial: f32,
    pub directional: [f32; 3],
}

impl ForceField {
    pub(super) fn acceleration(&self, position: Vec3) -> Vec3 {
        let offset = position - vec(self.center);
        let distance = offset.length();
        if distance >= self.radius {
            return Vec3::ZERO;
        }
        let outward = offset * (self.radial / distance.max(0.001));
        (outward + vec(self.directional)) * (1. - distance / self.radius)
    }
}
