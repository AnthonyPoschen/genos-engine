mod loose;
mod settled;

use super::Hull;
use genos_math::{Mat4, Quat, Vec3};
use genos_physics::{Body, Presence, World, GRAVITY};
use std::collections::{BTreeMap, BTreeSet};

const CHASSIS_LAYER: u16 = 3;
const STEP: f32 = 1. / 120.;
const PATCH: f32 = 3.;

#[derive(Debug)]
struct Fragment {
    body: usize,
    rest: Vec3,
    inverse_rest: Mat4,
    half: Vec3,
}

#[derive(Debug)]
pub struct Rubble {
    world: World,
    origin: Vec3,
    fragments: BTreeMap<usize, Fragment>,
    settling: BTreeSet<usize>,
    fixed: BTreeMap<usize, f32>,
    loose: loose::Loose,
    patches: BTreeSet<(u32, u32)>,
    walls: Vec<usize>,
    chassis: Option<usize>,
    last_hull: Option<Hull>,
}

impl Default for Rubble {
    fn default() -> Self {
        let mut world = World::new(GRAVITY);
        world.set_layer_pair(CHASSIS_LAYER, 0, false);
        Self {
            world,
            origin: Vec3::ZERO,
            fragments: BTreeMap::new(),
            settling: BTreeSet::new(),
            fixed: BTreeMap::new(),
            loose: loose::Loose::default(),
            patches: BTreeSet::new(),
            walls: Vec::new(),
            chassis: None,
            last_hull: None,
        }
    }
}

impl Rubble {
    pub fn spawn(&mut self, id: usize, center: Vec3, half: Vec3, velocity: Vec3, mass_kg: f32) {
        self.spawn_rotated(id, center, half, velocity, mass_kg, 0.);
    }

    pub fn spawn_rotated(
        &mut self,
        id: usize,
        center: Vec3,
        half: Vec3,
        velocity: Vec3,
        mass_kg: f32,
        yaw: f32,
    ) {
        if self.fragments.is_empty() && self.walls.is_empty() {
            self.origin = center;
        }
        let mut body = Body::cuboid(center - self.origin, mass_kg, half);
        body.velocity = velocity;
        body.orientation = Quat::from_axis_angle(Vec3::Y, yaw);
        body.angular_velocity = velocity.cross(Vec3::Y) * 0.6;
        body.friction = 0.28;
        body.restitution = 0.08;
        let body = self.world.insert(body);
        self.fragments.insert(
            id,
            Fragment {
                body,
                rest: center,
                inverse_rest: Mat4::from_axis_angle(Vec3::Y, -yaw),
                half,
            },
        );
    }

    pub fn set_walls(&mut self, walls: &[Hull]) {
        if self.fragments.is_empty() && !walls.is_empty() {
            self.origin = walls[0].center;
        }
        let remaining: BTreeSet<_> = walls
            .iter()
            .map(|hull| {
                let center = hull.center - self.origin;
                [center.x.to_bits(), center.y.to_bits(), center.z.to_bits()]
            })
            .collect();
        for &index in &self.walls {
            let wall = &self.world.bodies[index];
            let center = wall.position;
            if wall.presence == Presence::Culled
                || remaining.contains(&[center.x.to_bits(), center.y.to_bits(), center.z.to_bits()])
            {
                continue;
            }
            let genos_physics::Shape::Box { half_extents } = wall.shape else {
                continue;
            };
            let radius = half_extents.length() + 1.5;
            for fragment in self.fragments.values() {
                let body = &mut self.world.bodies[fragment.body];
                if (body.position - center).length_squared() > radius * radius {
                    continue;
                }
                if let Some(inverse_mass) = self.fixed.remove(&fragment.body) {
                    body.inverse_mass = inverse_mass;
                    self.settling.insert(fragment.body);
                } else if !body.sleeping {
                    continue;
                }
                body.sleeping = false;
                body.sleep_time = 0.;
                self.world.reindex(fragment.body);
            }
        }
        for (slot, &hull) in walls.iter().enumerate() {
            let mut body = box_body(hull, self.origin, 0.);
            body.friction = 0.7;
            if let Some(&index) = self.walls.get(slot) {
                self.world.bodies[index] = body;
            } else {
                self.walls.push(self.world.insert(body));
            }
        }
        for &index in self.walls.iter().skip(walls.len()) {
            self.world.remove(index);
        }
        self.world.refit();
    }

    /// Advance local rigid bodies and return the change in chassis velocity in world axes.
    pub fn step(
        &mut self,
        dt: f32,
        ground: &dyn Fn(Vec3) -> Option<f32>,
        vehicle: Option<(Hull, Vec3, f32)>,
    ) -> Vec3 {
        if self.fragments.is_empty() || dt <= 0. || !dt.is_finite() {
            return Vec3::ZERO;
        }
        let Some((hull, velocity, mass)) = vehicle else {
            if let (Some(index), Some(_)) = (self.chassis, self.last_hull.take()) {
                self.world.wake(index);
                self.world.remove(index);
            }
            self.advance(dt, ground, None);
            return Vec3::ZERO;
        };
        let mut body = box_body(hull, Vec3::ZERO, mass);
        body.velocity = velocity;
        if let Some(previous) = self.last_hull {
            for (old, new) in previous.axes.into_iter().zip(hull.axes) {
                body.angular_velocity += old.normalize().cross(new.normalize()) * (0.5 / dt);
            }
        }
        self.step_with_body(dt, ground, hull, &mut body);
        body.velocity - velocity
    }

