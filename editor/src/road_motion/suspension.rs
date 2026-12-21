//! Vertical, pitch and roll dynamics for the terrain preview. The terrain
//! supplies four moving supports. Each wheel rate is measured at the tyre.
use super::{Axles, Ground, Pose};
use genos_scene::Vec3;

mod compliant;
mod tyre;
pub(crate) use tyre::TyreSpring;

#[derive(Clone, Copy)]
pub(crate) struct WheelTuning {
    pub roll_centers_m: [f32; 2],
    pub friction_n: [f32; 2],
    pub unsprung_kg: f32,
    pub tyre: TyreSpring,
    pub rim_radius_m: Option<f32>,
    pub tyre_damping_ns_m: f32,
    pub relief_mps: f32,
    pub compression_limit_n: f32,
    pub rebound_limit_n: f32,
}

const G: f32 = 9.81;
#[derive(Clone, Copy)]
pub(crate) struct Tuning {
    pub wheel: Option<WheelTuning>,
    pub mass_kg: f32,
    pub spring_n_m: [f32; 2],
    pub compression_ns_m: f32,
    pub rebound_ns_m: f32,
    pub bump_damping_ns_m: f32,
    pub anti_roll_nm_rad: [f32; 2],
    pub cg_right_m: f32,
    pub cg_forward_m: f32,
    pub roll_arm_m: f32,
    pub cg_height_m: f32,
    pub bump_m: f32,
    pub droop_m: f32,
    pub grip: f32,
}

use super::traction::Patch;
use genos_physics::Body;

#[derive(Clone, Copy)]
pub(crate) struct Suspension {
    pub tune: Tuning,
    pub(super) curb_mass: f32,
    pub(super) curb_cg: Vec3,
    pub(super) curb_load: [f32; 4],
    pub(super) cg: Vec3,
    pub offset: Vec3,
    pub travel: [f32; 4],
    pub(super) wheel_speed: [f32; 4],
    pub(super) deflection: [f32; 4],
    pub solid: [(Vec3, Vec3, f32); 4],
    pub loads: [f32; 4],
    pub(super) spring: [f32; 4],
    pub(super) damper: [f32; 4],
    pub(super) friction: [f32; 4],
    pub(super) compression_rate: [f32; 4],
    pub(super) patches: [Patch; 4],
    pub lateral: f32,
    pub longitudinal: f32,
}

impl Suspension {
    pub(super) fn new(tune: Tuning, pose: &Pose, axles: &Axles) -> Self {
        let cg = Vec3::new(tune.cg_right_m, tune.cg_height_m, -tune.cg_forward_m);
        let front = 0.5 + tune.cg_forward_m / axles.wheelbase;
        let right = 0.5 + tune.cg_right_m / axles.track;
        // With no measured diagonal weights, split each axle in the same ratio.
        let axle_share = [front, front, 1. - front, 1. - front];
        let preload = std::array::from_fn(|i| {
            tune.mass_kg * G * axle_share[i] * if i % 2 == 0 { 1. - right } else { right }
        });
        let [fl, fr, rl, rr] = pose.hubs.map(|h| h.y);
        let warp = (fl - fr - rl + rr) * 0.25;
        Self {
            curb_mass: tune.mass_kg,
            curb_cg: cg,
            curb_load: preload,
            cg,
            tune,
            offset: Vec3::ZERO,
            travel: [warp, -warp, -warp, warp].map(|d| d.clamp(-tune.droop_m, tune.bump_m)),
            solid: [(Vec3::ZERO, Vec3::ZERO, 0.); 4],
            loads: preload,
            wheel_speed: [0.; 4],
            deflection: preload.map(|load| tune.wheel.map_or(0., |w| w.tyre.depth(load))),
            spring: preload.map(|load| load - tune.wheel.map_or(0., |w| w.unsprung_kg * G)),
            damper: [0.; 4],
            friction: [0.; 4],
            compression_rate: [0.; 4],
            patches: [Patch::default(); 4],
            lateral: 0.,
            longitudinal: 0.,
        }
    }

    pub(super) fn grip(&self) -> f32 {
        self.patches.iter().map(|p| p.limit).sum::<f32>() / self.tune.mass_kg
    }

    fn spring_force(&mut self, i: usize, track: f32) -> (f32, f32) {
        let t = self.tune;
        let x = self.travel[i];
        let stop = ((x / t.bump_m - 0.6) / 0.4).clamp(0., 1.);
        self.spring[i] = self.curb_load[i] - t.wheel.map_or(0., |w| w.unsprung_kg * G)
            + t.spring_n_m[i / 2] * (x + 2. * t.bump_m * stop.powi(3));
        let bar = t.anti_roll_nm_rad[i / 2] * (x - self.travel[i ^ 1]) / track.powi(2);
        (bar, t.compression_ns_m + t.bump_damping_ns_m * stop.powi(2))
    }

    // The tyre can push against the road but cannot pull it up on rebound.
    fn tyre_loads(&mut self, wheel: WheelTuning, previous: [f32; 4], dt: f32) {
        self.loads = std::array::from_fn(|i| {
            let x = self.deflection[i];
            let rate = (x - previous[i]) / dt;
            (wheel.tyre.force(x) + wheel.tyre_damping_ns_m * rate).max(0.)
        });
    }

