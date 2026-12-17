//! Vertical, pitch and roll dynamics for the terrain preview. The terrain
//! supplies four moving supports. Each wheel rate is measured at the tyre.
use super::{Axles, Pose};
use genos_scene::{Mat4, Vec3};

const G: f32 = 9.81;
const CORNERS: [f32; 4] = [1., -1., -1., 1.];

#[derive(Clone, Copy)]
pub(crate) struct Tuning {
    pub mass_kg: f32,
    pub spring_n_m: f32,
    pub compression_ns_m: f32,
    pub rebound_ns_m: f32,
    pub bump_damping_ns_m: f32,
    pub anti_roll_nm_rad: f32,
    pub roll_arm_m: f32,
    pub cg_height_m: f32,
    pub bump_m: f32,
    pub droop_m: f32,
    pub grip: f32,
}

#[derive(Clone, Copy)]
struct Road {
    // Centre height at the hubs, nose-up angle, right-side-up angle.
    plane: Vec3,
    warp: f32,
}

impl Road {
    fn sample(pose: &Pose) -> Self {
        let [fl, fr, rl, rr] = pose.hubs.map(|hub| hub.y);
        Self {
            plane: Vec3::new(
                0.25 * ((fl + fr) + (rl + rr)),
                (-pose.road.cols[9]).clamp(-1., 1.).asin(),
                pose.road.cols[1].atan2(pose.road.cols[5]),
            ),
            warp: 0.25 * ((fl - fr) - (rl - rr)),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Suspension {
    pub tune: Tuning,
    road: Road,
    // Relative displacement, but inertial velocity. A rising road compresses
    // the springs before the body has time to follow it.
    pub offset: Vec3,
    pub(super) velocity: Vec3,
    pub travel: [f32; 4],
    pub loads: [f32; 4],
    pub(super) spring: [f32; 4],
    pub(super) damper: [f32; 4],
    pub(super) compression_rate: [f32; 4],
    pub lateral: f32,
    pub longitudinal: f32,
}

impl Suspension {
    pub(super) fn new(tune: Tuning, pose: &Pose) -> Self {
        let road = Road::sample(pose);
        Self {
            tune,
            road,
            offset: Vec3::ZERO,
            velocity: Vec3::ZERO,
            travel: CORNERS.map(|sign| (sign * road.warp).clamp(-tune.droop_m, tune.bump_m)),
            loads: [tune.mass_kg * G * 0.25; 4],
            spring: [tune.mass_kg * G * 0.25; 4],
            damper: [0.; 4],
            compression_rate: [0.; 4],
            lateral: 0.,
            longitudinal: 0.,
        }
    }

    pub(super) fn grade(&self) -> f32 {
        G * self.road.plane.y.sin()
    }

    pub(super) fn grip(&self) -> f32 {
        let load = self.loads.iter().sum::<f32>() / self.tune.mass_kg;
        self.tune.grip * load.min(G)
    }

    fn forces(&mut self, axles: &Axles, arms: [Vec3; 4], road: Road, dt: f32) -> Vec3 {
        let t = self.tune;
        let weight = t.mass_kg * G;
        let mut force = Vec3::new(
            -weight,
            t.mass_kg * self.longitudinal * t.cg_height_m,
            t.mass_kg * (self.lateral + G * road.plane.z.sin()) * t.roll_arm_m,
        );
        let twist = road.warp - self.road.warp;
        let diff = road.plane - self.road.plane;
        self.offset -= diff;
        let compression: [f32; 4] =
            std::array::from_fn(|i| CORNERS[i] * road.warp - arms[i].dot(self.offset));
        for (i, arm) in arms.into_iter().enumerate() {
            let x = compression[i];
            let velocity = (arm.dot(diff) + twist * CORNERS[i]) / dt - arm.dot(self.velocity);
            let stop = ((x / t.bump_m - 0.6) / 0.4).clamp(0., 1.);
            let damping = if velocity > 0. {
                t.compression_ns_m + t.bump_damping_ns_m * stop.powi(2)
            } else {
                t.rebound_ns_m
            };
            let damper = (velocity * damping).clamp(-0.5 * weight, 0.5 * weight);
            let bar = t.anti_roll_nm_rad * (x - compression[i ^ 1]) / axles.track.powi(2);
            let spring = t.spring_n_m * (x.min(t.bump_m) + 2. * t.bump_m * stop.powi(3));
            self.spring[i] = weight * 0.25 + spring;
            self.damper[i] = damper;
            self.compression_rate[i] = velocity;
            // The ground can only push. A fully extended wheel has no grip.
            self.loads[i] = if x < -t.droop_m {
                0.
            } else {
                (weight * 0.25 + spring + damper + bar).clamp(0., weight)
            };
            force += arm * self.loads[i];
        }
        force
    }

    pub(super) fn integrate(&mut self, axles: &Axles, pose: &mut Pose, yaw: f32, dt: f32) {
        let road = Road::sample(pose);
        let t = self.tune;
        let arms = axles.offsets().map(|p| Vec3::new(1., -p.z, p.x));
        let force = self.forces(axles, arms, road, dt);
        self.road = road;
        let pitch_inertia = t.mass_kg * (0.40 * axles.wheelbase).powi(2);
        let roll_inertia = t.mass_kg * (0.42 * axles.track).powi(2);
        self.velocity += Vec3::new(
            force.x / t.mass_kg,
            force.y / pitch_inertia,
            force.z / roll_inertia,
        ) * dt;
        self.offset += self.velocity * dt;
        self.place(axles, pose, yaw);
    }

    /// Hold the last clear attitude while the tyres pull away from a contact.
    pub(super) fn constrain(&mut self, previous: &Self, axles: &Axles, pose: &mut Pose, yaw: f32) {
        self.offset = previous.offset;
        self.velocity = Vec3::ZERO;
        self.place(axles, pose, yaw);
    }

    pub(super) fn lift(&mut self, distance: f32, axles: &Axles, pose: &mut Pose, yaw: f32) {
        self.offset.x += distance;
        self.place(axles, pose, yaw);
    }

    fn place(&mut self, axles: &Axles, pose: &mut Pose, yaw: f32) {
        let t = self.tune;
        let attitude = self.road.plane + self.offset;
        let hub_height = Vec3::Y * axles.radius;
        let mut pivot = pose.road.transform_point(hub_height);
        pivot.y = attitude.x;
        pose.body = Mat4::from_translation(pivot)
            * Mat4::from_axis_angle(Vec3::Y, -yaw)
            * Mat4::from_axis_angle(Vec3::X, attitude.y)
            * Mat4::from_axis_angle(Vec3::Z, attitude.z)
            * Mat4::from_translation(-hub_height);
        // Project the actual transformed mounts onto the four contacts. On a
        // diagonal step the linear force model alone cannot bound wheel travel.
        let up = pose.body.transform_vector(Vec3::Y).y.max(0.2);
        let required: [f32; 4] = std::array::from_fn(|i| {
            let mount = pose.body.transform_point(axles.offsets()[i] + hub_height);
            (pose.hubs[i].y - mount.y) / up
        });
        let lift = required.iter().copied().fold(t.bump_m, f32::max) - t.bump_m;
        if lift > 0. {
            pose.body.cols[13] += lift * up;
            self.offset.x += lift * up;
            self.velocity.x = self.velocity.x.max(0.);
        }
        self.travel = required.map(|d| (d - lift).clamp(-t.droop_m, t.bump_m));
    }
}