    /// Transfer only the contact impulses. The caller owns chassis motion and external forces.
    pub fn step_with_body(
        &mut self,
        dt: f32,
        ground: &dyn Fn(Vec3) -> Option<f32>,
        hull: Hull,
        body: &mut Body,
    ) {
        if self.fragments.is_empty() || dt <= 0. || !dt.is_finite() {
            return;
        }
        let [width, height, depth] = hull.axes.map(Vec3::length);
        let half = Vec3::new(width, height, depth);
        let offset = hull.center - body.position;
        let mut proxy =
            Body::cuboid(hull.center - self.origin, body.mass(), half).with_layer(CHASSIS_LAYER);
        proxy.orientation = body.orientation;
        proxy.velocity = body.velocity_at(offset);
        proxy.angular_velocity = body.angular_velocity;
        proxy.restitution = body.restitution;
        proxy.friction = body.friction;
        let index = self.place_vehicle(hull, &proxy);
        let (linear, angular) = self.advance(dt, ground, Some(index));
        body.apply_impulse(offset, linear * body.mass());
        body.angular_velocity += angular;
    }

    fn place_vehicle(&mut self, hull: Hull, proxy: &Body) -> usize {
        let index = if let Some(index) = self.chassis {
            if proxy.velocity.length_squared() > 0.0001
                || proxy.angular_velocity.length_squared() > 0.0001
            {
                self.world.wake(index);
            }
            self.world.bodies[index] = *proxy;
            if self.last_hull.is_none() {
                self.world.reindex(index);
            }
            index
        } else {
            let index = self.world.insert(*proxy);
            self.chassis = Some(index);
            index
        };
        self.last_hull = Some(hull);
        index
    }

    fn advance(
        &mut self,
        dt: f32,
        ground: &dyn Fn(Vec3) -> Option<f32>,
        vehicle: Option<usize>,
    ) -> (Vec3, Vec3) {
        let mut linear = Vec3::ZERO;
        let mut angular = Vec3::ZERO;
        let mut remaining = dt.min(0.125);
        while remaining > 1e-7 {
            let step = remaining.min(STEP);
            self.add_ground(ground);
            let free_motion = vehicle.map(|index| {
                self.world.bodies[index].velocity -= GRAVITY * step;
                let mut free = self.world.bodies[index];
                free.velocity += GRAVITY * step;
                free.advance_rotation(step);
                (index, free.velocity, free.angular_velocity)
            });
            genos_physics::step(&mut self.world, step);
            self.break_loose();
            self.fix_sleepers(step,ground);
            if let Some((index, velocity, spin)) = free_motion {
                let solved = &self.world.bodies[index];
                linear += solved.velocity - velocity;
                angular += solved.angular_velocity - spin;
            }
            remaining -= step;
        }
        (linear, angular)
    }

    fn add_ground(&mut self, ground: &dyn Fn(Vec3) -> Option<f32>) {
        for fragment in self.fragments.values() {
            let body = &self.world.bodies[fragment.body];
            if body.sleeping || body.inverse_mass == 0. {
                continue;
            }
            let center = body.position;
            let x = (center.x / PATCH + 0.5).floor() * PATCH;
            let z = (center.z / PATCH + 0.5).floor() * PATCH;
            let key = (x.to_bits(), z.to_bits());
            if self.patches.contains(&key) {
                continue;
            }
            let sample = self.origin + Vec3::new(x, center.y, z);
            let Some(y) = ground(sample) else {
                continue;
            };
            let slope = |axis: Vec3| {
                let lo = ground(sample - axis * (0.5 * PATCH)).unwrap_or(y);
                let hi = ground(sample + axis * (0.5 * PATCH)).unwrap_or(y);
                (hi - lo) / PATCH
            };
            let up = Vec3::new(-slope(Vec3::X), 1., -slope(Vec3::Z)).normalize();
            let mut floor = Body::cuboid(
                Vec3::new(x, y - self.origin.y, z) - up * 0.5,
                0.,
                Vec3::new(0.5 * PATCH / up.y, 0.5, 0.5 * PATCH / up.y),
            );
            floor.orientation = Quat::new(up.z, 0., -up.x, 1. + up.y).normalize();
            floor.friction = 0.76;
            self.world.insert(floor);
            self.patches.insert(key);
        }
    }

