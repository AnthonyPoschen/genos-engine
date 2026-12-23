//! A one-shot impulse in the same world coordinates as the targets.
use crate::{Body, Presence, World};
use genos_math::Vec3;

/// An independently moving target. A compound object should expose each
/// detached piece separately, and each attached assembly just once.
pub trait ExplosionTarget {
    /// Centre of mass in world metres.
    fn position(&self) -> Vec3;
    /// Receive a world-space impulse in N·s at the centre of mass.
    fn apply_impulse(&mut self, impulse: Vec3);
    /// Static and removed targets are skipped before sampling.
    fn movable(&self) -> bool {
        true
    }
}

impl ExplosionTarget for Body {
    fn position(&self) -> Vec3 {
        self.position
    }
    fn movable(&self) -> bool {
        self.inverse_mass > 0.0 && self.presence != Presence::Culled
    }
    fn apply_impulse(&mut self, impulse: Vec3) {
        self.sleeping = false;
        self.sleep_time = 0.;
        self.presence = Presence::Live;
        Body::apply_impulse(self, Vec3::ZERO, impulse);
    }
}

/// Radial impulse with linear attenuation. Supply the integrated force
/// (newtons times seconds) once on the simulation tick that emits the event.
#[derive(Clone, Copy, Debug)]
pub struct Explosion {
    /// Origin in world metres.
    pub center: Vec3,
    /// Distance in metres where the impulse reaches zero.
    pub radius: f32,
    impulse_ns: f32,
    core: f32,
    reflected: Vec3,
}

impl Explosion {
    #[must_use]
    pub const fn new(center: Vec3, radius: f32, impulse_ns: f32) -> Self {
        Self {
            center,
            radius,
            impulse_ns,
            core: 0.,
            reflected: Vec3::ZERO,
        }
    }

    /// Keep full strength inside this distance in metres.
    #[must_use]
    pub fn with_core_radius(mut self, meters: f32) -> Self {
        self.core = meters.max(0.);
        self
    }

    /// Add a reflected impulse along the outward normal of the surface
    /// where the blast originated. It shares the radial attenuation.
    #[must_use]
    pub fn with_reflection(mut self, normal: Vec3, impulse_ns: f32) -> Self {
        self.reflected = normal.normalize() * impulse_ns.max(0.);
        self
    }

    /// World-space impulse in N·s. At the exact centre only reflection
    /// contributes because the outward direction is undefined.
    #[must_use]
    pub fn impulse_at(&self, position: Vec3) -> Vec3 {
        let arm = position - self.center;
        let distance = arm.length();
        if !self.radius.is_finite()
            || !distance.is_finite()
            || distance >= self.radius
            || !self.impulse_ns.is_finite()
            || self.impulse_ns <= 0.
        {
            return Vec3::ZERO;
        }
        let scale = if distance <= self.core {
            1.
        } else {
            (self.radius - distance) / (self.radius - self.core)
        };
        let impulse = (arm.normalize() * self.impulse_ns + self.reflected) * scale;
        if impulse.length_squared().is_finite() {
            impulse
        } else {
            Vec3::ZERO
        }
    }

    /// Visit targets once in caller order and return the number pushed.
    /// Keys identify individual targets or entire groups to exclude.
    pub fn apply<'a, K: PartialEq, T: ExplosionTarget + ?Sized + 'a>(
        &self,
        targets: impl IntoIterator<Item = (K, &'a mut T)>,
        excluded: &[K],
    ) -> usize {
        let mut count = 0;
        for (key, target) in targets {
            if !target.movable() || excluded.contains(&key) {
                continue;
            }
            let impulse = self.impulse_at(target.position());
            if impulse != Vec3::ZERO {
                target.apply_impulse(impulse);
                count += 1;
            }
        }
        count
    }
}

impl World {
    /// Push all affected dynamic bodies except the supplied body indices.
    pub fn explode(&mut self, blast: &Explosion, excluded: &[usize]) -> usize {
        blast.apply(self.bodies.iter_mut().enumerate(), excluded)
    }
}
