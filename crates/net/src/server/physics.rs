use std::collections::BTreeMap;

use genos_math::f32_from_f64;
use genos_physics::{Body, Presence, World, GRAVITY};

use crate::{NetBody, NetId, NetPos, NetVel, QuatQ, SIM_HZ};

/// A headless simulation. Only bound bodies publish their poses.
pub struct Physics {
    world: World,
    bindings: BTreeMap<usize, NetId>,
}

impl Default for Physics {
    fn default() -> Self {
        Self::new(World::new(GRAVITY))
    }
}

impl Physics {
    #[must_use]
    pub fn new(mut world: World) -> Self {
        world.emit_change_records = false;
        Self {
            world,
            bindings: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Use `World::insert` to preserve indices. Remove bound bodies with `unbind`.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    fn body(&self, index: usize) -> Result<&Body, String> {
        self.world
            .bodies
            .get(index)
            .filter(|body| body.presence != Presence::Culled)
            .ok_or_else(|| format!("missing physics body {index}"))
    }

    /// Bind the index returned by `World::insert` to one network entity.
    ///
    /// # Errors
    /// The generation or body is invalid, or either slot is already bound.
    pub fn bind(&mut self, id: NetId, index: usize) -> Result<(), String> {
        if id.handle().is_none() {
            return Err(format!("invalid physics entity {id}"));
        }
        self.body(index)?;
        if let Some(bound) = self.bindings.get(&index) {
            return Err(format!("physics body {index} already bound to {bound}"));
        }
        if let Some(bound) = self.bindings.values().find(|bound| bound.index == id.index) {
            return Err(format!(
                "network slot already bound to physics entity {bound}"
            ));
        }
        self.bindings.insert(index, id);
        Ok(())
    }

    /// Remove the binding and its collider. A stale generation has no effect.
    pub fn unbind(&mut self, id: NetId) {
        if let Some((&index, _)) = self.bindings.iter().find(|&(_, bound)| *bound == id) {
            self.bindings.remove(&index);
            self.world.remove(index);
        }
    }

    /// Advance one tick and publish global poses. Game state bits stay intact.
    ///
    /// # Errors
    /// A bound entity or collider is missing. Discard a failed tick.
    pub fn step(&mut self, bodies: &mut BTreeMap<NetId, NetBody>) -> Result<(), String> {
        for (&index, id) in &self.bindings {
            self.body(index)?;
            if !bodies.contains_key(id) {
                return Err(format!("physics body {index} bound to missing entity {id}"));
            }
        }
        genos_physics::step(&mut self.world, f32_from_f64(1.0 / f64::from(SIM_HZ)));
        let origin = self.world.origin;
        for (&index, id) in &self.bindings {
            let body = self.body(index)?;
            let Some(target) = bodies.get_mut(id) else {
                continue;
            };
            let p = body.position;
            let q = body.orientation;
            let v = body.velocity;
            target.pos = NetPos::snap([
                origin.x + f64::from(p.x),
                origin.y + f64::from(p.y),
                origin.z + f64::from(p.z),
            ]);
            target.rot = QuatQ::snap([q.x, q.y, q.z, q.w].map(f64::from));
            target.vel = NetVel::snap([v.x, v.y, v.z].map(f64::from));
        }
        for vehicle in &self.world.vehicles {
            let Some(orbit) = vehicle.space.as_ref().and_then(|space| space.orbit) else {
                continue;
            };
            if let Some(target) = self
                .bindings
                .get(&vehicle.chassis)
                .and_then(|id| bodies.get_mut(id))
            {
                let p = orbit.position;
                let v = orbit.velocity;
                target.pos = NetPos::snap([p.x, p.y, p.z]);
                target.vel = NetVel::snap([v.x, v.y, v.z]);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_math::Vec3;
    use genos_physics::WidePos;

    const ID: NetId = NetId {
        index: 8,
        generation: 1,
    };

    #[test]
    fn a_bound_sphere_lands_on_an_unreplicated_floor() {
        let mut physics = Physics::default();
        physics.world_mut().insert(Body::plane(Vec3::Y, 0.0));
        let index = physics
            .world_mut()
            .insert(Body::sphere(Vec3::Y * 2.0, 1.0, 0.5));
        physics.bind(ID, index).unwrap();
        let mut bodies = BTreeMap::from([(ID, NetBody::default())]);
        physics.step(&mut bodies).unwrap();
        assert!(bodies[&ID].vel.y < 0);
        for _ in 1..2 * SIM_HZ {
            physics.step(&mut bodies).unwrap();
        }
        assert_eq!(bodies.len(), 1);
        assert!(bodies[&ID].pos.distance_mm(NetPos::snap([0.0, 0.5, 0.0])) < 5.0);
        assert_eq!(bodies[&ID].vel, NetVel::default());
    }

    #[test]
    fn one_tick_preserves_small_offsets_at_a_distant_origin() {
        let mut world = World::new(Vec3::ZERO);
        world.shift_origin(WidePos::new(4_000_000.0, 8.0, -2_000_000.0));
        let mut sphere = Body::sphere(Vec3::new(0.031_25, -0.25, 0.015_625), 1.0, 0.5);
        sphere.velocity = Vec3::X * 3.0;
        sphere.angular_velocity = Vec3::Z * 2.0;
        let index = world.insert(sphere);
        let mut physics = Physics::new(world);
        physics.bind(ID, index).unwrap();
        let mut bodies = BTreeMap::from([(
            ID,
            NetBody {
                state: 17,
                ..NetBody::default()
            },
        )]);
        physics.step(&mut bodies).unwrap();
        let pose = bodies[&ID];
        assert_eq!(
            pose.pos,
            NetPos::snap([4_000_000.081_25, 7.75, -1_999_999.984_375])
        );
        assert_eq!(pose.vel, NetVel::snap([3.0, 0.0, 0.0]));
        assert!((pose.rot.to_f64()[2] - (1.0_f64 / 60.0).sin()).abs() < 0.00002);
        assert_eq!(pose.state, 17);
    }

    #[test]
    fn a_wide_orbit_publishes_motion_below_the_local_float_resolution() {
        let mut world = genos_physics::circular_orbit_world();
        let vehicle = &mut world.vehicles[0];
        let orbit = vehicle.space.as_mut().unwrap().orbit.as_mut().unwrap();
        orbit.position = WidePos::new(4_000_000.031_25, 0.0, 0.0);
        orbit.velocity = WidePos::new(3.0, 0.0, 0.0);
        orbit.gm = 0.0;
        let index = vehicle.chassis;
        let mut physics = Physics::new(world);
        physics.bind(ID, index).unwrap();
        let mut bodies = BTreeMap::from([(ID, NetBody::default())]);
        physics.step(&mut bodies).unwrap();
        assert_eq!(bodies[&ID].pos, NetPos::snap([4_000_000.081_25, 0.0, 0.0]));
    }

    #[test]
    fn a_reused_slot_cannot_inherit_the_old_collider() {
        let mut physics = Physics::default();
        let index = physics.world_mut().insert(Body::sphere(Vec3::Y, 1.0, 0.5));
        physics.bind(ID, index).unwrap();
        let next = NetId {
            generation: 2,
            ..ID
        };
        let mut bodies = BTreeMap::from([(next, NetBody::default())]);
        physics.unbind(next);
        assert!(physics.step(&mut bodies).is_err());
        assert_eq!(bodies, BTreeMap::from([(next, NetBody::default())]));
        physics.unbind(ID);
        assert!(physics.bind(next, index).is_err());
        let mut replacement = Body::sphere(Vec3::Y * 2.0, 1.0, 0.5);
        replacement.velocity = Vec3::Y * -3.0;
        let replacement = physics.world_mut().insert(replacement);
        physics.bind(next, replacement).unwrap();
        for _ in 0..15 {
            physics.step(&mut bodies).unwrap();
        }
        assert!(bodies[&next].pos.to_f64()[1] < 1.0);
    }
}
