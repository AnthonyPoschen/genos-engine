//! Game-authored resistance and vehicle wear for terrain preview contacts.
//! The impulse changes velocity. Only work lost at the contact can damage
//! either participant. A sliding contact keeps its tangent velocity.
use super::{RoadCar, Vec3};
use genos_json::Value;
use genos_terrain::collision::Obstacles;

#[derive(Clone, Debug)]
pub(super) struct Damage {
    mass: f32,
    restitution: f32,
    pieces: Vec<(String, f32)>,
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
    pub normal: Vec3,
    pub front: bool,
    pub impulse: f32,
    pub absorbed: f32,
    pub structural: f32,
    pub broken: bool,
}

pub(super) struct Response {
    pub change: f32,
    pub broken: bool,
}

impl RoadCar {
    pub(crate) fn enable_impacts(&mut self, config: &Value) -> Result<(), String> {
        let mass = self
            .ride
            .as_ref()
            .ok_or("vehicle impact requires suspension")?
            .tune
            .mass_kg;
        self.impact = Some(Damage::parse(config, mass)?);
        Ok(())
    }

    pub(crate) fn reset_damage(&self) {
        if let Some(index) = &self.obstacles {
            index.reset_damage();
        }
    }

    pub(crate) fn condition(&self) -> Option<[f32; 2]> {
        self.impact.as_ref().map(Damage::condition)
    }
}

impl Damage {
    fn parse(config: &Value, mass: f32) -> Result<Self, String> {
        let read = |key: &str, value: Option<&Value>| {
            value
                .and_then(Value::as_f64)
                .map(genos_math::f32_from_f64)
                .filter(|x| *x > 0. && x.is_finite())
                .ok_or_else(|| format!("vehicle impact needs positive {key}"))
        };
        let guard = read("guard_kj", config.get("guard_kj"))?;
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
            pieces.push((role.clone(), read(role, Some(value))?));
        }
        Ok(Self {
            mass,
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

    pub(super) fn condition(&self) -> [f32; 2] {
        [
            self.guard / self.capacity[0],
            self.engine / self.capacity[1],
        ]
    }

    pub(super) fn power(&self) -> f32 {
        self.condition()[1]
    }

    pub(super) fn strike(
        &mut self,
        index: &Obstacles,
        triangle: usize,
        closing: f32,
        normal: Vec3,
        front: bool,
    ) -> Response {
        // Resting pressure and suspension jitter do not accumulate damage.
        if closing < 1.5 {
            return Response {
                change: closing,
                broken: false,
            };
        }
        let piece = index.piece(triangle);
        let resistance = piece.and_then(|p| {
            self.pieces
                .iter()
                .find(|(role, _)| role == &p.role)
                .map(|(_, cost)| *cost)
        });
        let incoming = self.mass * closing.powi(2) * 0.0005;
        // A panel that gives way also costs the vehicle some crush work.
        // Account for both before calculating the remaining normal speed.
        let broken = resistance.is_some_and(|cost| incoming >= 1.5 * cost)
            && index.destroy_piece(triangle, self.collapse_after);
        let (outgoing, structural) = if broken {
            let cost = resistance.unwrap_or_default();
            (closing * (1. - 1.5 * cost / incoming).max(0.).sqrt(), cost)
        } else {
            let bounce = if piece.is_some() {
                0.25 * self.restitution
            } else {
                self.restitution
            };
            let retained = -closing * bounce;
            let loss = incoming * (1. - bounce * bounce);
            (retained, if piece.is_some() { 0.45 * loss } else { 0. })
        };
        let absorbed = (incoming - 0.0005 * self.mass * outgoing.powi(2) - structural).max(0.);
        if front {
            let guard_work = self.guard.min(absorbed);
            self.guard -= guard_work;
            self.engine = (self.engine - (absorbed - guard_work)).max(0.);
        }
        let change = closing - outgoing;
        self.count += 1;
        self.last = Some(Impact {
            triangle,
            closing,
            normal,
            front,
            impulse: self.mass * change,
            absorbed,
            structural,
            broken,
        });
        Response { change, broken }
    }
}