    /// The tread solver already applied the opposite impulse at this point.
    /// Only push a fragment whose top actually supported that contact.
    pub(super) fn apply_support_impulse(&mut self, at: Vec3, impulse: Vec3) {
        if impulse.length_squared() <= 0. {
            return;
        }
        let point = at - self.origin;
        for f in self.fragments.values() {
            let body = &self.world.bodies[f.body];
            if self.fixed.contains_key(&f.body) { continue; }
            let arm = point - body.position;
            if arm.length_squared() > f.half.length_squared() + 0.01 {
                continue;
            }
            if vertical_hit(arm, body.orientation, f.half).is_some_and(|y| y.abs() < 0.005) {
                self.world.wake(f.body);
                self.world.bodies[f.body].apply_impulse(arm, impulse);
                break;
            }
        }
    }

    /// Return the upper surface of a supported fragment above the local terrain.
    #[must_use]
    pub fn height(&self, at: Vec3) -> Option<f32> {
        self.height_below(at, f32::INFINITY)
    }

    // Check reach before taking the highest support. A piece above the
    // wheel must not hide a reachable tread under it.
    pub(super) fn height_below(&self, at: Vec3, ceiling: f32) -> Option<f32> {
        let mut top = None;
        let local = at - self.origin;
        for fragment in self.fragments.values() {
            let body = &self.world.bodies[fragment.body];
            if body.inverse_mass > 0. && !body.sleeping && (body.normal_impulse <= 0. || body.velocity.y.abs() > 0.4) {
                continue;
            }
            let offset = local - body.position;
            if offset.x * offset.x + offset.z * offset.z > fragment.half.length_squared() {
                continue;
            }
            if on_roof(self.last_hull, self.origin, body.position) {
                continue;
            }
            if let Some(y) = vertical_hit(offset, body.orientation, fragment.half) {
                if y >= 0. && at.y + y <= ceiling {
                    top = Some(top.unwrap_or(at.y).max(at.y + y));
                }
            }
        }
        top
    }

    /// Map the original world-space vertices into their current world pose.
    #[must_use]
    pub fn pose(&self, id: usize) -> Option<Mat4> {
        let fragment = self.fragments.get(&self.loose.body_id(id)?)?;
        let body = &self.world.bodies[fragment.body];
        let rotation = Mat4::from_quat(body.orientation) * fragment.inverse_rest;
        let translation = self.origin + body.position - rotation.transform_vector(fragment.rest);
        Some(Mat4::from_translation(translation) * rotation)
    }

    #[must_use]
    pub fn stats(&self) -> (usize, usize, f32) {
        let mut mass = 0.;
        let mut awake = 0;
        let mut count = 0;
        for (_, fragment) in self.fragments.range(..loose::FIRST) {
            count += 1;
            let body = &self.world.bodies[fragment.body];
            if let Some(inverse) = self.fixed.get(&fragment.body) {
                mass += inverse.recip();
            } else {
                mass += body.mass();
                awake += usize::from(
                    !body.sleeping
                        || (self.settling.contains(&fragment.body)
                            && !on_roof(self.last_hull, self.origin, body.position)),
                );
            }
        }
        (count, awake, mass)
    }
}

fn on_roof(hull: Option<Hull>, origin: Vec3, position: Vec3) -> bool {
    hull.is_some_and(|hull| {
        let delta = position - (hull.center - origin);
        let [side, up, forward] = hull.axes;
        delta.dot(up) >= up.length_squared()
            && delta.dot(side).abs() <= side.length_squared()
            && delta.dot(forward).abs() <= forward.length_squared()
    })
}

fn box_body(hull: Hull, origin: Vec3, mass: f32) -> Body {
    let [width, height, depth] = hull.axes.map(Vec3::length);
    let mut body = Body::cuboid(hull.center - origin, mass, Vec3::new(width, height, depth));
    body.orientation = hull.orientation();
    body
}

impl Hull {
    #[must_use]
    pub fn orientation(self) -> Quat {
        let [x, y, z] = self.axes.map(Vec3::normalize);
        let trace = x.x + y.y + z.z;
        if trace > 0. {
            Quat::new(y.z - z.y, z.x - x.z, x.y - y.x, 1. + trace)
        } else if x.x > y.y && x.x > z.z {
            Quat::new(1. + x.x - y.y - z.z, x.y + y.x, x.z + z.x, y.z - z.y)
        } else if y.y > z.z {
            Quat::new(x.y + y.x, 1. + y.y - x.x - z.z, y.z + z.y, z.x - x.z)
        } else {
            Quat::new(x.z + z.x, y.z + z.y, 1. + z.z - x.x - y.y, x.y - y.x)
        }
        .normalize()
    }
}

fn vertical_hit(offset: Vec3, rotation: Quat, half: Vec3) -> Option<f32> {
    let mut lo = f32::NEG_INFINITY;
    let mut hi = f32::INFINITY;
    for (axis, radius) in [(Vec3::X, half.x), (Vec3::Y, half.y), (Vec3::Z, half.z)] {
        let axis = rotation.rotate(axis);
        let distance = offset.dot(axis);
        if axis.y.abs() < 1e-6 {
            if distance.abs() > radius {
                return None;
            }
            continue;
        }
        let first = (-radius - distance) / axis.y;
        let last = (radius - distance) / axis.y;
        lo = lo.max(first.min(last));
        hi = hi.min(first.max(last));
    }
    (lo <= hi).then_some(hi)
}

#[cfg(test)]
mod tests;
