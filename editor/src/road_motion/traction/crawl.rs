use super::{rolling, Body, Patch, RoadCar, Suspension, Vec3};
use genos_terrain::collision::WheelContact;

pub(in crate::road_motion) struct Contact {
    wheel: usize,
    hit: WheelContact,
    axle: Vec3,
    normal: f32,
    drive: f32,
    side: f32,
    solid: bool,
    grip: f32,
}

impl RoadCar {
    pub(in crate::road_motion) fn tread_contacts(
        &self,
        body: &Body,
        ride: &Suspension,
    ) -> Vec<Contact> {
        let mut rows = Vec::new();
        if !self.crawling() {
            return rows;
        }
        let (Some(index), Some((_, grip))) = (&self.obstacles, self.drive.crawl) else {
            return rows;
        };
        let radius = self.axles.radius;
        let paths = self.axles.wheel_paths(self.rack_curvature());
        for (i, offset) in self.axles.offsets().into_iter().enumerate() {
            let axle = body
                .orientation
                .rotate(Vec3::new(paths[i].x, 0., paths[i].y).normalize());
            let hub = self
                .pose
                .body
                .transform_point(offset + Vec3::Y * (radius + ride.travel[i]));
            for hit in index.wheel_contacts(hub, axle, radius, radius * 0.35) {
                rows.push(Contact {
                    wheel: i,
                    hit,
                    axle,
                    normal: 0.,
                    drive: 0.,
                    side: 0.,
                    solid: true,
                    grip,
                });
            }
        }
        rows
    }

    pub(in crate::road_motion) fn crawl(
        &mut self,
        body: &mut Body,
        ride: &mut Suspension,
        mut rows: Vec<Contact>,
        dt: f32,
    ) {
        let Some((torque, _)) = self.drive.crawl else {
            return;
        };
        let start = body.velocity;
        let throttle = if self.input.2 > 0. { 0. } else { self.input.0 };
        let power = self
            .impact
            .as_ref()
            .map_or(1., crate::road_motion::impact::Damage::power);
        let mut targets = [throttle * 1.35; 4];
        // Brake the rear axle as the front tread rolls down a steep face.
        // Pulling away at full rim speed would drop the nose before touchdown.
        if throttle < 0. && ride.loads[..2].iter().all(|&load| load < 100.) {
            let grade = rows
                .iter()
                .filter(|r| r.wheel < 2)
                .map(|r| r.hit.normal.y)
                .fold(1_f32, f32::min);
            targets[2..].fill(throttle * 1.35 * grade.clamp(0., 1.));
        }
        let budget = self.ground_rows(body, ride, &mut rows, torque, dt);
        let drive = Motor {
            targets,
            budget,
            power,
            throttle,
        };
        self.solve_crawl(body, ride, &mut rows, drive, dt);
        self.finish_crawl(body, ride, rows, targets, dt);
        let accel = (body.velocity - start) / dt;
        let (forward, right) = self.axes();
        ride.lateral = accel.dot(right);
        ride.longitudinal = accel.dot(forward);
    }

    fn ground_rows(
        &self,
        body: &Body,
        ride: &mut Suspension,
        rows: &mut Vec<Contact>,
        torque: f32,
        dt: f32,
    ) -> [f32; 4] {
        let radius = self.axles.radius;
        let paths = self.axles.wheel_paths(self.rack_curvature());
        let mut budget = [0.; 4];
        for (i, p) in ride.patches.iter_mut().enumerate() {
            let hit = self
                .obstacles
                .as_ref()
                .map_or_else(Default::default, |o| o.surface_contact(p.point));
            p.surface = hit.surface.unwrap_or_default();
            p.source = hit.source();
            p.labelled = hit.surface.is_some();
            let grip = self.tyres.rolling.map_or(ride.tune.grip, |r| {
                let road = r.roads[rolling::slot(p.surface)];
                r.response.dry_mu(road, ride.tune.grip)
                    * (1. - road.moisture * (1. - self.tyres.tyre.wet_ratio))
            });
            let axle = body
                .orientation
                .rotate(Vec3::new(paths[i].x, 0., paths[i].y).normalize());
            if ride.loads[i] > 0. {
                rows.push(Contact {
                    wheel: i,
                    hit: WheelContact {
                        point: p.point,
                        normal: p.normal,
                        depth: 0.,
                    },
                    axle,
                    normal: ride.loads[i] * dt,
                    drive: 0.,
                    side: 0.,
                    solid: false,
                    grip,
                });
            }
            let share = if i < 2 {
                1. - self.drive.rear
            } else {
                self.drive.rear * self.rear_condition().map_or(1., |x| x[1])
            };
            budget[i] = torque * share * 0.5 * dt / radius;
            p.torque_nm = if self.input.2 > 0. {
                0.
            } else {
                budget[i] * radius / dt * self.input.0
            };
            p.impulse = p.normal * ride.loads[i] * dt;
            p.limit = 0.;
            p.drive = 0.;
            p.side = 0.;
        }
        budget
    }

