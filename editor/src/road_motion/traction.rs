//! The contact frame follows the steered wheel. Acceleration and cornering
//! spend the same finite friction budget in that frame.
mod crawl;
mod rolling;
use super::{RoadCar, Suspension, Vec3};
use genos_json::Value;
use genos_physics::differential::Axle;
use genos_physics::drivetrain::RoadPower;
use genos_physics::tyre::Spin;
use genos_physics::{tyre::Tyre, Body};
use genos_terrain::collision::Surface;

#[derive(Clone, Copy)]
pub(super) struct Patch {
    pub spin: Spin,
    pub torque_nm: f32,
    pub arm: Vec3,
    pub travel_axis: Vec3,
    pub point: Vec3,
    pub impulse: Vec3,
    pub normal: Vec3,
    pub surface: Surface,
    pub source: &'static str,
    pub labelled: bool,
    pub limit: f32,
    pub lift: f32,
    pub slip: f32,
    pub side: f32,
    pub drive: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Profile {
    rolling: Option<rolling::Rolling>,
    pub tyre: Tyre,
    pub pavement: f32,
    pub dirt: f32,
    pub grass: f32,
    pub slip_peak: f32,
    pub slide: f32,
    pub film: f32,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            rolling: None,
            tyre: Tyre {
                reference_n: 7357.5,
                sensitivity: 0.13,
                saturation_n: 16500.,
                drainage_mm: 5.,
                pressure_kpa: 240.,
                wet_ratio: 0.82,
            },
            pavement: 1.,
            dirt: 1.,
            grass: 1.,
            slip_peak: 0.12,
            slide: 0.85,
            film: 0.,
        }
    }
}

impl Profile {
    // Curve for the fraction of peak lateral force. The initial slope
    // increases small-angle grip and falls to zero at peak slip.
    fn lateral_fraction(&self, slip: f32) -> f32 {
        let angle = slip.abs();
        let adhesion = (angle / self.slip_peak).min(1.);
        let sliding = ((angle - self.slip_peak) / (1. - self.slip_peak)).clamp(0., 1.);
        adhesion * (2. - adhesion) * (1. - (1. - self.slide) * sliding)
    }
}

impl Suspension {
    pub(super) fn apply_contact(&mut self, body: &mut Body, i: usize, p: Patch, impulse: Vec3) {
        if let Some(wheel) = self.tune.wheel {
            let vertical = p.travel_axis.dot(impulse);
            self.wheel_speed[i] += vertical / wheel.unsprung_kg;
            self.apply_chassis(body, wheel, p.arm, impulse - Vec3::Y * vertical);
        } else {
            body.apply_impulse(p.arm, impulse);
        }
    }
}

impl Patch {
    // The tyre moves along the local suspension tangent relative to the
    // chassis. Project impulses onto that same tangent to preserve work.
    pub(super) fn contact_velocity(self, body: &Body, wheel_speed: f32) -> Vec3 {
        let at = body.velocity_at(self.arm);
        at + self.travel_axis * (wheel_speed - at.y)
    }

    fn contact_mobility(self, body: &Body, direction: Vec3, ride: &Suspension) -> f32 {
        let Some(wheel) = ride.tune.wheel else {
            return body.inverse_effective_mass(self.arm, direction);
        };
        // Measure the response to a unit impulse with the same offset and
        // wheel constraint that the contact solver uses.
        let vertical = direction.dot(self.travel_axis);
        let chassis = direction - Vec3::Y * vertical;
        let mut probe = *body;
        probe.velocity = Vec3::ZERO;
        probe.angular_velocity = Vec3::ZERO;
        ride.apply_chassis(&mut probe, wheel, self.arm, chassis);
        probe.velocity_at(self.arm).dot(chassis) + vertical.powi(2) / wheel.unsprung_kg
    }

