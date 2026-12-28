use super::{Axle, Patch, Profile, RoadCar, Surface, Suspension, Tyre, Value};
use genos_physics::tyre::{Contact, Response, Road};

#[derive(Clone, Copy)]
pub(super) struct Rolling {
    pub(super) response: Response,
    rear_pressure: f32,
    pub(super) roads: [Road; 7],
}

fn field(config: &Value, key: &str, low: f32, high: f32) -> Result<f32, String> {
    config
        .get(key)
        .and_then(Value::as_f64)
        .map(crate::road_motion::f32_from_f64)
        .filter(|v| (low..=high).contains(v))
        .ok_or_else(|| format!("tyre contact needs {key} in {low}..={high}"))
}

fn road(config: &Value, surface: Surface) -> Result<Road, String> {
    let name = surface.as_str();
    let settings = config
        .get(name)
        .ok_or_else(|| format!("missing road surface {name}"))?;
    let get = |key, max| field(settings, key, 0., max).map_err(|e| format!("{name}: {e}"));
    Ok(Road {
        adhesion: get("adhesion", 3.)?,
        engagement: get("engagement", 3.)?,
        firmness: get("firmness", 1.)?,
        rolling: get("rolling", 0.5)?,
        sliding: get("sliding", 1.)?,
        moisture: get("moisture", 1.)?,
    })
}

pub(super) fn slot(surface: Surface) -> usize {
    match surface {
        Surface::Pavement => 0,
        Surface::Dirt => 1,
        Surface::Gravel => 2,
        Surface::LooseGravel => 3,
        Surface::Mud => 4,
        Surface::Grass => 5,
        Surface::Metal => 6,
    }
}

impl RoadCar {
    pub(super) fn distribute(&self, ride: &mut Suspension, axles: [Axle; 2], dt: f32) {
        let Some(model) = self.tyres.rolling else {
            return;
        };
        let (throttle, _, brake) = self.input;
        let radius = self.axles.radius;
        let rear = self.drive.rear;
        let damage = self.impact.as_ref().map_or(1., |d| d.rear_condition()[1]);
        let [fl, fr, rl, rr] = ride.patches.map(|p| p.spin.omega);
        let shaft = (1. - rear) * fl.midpoint(fr) + rear * rl.midpoint(rr);
        let torque = if brake > 0. || self.speed * throttle < -0.05 {
            0.
        } else {
            self.output_torque(shaft.abs() * radius)
        };
        for ((pair, axle), share) in ride
            .patches
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(axles)
            .zip([1. - rear, rear * damage])
        {
            let wheels = [pair[0].spin, pair[1].spin];
            let output = axle.drive(
                torque * share,
                wheels.map(|w| w.omega),
                wheels.map(|w| w.longitudinal_n * radius),
                model.response.inertia,
                dt,
            );
            for (patch, nm) in pair.iter_mut().zip(output) {
                patch.torque_nm = nm;
            }
        }
    }

    pub(super) fn rolling_contact(
        &self,
        ride: &super::Suspension,
        i: usize,
        [speed, side]: [f32; 2],
        contacts: f32,
        stop: f32,
        dt: f32,
    ) -> Contact {
        let load = ride.loads[i];
        let (throttle, _, brake) = self.input;
        let radius = self.axles.radius;
        let reversing = self.speed * throttle < -0.05;
        let powered = !reversing && brake == 0. && throttle != 0.;
        let motor = if powered {
            self.motor_force(load, i, ride)
        } else {
            0.
        };
        let drag = self.legacy_drag();
        let decel = if reversing {
            0.45 + (7. - 0.45) * throttle.abs()
        } else if powered {
            0.
        } else {
            0.45 + brake * 9.
        };
        Contact {
            dt,
            radius,
            speed,
            side,
            load,
            grip: ride.tune.grip,
            film_mm: self.tyres.film,
            torque_nm: motor * radius,
            brake_nm: radius * (load * drag / 9.81 + ride.tune.mass_kg * 0.25 * decel),
            lateral_stop_n: stop,
            longitudinal_stop_n: if powered {
                f32::INFINITY
            } else {
                speed.abs() * ride.tune.mass_kg / (contacts * dt)
            },
        }
    }

    pub(crate) fn set_rolling(&mut self, config: &Value, surfaces: &Value) -> Result<(), String> {
        let get = |key, min, max| field(config, key, min, max);
        let pair = |key: &str, max: f32| -> Result<[f32; 2], String> {
            let values = config
                .get(key)
                .and_then(Value::as_array)
                .filter(|a| a.len() == 2)
                .ok_or_else(|| format!("tyres need {key} at reference and double load"))?;
            let mut pair = [0.; 2];
            for (value, dst) in values.iter().zip(&mut pair) {
                *dst = value
                    .as_f64()
                    .map(crate::road_motion::f32_from_f64)
                    .filter(|n| (0.001..=max).contains(n))
                    .ok_or_else(|| format!("invalid {key}, expected 0.001..={max}"))?;
            }
            Ok(pair)
        };
        let reference_n = get("reference_n", 1., 1e6)?;
        let tyre = Tyre {
            reference_n,
            saturation_n: get("saturation_n", reference_n, 4e6)?,
            sensitivity: get("sensitivity", 0., 0.8)?,
            pressure_kpa: get("pressure_kpa", 1., 2000.)?,
            drainage_mm: get("drainage_mm", 0., 100.)?,
            wet_ratio: get("wet_ratio", 0., 1.)?,
        };
        let response = Response {
            inertia: get("inertia_kg_m2", 0.01, 1e5)?,
            relaxation_m: get("relaxation_m", 0.01, 10.)?,
            compound: get("compound", 0., 3.)?,
            tread: get("tread", 0., 3.)?,
            longitudinal: pair("longitudinal_stiffness_per_n", 200.)?,
            cornering: pair("cornering_stiffness_per_n", 200.)?,
            peak_ratio: pair("peak_ratio", 0.95)?,
            peak_angle: pair("peak_angle_rad", 0.95)?,
            sliding: get("sliding_ratio", 0., 1.)?,
        };
        let mut roads = [road(surfaces, Surface::Dirt)?; 7];
        for s in [
            Surface::Pavement,
            Surface::Grass,
            Surface::Gravel,
            Surface::LooseGravel,
            Surface::Mud,
        ] {
            roads[slot(s)] = road(surfaces, s)?;
        }
        roads[slot(Surface::Metal)] = if surfaces.get("metal").is_some() {
            road(surfaces, Surface::Metal)?
        } else {
            roads[slot(Surface::Pavement)]
        };
        self.tyres = Profile {
            tyre,
            film: get("water_mm", 0., 100.)?,
            rolling: Some(Rolling {
                response,
                roads,
                rear_pressure: get("rear_pressure_kpa", 1., 2000.)?,
            }),
            ..Profile::default()
        };
        Ok(())
    }
}

impl Rolling {
    pub(super) fn resolve(self, patch: &mut Patch, mut tyre: Tyre, rear: bool, contact: Contact) {
        if rear {
            tyre.pressure_kpa = self.rear_pressure;
        }
        let road = self.roads[slot(patch.surface)];
        patch.spin = self.response.step(tyre, road, contact, patch.spin);
        patch.limit = patch.spin.limit_n;
        patch.lift = patch.spin.lift_fraction;
        patch.drive = patch.spin.longitudinal_n;
        patch.side = patch.spin.lateral_n;
    }
}
