//! Game-authored resistance and vehicle wear for terrain preview contacts.
//! The impulse changes velocity. Only work lost at the contact can damage
//! either participant. A sliding contact keeps its tangent velocity.
use super::{RoadCar, Vec3};
use genos_json::Value;
use genos_terrain::collision::{Hit, Hull, Load, Obstacles, Strength, Strike};

#[derive(Clone, Copy, Debug)]
struct Material {
    strength: Strength,
    restitution: f32,
    crush: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Approach {
    pub read_only_world: bool,
    pub sustained: bool,
    pub speed: f32,
    pub mass: f32,
    pub dt: f32,
    pub face: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Damage {
    pub(super) restitution: f32,
    pieces: Vec<(String, f32, Option<Material>)>,
    rear: [f32; 2],
    rear_capacity: [f32; 2],
    pub(super) force_n: f32,
    collapse_after: usize,
    guard: f32,
    engine: f32,
    capacity: [f32; 2],
    pub(super) last: Option<Impact>,
    pub(super) count: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Impact {
    pub triangle: usize,
    pub closing: f32,
    pub point: Vec3,
    pub released: usize,
    pub normal: Vec3,
    pub front: bool,
    pub rear: bool,
    pub impulse: f32,
    pub absorbed: f32,
    pub structural: f32,
    pub broken: bool,
}

pub(super) struct Response {
    pub impulse: f32,
    pub restitution: f32,
    pub broken: bool,
}

impl RoadCar {
    /// # Errors
    /// Returns an error if the vehicle has no suspension or the impact
    /// configuration is invalid.
    pub fn enable_impacts(&mut self, config: &Value) -> Result<(), String> {
        self.ride
            .as_ref()
            .ok_or("vehicle impact requires suspension")?;
        self.impact = Some(Damage::parse(config)?);
        Ok(())
    }

    pub fn reset_damage(&self) {
        if let Some(index) = &self.obstacles {
            index.reset_damage();
        }
    }

    pub fn rear_condition(&self) -> Option<[f32; 2]> {
        self.impact.as_ref().map(Damage::rear_condition)
    }

    pub fn condition(&self) -> Option<[f32; 2]> {
        self.impact.as_ref().map(Damage::condition)
    }
}

impl Damage {
    fn parse(config: &Value) -> Result<Self, String> {
        let read = |key: &str, value: Option<&Value>| {
            value
                .and_then(Value::as_f64)
                .map(genos_math::f32_from_f64)
                .filter(|x| *x > 0. && x.is_finite())
                .ok_or_else(|| format!("vehicle impact needs positive {key}"))
        };
        let guard = config
            .get("guard_kj")
            .and_then(Value::as_f64)
            .filter(|n| *n >= 0.)
            .map(genos_math::f32_from_f64)
            .filter(|n| n.is_finite())
            .ok_or("vehicle impact needs non-negative guard_kj")?;
        let engine = read("engine_kj", config.get("engine_kj"))?;
        let restitution = config
            .get("restitution")
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=1.0).contains(n))
            .map(genos_math::f32_from_f64)
            .ok_or("vehicle impact restitution must be in 0..=1")?;
        let collapse_after = config
            .get("collapse_after")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or("vehicle impact needs a positive integer collapse_after")?;
        let Some(Value::Object(rows)) = config.get("pieces") else {
            return Err("vehicle impact needs piece resistance in kJ".into());
        };
        let mut pieces = Vec::new();
        for (role, value) in rows {
            let settings = config.get("materials").and_then(|m| m.get(role));
            let material = if let Some(m) = settings {
                let positive = |key: &str| read(key, m.get(key));
                let fraction = |key: &str| {
                    m.get(key)
                        .and_then(Value::as_f64)
                        .filter(|v| (0. ..=1.).contains(v))
                        .map(genos_math::f32_from_f64)
                        .ok_or_else(|| format!("invalid {role} {key}"))
                };
                Some(Material {
                    strength: Strength {
                        endurance_kj: positive("endurance_kj")?,
                        yield_n: positive("yield_n")?,
                        yield_seconds: positive("yield_seconds")?,
                    },
                    restitution: fraction("restitution")?,
                    crush: fraction("crush_ratio")?,
                })
            } else {
                None
            };
            pieces.push((role.clone(), read(role, Some(value))?, material));
        }
        let mut tail = [guard, engine];
        for (slot, key) in tail.iter_mut().zip(["rear_bumper_kj", "rear_drive_kj"]) {
            if let Some(v) = config.get(key) {
                *slot = read(key, Some(v))?;
            }
        }
        Ok(Self {
            rear: tail,
            rear_capacity: tail,
            force_n: 0.,
            restitution,
            pieces,
            collapse_after,
            guard,
            engine,
            capacity: [guard, engine],
            count: 0,
            last: None,
        })
    }

    fn protection(remaining: f32, capacity: f32) -> f32 {
        if capacity > 0. {
            remaining / capacity
        } else {
            0.
        }
    }

    pub(super) fn condition(&self) -> [f32; 2] {
        [
            Self::protection(self.guard, self.capacity[0]),
            self.engine / self.capacity[1],
        ]
    }

    pub(super) fn power(&self) -> f32 {
        self.condition()[1]
    }

    pub(super) fn rear_condition(&self) -> [f32; 2] {
        [
            Self::protection(self.rear[0], self.rear_capacity[0]),
            self.rear[1] / self.rear_capacity[1],
        ]
    }

    fn absorb(&mut self, front: bool, rear: bool, absorbed: f32) {
        if front {
            let work = self.guard.min(absorbed);
            self.guard -= work;
            self.engine = (self.engine - (absorbed - work)).max(0.);
        } else if rear {
            let work = self.rear[0].min(absorbed);
            self.rear[0] -= work;
            self.rear[1] = (self.rear[1] - (absorbed - work)).max(0.);
        }
    }

    fn bounce(&self, material: Option<Material>, structural: bool) -> f32 {
        match material {
            Some(m) => m.restitution,
            None if structural => 0.25 * self.restitution,
            None => self.restitution,
        }
    }

    pub(super) fn strike(
        &mut self,
        index: &Obstacles,
        hit: Hit,
        hull: Hull,
        contact: Approach,
    ) -> Response {
        let Approach {
            read_only_world,
            sustained,
            speed: closing,
            mass,
            dt,
            face,
        } = contact;
        let front = face < -0.35;
        let rear = face > 0.35;
        let normal = hit.normal;
        let triangle = hit.triangle.unwrap_or(usize::MAX);
        let piece = index.piece(triangle);
        let resistance =
            piece.and_then(|p| self.pieces.iter().find(|(role, _, _)| role == &p.role));
        let material = resistance.and_then(|(_, _, m)| *m);
        let incoming = mass * closing.powi(2) * 0.0005;
        let impact = closing >= 1.5;
        // Effective mass times closing velocity gives the impulse required
        // to arrest normal motion at this point, including angular response.
        // Only a persistent constraint measures steady thrust. The first
        // step includes the impulse from closing the gap to the surface.
        let force_n = if impact || !sustained {
            0.
        } else {
            mass * closing / dt
        };
        self.force_n = self.force_n.max(force_n);
        let result = resistance
            .filter(|(_, _, m)| !read_only_world && (impact || m.is_some()))
            .and_then(|(_, resistance_kj, _)| {
                let load = material.map(|m| Load {
                    material: m.strength,
                    dt,
                    force_n,
                    impact_kj: if impact { incoming } else { 0. },
                });
                index.fracture(
                    triangle,
                    Strike {
                        point: hit.point,
                        normal,
                        hull,
                        closing,
                        load,
                        energy_kj: incoming,
                        resistance_kj: *resistance_kj,
                        collapse_after: self.collapse_after,
                    },
                )
            });
        let broken = result.is_some();
        let bounce = self.bounce(material, piece.is_some());
        let (outgoing, structural) = if let Some(fracture) = result {
            let cost = fracture.cost_kj;
            let crush = material.map_or(0.5, |m| m.crush);
            (
                closing * (1. - (1. + crush) * cost / incoming).max(0.).sqrt(),
                cost,
            )
        } else {
            let loss = incoming * (1. - bounce * bounce);
            (
                -closing * bounce,
                if piece.is_some() { 0.45 * loss } else { 0. },
            )
        };
        let impulse = mass * (closing - outgoing);
        if impact || broken {
            let absorbed = if broken && impact {
                structural * material.map_or(0.5, |m| m.crush)
            } else if impact {
                (incoming - 0.0005 * mass * outgoing.powi(2) - structural).max(0.)
            } else {
                0.
            };
            self.absorb(front, rear, absorbed);
            self.count += 1;
            self.last = Some(Impact {
                triangle,
                closing,
                normal,
                point: hit.point,
                released: result.map_or(0, |r| r.released),
                front,
                rear,
                impulse,
                absorbed,
                structural,
                broken,
            });
        }
        Response {
            impulse,
            broken,
            restitution: if impact { bounce } else { 0. },
        }
    }
}

#[cfg(test)]
mod tests;
