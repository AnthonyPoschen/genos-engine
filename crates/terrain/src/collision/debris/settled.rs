//! Keep selected fragments as static ground until a launch or loss of support.
use super::{vertical_hit, Hull, Quat, Rubble, Vec3};

impl Rubble {
    pub(in crate::collision) fn keep_support(&mut self, ids: &[usize]) {
        for id in ids {
            if let Some(f) = self.fragments.get(id) {
                if !self.fixed.contains_key(&f.body) && self.settling.insert(f.body) {
                    let b = &mut self.world.bodies[f.body];
                    if f.half.z.min(f.half.x) < f.half.y * 0.25 {
                        b.angular_velocity += b.velocity * 1.35;
                    }
                }
            }
        }
    }

    pub(super) fn fix_sleepers(&mut self, dt: f32, ground: &dyn Fn(Vec3) -> Option<f32>) {
        self.settling.retain(|&index| {
            let body = &mut self.world.bodies[index];
            if !body.sleeping || super::on_roof(self.last_hull, self.origin, body.position) {
                return true;
            }
            if let Some(y) = ground(body.position + self.origin) {
                if roll_to_floor(body, y - self.origin.y, dt) {
                    self.world.reindex(index);
                    return true;
                }
            }
            self.fixed.insert(index, body.inverse_mass);
            body.inverse_mass = 0.;
            body.sleeping = false;
            body.velocity = Vec3::ZERO;
            body.angular_velocity = Vec3::ZERO;
            self.world.reindex(index);
            false
        });
    }

    pub(in crate::collision) fn fixed_height(&self, feet: Vec3, step: f32) -> f32 {
        if self.fixed.is_empty() {
            return feet.y;
        }
        let mut top = feet.y;
        for &index in self.fixed.keys() {
            let body = &self.world.bodies[index];
            let genos_physics::Shape::Box { half_extents: half } = body.shape else {
                continue;
            };
            let delta = feet - self.origin - body.position;
            if delta.x * delta.x + delta.z * delta.z > half.length_squared() {
                continue;
            }
            if let Some(y) = vertical_hit(delta, body.orientation, half) {
                if y <= step {
                    top = top.max(feet.y + y);
                }
            }
        }
        top
    }

    pub(in crate::collision) fn launch_fixed(
        &mut self,
        center: Vec3,
        radius: f32,
        speed: f32,
    ) -> usize {
        if !(radius.is_finite() && radius > 0. && speed.is_finite() && speed > 0.) {
            return 0;
        }
        let mut count = 0;
        self.fixed.retain(|&index, inverse| {
            let b = &mut self.world.bodies[index];
            let d = self.origin + b.position - center;
            let distance = d.length();
            if !distance.is_finite() || distance >= radius {
                return true;
            }
            let direction = Vec3::new(d.x, d.y.abs() + 0.25, d.z).normalize();
            b.inverse_mass = *inverse;
            b.sleep_time = 0.;
            b.sleeping = false;
            b.velocity = direction * (speed * (1. - distance / radius));
            b.angular_velocity = b.velocity.cross(Vec3::Y) * 0.6;
            self.world.reindex(index);
            self.settling.insert(index);
            count += 1;
            false
        });
        count
    }
}

// A thin piece that stops balanced on an edge rolls onto its broad face.
// Keep the lowest corner on the terrain. Leave pieces in piles where they rested.
fn roll_to_floor(body: &mut genos_physics::Body, floor: f32, dt: f32) -> bool {
    let genos_physics::Shape::Box { half_extents: h } = body.shape else {
        return false;
    };
    if h.x.min(h.z) >= h.y * 0.25 {
        return false;
    }
    let extent = |q: Quat| {
        q.rotate(Vec3::X).y.abs() * h.x
            + q.rotate(Vec3::Y).y.abs() * h.y
            + q.rotate(Vec3::Z).y.abs() * h.z
    };
    let q = body.orientation;
    if (body.position.y - extent(q) - floor).abs() > 0.015 {
        return false;
    }
    let mut face = q.rotate(if h.x < h.z { Vec3::X } else { Vec3::Z });
    if face.y < 0. {
        face = -face;
    }
    let remaining = face.y.min(1.).acos();
    let angle = remaining.min(dt * 9.);
    let turn = Quat::from_axis_angle(face.cross(Vec3::Y), angle);
    let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| turn.rotate(q.rotate(v)));
    body.orientation = Hull {
        center: Vec3::ZERO,
        axes,
    }
    .orientation();
    body.position.y = floor + extent(body.orientation);
    remaining > angle
}