    fn contact_shift(&mut self, i: usize, track: f32, forward: Vec3) -> Vec3 {
        let Some(wheel) = self.tune.wheel else { return Vec3::ZERO };
        let side = if i.is_multiple_of(2) { -1. } else { 1. };
        let slope = side * wheel.roll_centers_m[i / 2] * 2. / track;
        let tangent = Vec3::new(-forward.z, 0., forward.x) * slope;
        self.patches[i].travel_axis = Vec3::Y + tangent;
        // Integrate the same lateral slope used for contact velocity.
        // The spindle has its own path.
        tangent * self.travel[i]
    }

    pub(super) fn support(
        &mut self,
        axles: &Axles,
        pose: &mut Pose,
        body: &mut Body,
        ground: &Ground<'_>,
        dt: f32,
    ) -> Option<()> {
        let t = self.tune;
        let up = body.orientation.rotate(Vec3::Y);
        let nose = body.orientation.rotate(-Vec3::Z);
        let forward = Vec3::new(nose.x, 0., nose.z).normalize();
        let old = self.travel;
        self.solid = [(Vec3::ZERO, Vec3::ZERO, 0.); 4];
        let mut compression = [0.; 4];
        let previous_deflection = self.deflection;
        let mut arms = axles.offsets();
        let right = body.orientation.rotate(Vec3::X);
        let rim = (right * right.y - Vec3::Y).normalize() * axles.radius;
        let mut depth = 0_f32;
        for (i, arm) in arms.iter_mut().enumerate() {
            let mount = body
                .orientation
                .rotate(*arm + Vec3::Y * axles.radius - self.cg);
            let shift = self.contact_shift(i, axles.track, forward);
            let mut hub = body.position + mount + shift;
            let (mut level, mut point) = axles.rolling_contact(hub, forward, ground)?;
            let width = right * axles.radius * 0.31;
            for side in [width, -width] {
                if let Some((h, at)) = axles.rolling_contact(hub + side, forward, ground) {
                    if h - side.y > level {
                        level = h - side.y;
                        point = at;
                    }
                }
            }
            self.patches[i].point = point;
            let height = level - axles.radius - rim.y;
            let gap = height - hub.y;
            hub.y = height;
            pose.hubs[i] = hub;
            let x = if up.y > 0. {
                gap / up.y.max(0.1)
            } else {
                -t.droop_m - 1.
            };
            compression[i] = x;
            if let Some(wheel) = t.wheel {
                let loaded = wheel.tyre.depth(self.curb_load[i]);
                self.deflection[i] = if up.y > 0. {
                    (loaded + gap - self.travel[i] * up.y).clamp(0., axles.radius)
                } else {
                    0.
                };
            } else {
                self.travel[i] = x.clamp(-t.droop_m, t.bump_m);
                if up.y > 0. {
                    depth = depth.max(gap - t.bump_m * up.y);
                }
            }
            *arm = mount + rim;
            if t.wheel.is_some() {
                *arm += shift;
                arm.y = level - axles.radius - body.position.y;
            } else {
                *arm += up * self.travel[i];
            }
            self.patches[i].arm = *arm;
            self.patches[i].normal =
                super::contact::normal_at(body.position + *arm, ground, axles.radius);
        }
        let [fl, fr, rl, rr] = pose.hubs.map(|p| p.y);
        let grade = ((fr - fl) + (rr - rl)) / (2. * axles.track);
        let pitch = (fl + fr - rl - rr) / (2. * axles.wheelbase);
        self.offset = Vec3::new(
            body.position.y + body.orientation.rotate(Vec3::Y * axles.radius - self.cg).y
                - (fl + fr + rl + rr) * 0.25,
            nose.y.clamp(-1., 1.).asin() - pitch.clamp(-1., 1.).asin(),
            right.y.atan2(up.y) - grade.clamp(-1., 1.).asin(),
        );
        if let Some(wheel) = t.wheel {
            self.tyre_loads(wheel, previous_deflection, dt);
            return Some(());
        }
        let weight = self.curb_mass * G;
        for (i, arm) in arms.into_iter().enumerate() {
            let x = self.travel[i];
            let speed = (x - old[i]) / dt;
            let (bar, compression_rate) = self.spring_force(i, axles.track);
            let damping = if speed > 0. {
                compression_rate
            } else {
                t.rebound_ns_m
            };
            self.damper[i] = (speed * damping).clamp(-weight, weight);
            self.compression_rate[i] = speed;
            self.loads[i] = if compression[i] < -t.droop_m {
                0.
            } else {
                (self.spring[i] + self.damper[i] + bar).max(0.)
            };
            body.apply_impulse(arm, self.patches[i].normal * (self.loads[i] * dt));
        }
        if depth > 0. {
            self.resolve_bump_stops(body, compression, dt);
            body.position.y += depth;
        }
        Some(())
    }

    fn resolve_bump_stops(&mut self, body: &mut Body, compression: [f32; 4], dt: f32) {
        // At full compression the remaining load goes through the stop.
        // Resolve relative velocity at the mount, including body rotation.
        for _ in 0..4 {
            for (i, p) in self.patches.iter().enumerate() {
                if compression[i] < self.tune.bump_m {
                    continue;
                }
                let closing = (-body.velocity_at(p.arm).dot(p.normal)).max(0.);
                let impulse = closing / body.inverse_effective_mass(p.arm, p.normal);
                self.loads[i] += impulse / dt;
                body.apply_impulse(p.arm, p.normal * impulse);
            }
        }
    }
}