    fn solve_crawl(
        &self,
        body: &mut Body,
        ride: &mut Suspension,
        rows: &mut [Contact],
        drive: Motor,
        dt: f32,
    ) {
        let Motor {
            targets,
            budget,
            power,
            throttle,
        } = drive;
        // All contacts on a tyre spend the same axle torque. Ground support
        // comes from the suspension, while solid contacts solve radial compliance here.
        let mut used = [0.; 4];
        for _ in 0..12 {
            for row in rows.iter_mut() {
                let i = row.wheel;
                let n = row.hit.normal;
                let mut patch = ride.patches[i];
                if row.solid {
                    patch.arm = row.hit.point - body.position;
                    patch.travel_axis = Vec3::Y;
                    // Tune face compression independently of vertical ride.
                    // Blend back to the normal tyre rate around the lip.
                    let rate = ride.tune.wheel.map_or(200_000., |w| w.tyre_n_m);
                    let stiffness = rate * (1. + 0.5 * (1. - n.y * n.y));
                    let damping = 0.65 * (ride.tune.mass_kg * stiffness).sqrt();
                    let softness = 1. / (dt * (damping + dt * stiffness));
                    let separation = row.hit.depth * stiffness / (damping + dt * stiffness);
                    let speed = patch.contact_velocity(body, ride.wheel_speed[i]).dot(n);
                    let correction = (separation - speed - row.normal * softness)
                        / (patch.contact_mobility(body, n, ride.tune) + softness);
                    let impulse = correction.max(-row.normal);
                    row.normal += impulse;
                    apply(body, ride, i, patch, n * impulse);
                }
                let forward = n.cross(row.axle).normalize();
                let side = forward.cross(n);
                let limit = self
                    .tyres
                    .tyre
                    .capacity(row.normal / dt, row.grip, self.tyres.film, self.speed.abs())
                    .limit_n
                    * dt;
                let available = (budget[i] - used[i] + row.drive.abs()).max(0.).min(limit);
                let drive_limit = (budget[i] * throttle.abs() * power - used[i] + row.drive.abs())
                    .max(0.)
                    .min(available);
                let lo = if throttle < 0. {
                    -drive_limit
                } else {
                    -available
                };
                let hi = if throttle > 0. {
                    drive_limit
                } else {
                    available
                };
                let mut longitudinal = (row.drive
                    + correction(body, ride, i, patch, forward, targets[i]))
                .clamp(lo, hi);
                let mut lateral = row.side + correction(body, ride, i, patch, side, 0.);
                // Project the combined request onto the friction circle. Giving
                // drive priority makes a loaded corner slide sideways at full throttle.
                let demand = longitudinal.hypot(lateral);
                if demand > limit {
                    let scale = limit / demand;
                    longitudinal *= scale;
                    lateral *= scale;
                }
                apply(
                    body,
                    ride,
                    i,
                    patch,
                    forward * (longitudinal - row.drive) + side * (lateral - row.side),
                );
                used[i] += longitudinal.abs() - row.drive.abs();
                row.drive = longitudinal;
                row.side = lateral;
            }
        }
    }

    fn finish_crawl(
        &mut self,
        body: &Body,
        ride: &mut Suspension,
        rows: Vec<Contact>,
        targets: [f32; 4],
        dt: f32,
    ) {
        let radius = self.axles.radius;
        let paths = self.axles.wheel_paths(self.rack_curvature());
        for row in rows {
            let i = row.wheel;
            let p = &mut ride.patches[i];
            if row.solid && row.normal / dt > ride.solid[i].2 {
                ride.solid[i] = (row.hit.point, row.hit.normal, row.normal / dt);
            }
            p.drive += row.drive / dt;
            p.side += row.side / dt;
            p.limit += self
                .tyres
                .tyre
                .capacity(row.normal / dt, row.grip, self.tyres.film, self.speed.abs())
                .limit_n;
        }
        for (i, p) in ride.patches.iter_mut().enumerate() {
            let n = if ride.solid[i].2 > ride.loads[i] {
                ride.solid[i].1
            } else {
                p.normal
            };
            let axis = body
                .orientation
                .rotate(Vec3::new(paths[i].x, 0., paths[i].y).normalize());
            let speed = p
                .contact_velocity(body, ride.wheel_speed[i])
                .dot(n.cross(axis).normalize());
            p.spin.slip_ratio = (targets[i] - speed) / speed.abs().max(1.);
            p.spin.omega = targets[i] / radius;
            p.spin.lateral_n = p.side;
            p.spin.limit_n = p.limit;
            p.spin.longitudinal_n = p.drive;
            self.roll[i] = (self.roll[i] + p.spin.omega * dt) % crate::road_motion::TAU;
        }
    }
}

#[derive(Clone, Copy)]
struct Motor {
    targets: [f32; 4],
    budget: [f32; 4],
    power: f32,
    throttle: f32,
}

fn correction(body: &Body, ride: &Suspension, i: usize, p: Patch, dir: Vec3, target: f32) -> f32 {
    let speed = p.contact_velocity(body, ride.wheel_speed[i]).dot(dir);
    (target - speed) / p.contact_mobility(body, dir, ride.tune).max(1e-6)
}
fn apply(body: &mut Body, ride: &mut Suspension, i: usize, p: Patch, impulse: Vec3) {
    if let Some(wheel) = ride.tune.wheel {
        let vertical = p.travel_axis.dot(impulse);
        ride.wheel_speed[i] += vertical / wheel.unsprung_kg;
        ride.apply_chassis(body, wheel, p.arm, impulse - Vec3::Y * vertical);
    } else {
        body.apply_impulse(p.arm, impulse);
    }
}

#[cfg(test)]
mod tests;
