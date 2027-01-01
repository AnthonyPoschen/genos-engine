//! Vertical wheel momentum is independent. Planar motion and rotation
//! still carry the whole vehicle, including the wheels.
use super::{Body, Suspension, Vec3, WheelTuning};

impl Suspension {
    pub(in crate::road_motion) fn compliant_support(
        &mut self,
        wheel: WheelTuning,
        body: &mut Body,
        track: f32,
        dt: f32,
        gravity_y: f32,
    ) {
        let t = self.tune;
        let mut damping = [0.; 4];
        for (i, rate) in damping.iter_mut().enumerate() {
            let p = self.patches[i];
            let (bar, compression) = self.spring_force(i, track);
            *rate = compression;
            let normal = p.normal * self.loads[i];
            let force = self.spring[i] + bar;
            let vertical = normal.dot(p.travel_axis) - force;
            self.wheel_speed[i] += (vertical / wheel.unsprung_kg + gravity_y) * dt;
            self.apply_chassis(body, wheel, p.arm, (normal - Vec3::Y * vertical) * dt);
        }

        // Solve damping at the end-of-step relative velocity so a light
        // wheel cannot reverse direction purely from a damper impulse.
        self.damper.fill(0.);
        self.friction.fill(0.);
        for _ in 0..4 {
            for (i, &compression) in damping.iter().enumerate() {
                let arm = self.patches[i].arm;
                let mobility = self.mobility(body, wheel, arm);
                let previous = self.damper[i] + self.friction[i];
                let free = self.wheel_speed[i] - body.velocity_at(arm).y + previous * dt * mobility;
                // Static friction can hold the linkage still. Above breakaway,
                // solve the damper at the speed left after sliding friction.
                let limit_n = wheel.friction_n[i / 2];
                let friction = (free / (dt * mobility)).clamp(-limit_n, limit_n);
                let (rate, limit) = if free > 0. {
                    (compression, wheel.compression_limit_n)
                } else {
                    (t.rebound_ns_m, wheel.rebound_limit_n)
                };
                let speed = (free - friction * dt * mobility) / (1. + rate * dt * mobility);
                let force = (speed.abs().min(wheel.relief_mps) * rate)
                    .min(limit)
                    .copysign(speed);
                self.exchange(body, wheel, i, (force + friction - previous) * dt);
                self.friction[i] = friction;
                self.damper[i] = force;
            }
        }
    }

    // The wheel masses are centred between the axles. Vertical impulses
    // rotate the sprung mass about its own centre, while horizontal impulses
    // still act about the combined centre. Keep velocity at the combined CG.
    fn sprung_offset(&self, body: &Body, wheel: WheelTuning) -> Vec3 {
        let wheels = 4. * wheel.unsprung_kg;
        body.orientation.rotate(Vec3::new(self.cg.x, 0., self.cg.z))
            * (wheels / (self.tune.mass_kg - wheels))
    }

    fn mobility(&self, body: &Body, wheel: WheelTuning, arm: Vec3) -> f32 {
        let sprung = self.tune.mass_kg - 4. * wheel.unsprung_kg;
        body.inverse_effective_mass(arm - self.sprung_offset(body, wheel), Vec3::Y) - body.inverse_mass
            + sprung.recip()
            + wheel.unsprung_kg.recip()
    }

    pub(in crate::road_motion) fn apply_chassis(
        &self,
        body: &mut Body,
        wheel: WheelTuning,
        arm: Vec3,
        impulse: Vec3,
    ) {
        let sprung = self.tune.mass_kg - 4. * wheel.unsprung_kg;
        let offset = self.sprung_offset(body, wheel);
        let before = body.angular_velocity;
        let vertical = Vec3::Y * impulse.y;
        body.apply_impulse(arm, impulse - vertical);
        body.apply_impulse(arm - offset, vertical);
        body.velocity.y += impulse.y * (sprung.recip() - body.inverse_mass)
            - (body.angular_velocity - before).cross(offset).y;
    }

    fn exchange(&mut self, body: &mut Body, wheel: WheelTuning, i: usize, impulse: f32) {
        self.apply_chassis(body, wheel, self.patches[i].arm, Vec3::Y * impulse);
        self.wheel_speed[i] -= impulse / wheel.unsprung_kg;
    }

    pub(in crate::road_motion) fn advance_wheels(
        &mut self,
        wheel: WheelTuning,
        body: &mut Body,
        dt: f32,
    ) {
        let t = self.tune;
        for _ in 0..4 {
            for i in 0..4 {
                let arm = self.patches[i].arm;
                let speed = self.wheel_speed[i] - body.velocity_at(arm).y;
                let next = self.travel[i] + dt * speed;
                let excess = next - next.clamp(-t.droop_m, t.bump_m);
                if excess != 0. {
                    let impulse = excess / (dt * self.mobility(body, wheel, arm));
                    self.exchange(body, wheel, i, impulse);
                }
            }
        }
        for (i, p) in self.patches.iter().enumerate() {
            self.compression_rate[i] = self.wheel_speed[i] - body.velocity_at(p.arm).y;
            self.travel[i] =
                (self.travel[i] + self.compression_rate[i] * dt).clamp(-t.droop_m, t.bump_m);
        }
    }
}