    fn lateral_force(self, profile: &Profile, speed: f32, radius: f32, dt: f32) -> f32 {
        let target = -self.limit * profile.lateral_fraction(self.slip).copysign(self.slip);
        // Approximate relaxation length by one radius at small slip,
        // shortening towards half a radius as more of the tread slides.
        let slip_fraction = (self.slip.abs() / profile.slip_peak).min(1.);
        let length = radius * (1. - 0.5 * slip_fraction);
        // Fade out stored shear smoothly near rest. Distance alone would
        // retain a stale force indefinitely when the wheel stops rolling.
        let roll = (speed / 4.).min(1.);
        let retained = (-dt * speed / length).exp() * roll * roll * (3. - 2. * roll);
        target + (self.side - target) * retained
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drive {
    power: Option<RoadPower>,
    pub crawl: Option<(f32, f32)>,
    low: f32,
    reverse_ratio: f32,
    cruise: f32,
    shift: f32,
    forward: f32,
    reverse: f32,
    pub rear: f32,
    pub(super) axles: Option<[Axle; 2]>,
}

impl Default for Drive {
    fn default() -> Self {
        Self {
            power: None,
            crawl: None,
            low: 8700.,
            reverse_ratio: 1.,
            cruise: 6345.,
            shift: 6.,
            forward: 34.,
            reverse: 9.,
            rear: 0.5,
            axles: None,
        }
    }
}

impl RoadCar {
    pub(crate) fn set_drive(&mut self, config: &Value) -> Result<(), String> {
        let field = |key: &str, low: f32, high: f32| {
            config
                .get(key)
                .and_then(Value::as_f64)
                .map(super::f32_from_f64)
                .filter(|v| (low..=high).contains(v))
                .ok_or_else(|| format!("drivetrain needs {key} in {low}..={high}"))
        };
        self.drive = Drive {
            power: if config.get("wheel_power_w").is_some() || config.get("drag_area_m2").is_some()
            {
                Some(RoadPower {
                    wheel_power_w: field("wheel_power_w", 1., 1e8)?,
                    drag_area_m2: field("drag_area_m2", 0., 100.)?,
                })
            } else {
                None
            },
            crawl: if config.get("crawl_torque_nm").is_some() {
                Some((
                    field("crawl_torque_nm", 0., 1e7)?,
                    field("rock_grip", 0., 3.)?,
                ))
            } else {
                None
            },
            low: field("low_torque_nm", 0., 1e7)?,
            reverse_ratio: config
                .get("reverse_torque_ratio")
                .map_or(Ok(1.), |_| field("reverse_torque_ratio", 0., 10.))?,
            cruise: field("cruise_torque_nm", 0., 1e7)?,
            shift: field("shift_mps", 0.01, 100.)?,
            forward: field("forward_mps", 0.01, 500.)?,
            reverse: field("reverse_mps", 0.01, 500.)?,
            rear: field("rear_share", 0., 1.)?,
            axles: if config.get("front_bias").is_some() || config.get("rear_bias").is_some() {
                if self.tyres.rolling.is_none() || self.ride.is_none() {
                    return Err("axle bias requires suspension, tyres and surfaces".into());
                }
                Some([
                    Axle {
                        bias: field("front_bias", 1., 20.)?,
                    },
                    Axle {
                        bias: field("rear_bias", 1., 20.)?,
                    },
                ])
            } else {
                None
            },
        };
        Ok(())
    }

    pub(crate) fn set_tyres(&mut self, config: &Value) -> Result<(), String> {
        let field = |key: &str, low: f32, high: f32| {
            config
                .get(key)
                .and_then(Value::as_f64)
                .map(super::f32_from_f64)
                .filter(|v| (low..=high).contains(v))
                .ok_or_else(|| format!("tyres need {key} in {low}..={high}"))
        };
        let reference_n = field("reference_n", 1., 1e6)?;
        self.tyres = Profile {
            rolling: None,
            tyre: Tyre {
                reference_n,
                saturation_n: field("saturation_n", reference_n, 4e6)?,
                sensitivity: field("sensitivity", 0., 0.8)?,
                pressure_kpa: field("pressure_kpa", 1., 2000.)?,
                drainage_mm: field("drainage_mm", 0., 100.)?,
                wet_ratio: field("wet_ratio", 0., 1.)?,
            },
            pavement: field("pavement", 0., 4.)?,
            dirt: field("dirt", 0., 4.)?,
            grass: field("grass", 0., 4.)?,
            slip_peak: field("peak_slip_rad", 0.01, 0.9)?,
            slide: field("sliding_ratio", 0., 1.)?,
            film: field("water_mm", 0., 100.)?,
        };
        Ok(())
    }

    fn legacy_drag(&self) -> f32 {
        if self.drive.power.is_none() {
            0.0035 * self.speed.powi(2)
        } else {
            0.
        }
    }

    fn drive_demand(&self, load: f32, index: usize, v: f32, dt: f32, ride: &Suspension) -> f32 {
        let (throttle, _, brake) = self.input;
        let t = ride.tune;
        let drag = self.legacy_drag();
        if brake > 0. || throttle * self.speed < -0.05 || throttle == 0. {
            let rate = if brake > 0. {
                self.braking_rate(drag)
            } else if throttle == 0. {
                1.25 + drag
            } else {
                7.
            };
            let stop = -v * t.mass_kg * 0.25 / dt;
            let max = load * rate / 9.81;
            return stop.clamp(-max, max);
        }
        self.motor_force(load, index, ride) - t.mass_kg * 0.25 * drag.copysign(self.speed)
    }

    fn output_torque(&self, rim_speed: f32) -> f32 {
        let throttle = self.input.0;
        let power = self
            .impact
            .as_ref()
            .map_or(1., super::impact::Damage::power);
        let limit = if throttle < 0. {
            self.drive.reverse
        } else {
            self.drive.forward
        };

        let taper = ((limit - self.speed.abs().max(rim_speed)) / 2.).clamp(0., 1.);
        let low = (1. - self.speed.abs().max(rim_speed) / self.drive.shift).clamp(0., 1.);
        let torque = self.drive.cruise + (self.drive.low - self.drive.cruise) * low;
        let torque = if throttle < 0. {
            torque * self.drive.reverse_ratio
        } else {
            torque
        };
        let torque = self.drive.power.map_or(torque, |model| {
            model.torque(torque, self.speed.abs().max(rim_speed), self.axles.radius)
        });
        torque * power * taper * throttle
    }

    fn motor_force(&self, load: f32, index: usize, ride: &Suspension) -> f32 {
        if self.drive.axles.is_some() {
            return ride.patches[index].torque_nm / self.axles.radius;
        }
        let share = if index < 2 {
            1. - self.drive.rear
        } else {
            self.drive.rear
        };
        let rim_speed = ride.patches[index].spin.omega.abs() * self.axles.radius;
        let axle = if index >= 2 {
            self.impact.as_ref().map_or(1., |d| d.rear_condition()[1])
        } else {
            1.
        };
        let engine = self.output_torque(rim_speed) * axle / self.axles.radius;
        // In low range a coupled axle can send torque to whichever
        // wheel is carrying load. Above walking speed use the centre split.
        // A single driven axle cannot transfer torque to the free wheels.
        let carried = if self.drive.rear == 0. || self.drive.rear == 1. {
            let first = index & 2;
            share * load / (ride.loads[first] + ride.loads[first + 1]).max(1.)
        } else {
            load / ride.loads.iter().sum::<f32>().max(1.)
        };
        let coupling = (1. - self.speed.abs() / 4.).clamp(0., 1.);
        let split = 0.5 * share * (1. - coupling) + carried * coupling;
        split * engine
    }

    pub(super) fn traction(&mut self, body: &mut Body, ride: &mut Suspension, dt: f32) {
        let profile = &self.tyres;
        let paths = self.axles.wheel_paths(self.rack_curvature());
        let start = body.velocity;
        let initial = *body;
        // All patches sample the same body velocity before applying
        // impulses. Share the stopping correction among loaded patches.
        let contacts = ride
            .loads
            .iter()
            .filter(|n| **n > 0.)
            .fold(0_f32, |count, _| count + 1.)
            .max(1.);
        let wheel_speed = ride.wheel_speed;
        if let Some(axles) = self.drive.axles {
            self.distribute(ride, axles, dt);
        }
        for (i, path) in paths.into_iter().enumerate() {
            let mut p = ride.patches[i];
            let at = p.point;
            let hit = self
                .obstacles
                .as_ref()
                .map_or_else(Default::default, |o| o.surface_contact(at));
            p.surface = hit.surface.unwrap_or_default();
            p.source = hit.source();
            p.labelled = hit.surface.is_some();
            let heading = body.orientation.rotate(Vec3::new(path.y, 0., -path.x));
            let lateral = heading.cross(p.normal).normalize();
            let forward = p.normal.cross(lateral);
            let velocity = p.contact_velocity(&initial, wheel_speed[i]);
            let speed = velocity.dot(forward);
            let side = velocity.dot(lateral);
            let load = ride.loads[i];
            let patch_speed = speed.hypot(side);
            p.slip = side.atan2(speed.abs().max(1.));
            let stop =
                side.abs() / (contacts * dt * p.contact_mobility(&initial, lateral, ride));
            if let Some(model) = profile.rolling {
                let contact = self.rolling_contact(ride, i, [speed, side], contacts, stop, dt);
                model.resolve(&mut p, profile.tyre, i >= 2, contact);
                self.roll[i] = (self.roll[i] + p.spin.omega * dt) % super::TAU;
            } else {
                let factor = match p.surface {
                    Surface::Pavement | Surface::Metal => profile.pavement,
                    Surface::Dirt | Surface::Gravel | Surface::LooseGravel | Surface::Mud => {
                        profile.dirt
                    }
                    Surface::Grass => profile.grass,
                };
                let capacity =
                    profile
                        .tyre
                        .capacity(load, ride.tune.grip * factor, profile.film, patch_speed);
                p.limit = capacity.limit_n;
                p.lift = capacity.lift_fraction;

                let lateral_demand = p.lateral_force(profile, patch_speed, self.axles.radius, dt);
                // Project the peak force onto the rolling direction. Even
                // under power a skidding tyre retains a lateral component.
                let mut longitudinal_limit = p.limit * p.slip.cos().max(0.);
                if self.input.2 > 0. || self.input.0 * self.speed < -0.05 {
                    let slip = (p.slip.abs() / profile.slip_peak).min(1.);
                    longitudinal_limit = longitudinal_limit.min(p.limit * (1. - 0.65 * slip));
                }
                p.drive = self
                    .drive_demand(load, i, speed, dt, ride)
                    .clamp(-longitudinal_limit, longitudinal_limit);
                let reserve = (p.limit.powi(2) - p.drive.powi(2)).max(0.).sqrt().min(stop);
                p.side = if lateral_demand * side > 0. {
                    0.
                } else {
                    lateral_demand.clamp(-reserve, reserve)
                };
                if load > 0. {
                    self.roll[i] = (self.roll[i] + speed * dt / self.axles.radius) % super::TAU;
                }
            }
            let impulse = (forward * p.drive + lateral * p.side) * dt;
            ride.apply_contact(body, i, p, impulse);
            p.impulse = impulse + p.normal * (load * dt);
            ride.patches[i] = p;
        }
        let (forward, right) = self.axes();
        if let Some(model) = self.drive.power {
            // Aerodynamic resistance acts on the body even with no tyre contact.
            let drag = model.drag_n(start.dot(forward));
            body.apply_impulse(Vec3::ZERO, forward * (-drag * dt));
        }
        let accel = (body.velocity - start) / dt;
        ride.lateral = accel.dot(right);
        ride.longitudinal = accel.dot(forward);
    }
}

impl Default for Patch {
    fn default() -> Self {
        Self {
            spin: Spin::default(),
            torque_nm: 0.,
            arm: Vec3::ZERO,
            travel_axis: Vec3::ZERO,
            point: Vec3::ZERO,
            impulse: Vec3::ZERO,
            normal: Vec3::Y,
            surface: Surface::default(),
            source: "terrain",
            labelled: false,
            limit: 0.,
            lift: 0.,
            slip: 0.,
            side: 0.,
            drive: 0.,
        }
    }
}
