//! Resolve a hit without rolling the clock back on the suspension. The tyre
//! supports, heading and body are refitted for every slide, then swept again.
use super::{f32_from_f64, Ground, Hull, Mat4, Pose, RoadCar, Suspension, Vec3};

#[derive(Clone, Copy)]
pub(super) struct Step {
    pub yaw: f32,
    pub dt: f32,
    pub acceleration: f32,
    pub lateral: f32,
}

// Distance to the support plane on the side facing the obstacle. Subtract
// translations first, to preserve the small displacements at regional scale.
fn closing(start: Mat4, end: Mat4, center: Vec3, half: Vec3, normal: Vec3) -> f32 {
    let reach = |m: Mat4| {
        [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z]
            .into_iter()
            .map(|arm| normal.dot(m.transform_vector(arm)).abs())
            .sum::<f32>()
    };
    normal.dot(start.transform_point(center) - end.transform_point(center))
        + (reach(end) - reach(start))
}

// On direct approach stop at the face. When grazing it, leave enough
// clearance to slide even if pitch or roll would close the gap again.
fn separation(along: f32, inward: f32, correction: f32) -> f32 {
    if along.abs() > 0.95 && inward > 0. {
        (correction + 0.012).min(inward)
    } else {
        correction + 0.004
    }
}

impl RoadCar {
    fn fit(
        &self,
        step: &Step,
        delta: Vec3,
        ground: &Ground<'_>,
    ) -> Option<(Pose, Option<Suspension>)> {
        let eye = Vec3::new(
            f32_from_f64(self.x + f64::from(delta.x)),
            self.pose.body.cols[13],
            f32_from_f64(self.z + f64::from(delta.z)),
        );
        let mut pose = if self.ride.is_some() {
            self.axles.rolling_pose(eye, step.yaw, ground)?
        } else {
            self.axles.place(eye, step.yaw, ground)?
        };
        let mut suspension = self.ride;
        if let Some(ride) = &mut suspension {
            if delta == Vec3::ZERO
                && (self.pose.road.cols[13] - pose.road.cols[13]).abs() > ride.tune.bump_m
            {
                *ride = Suspension::new(ride.tune, &pose);
            }
            ride.lateral = step.lateral;
            ride.longitudinal = if ride.grip() > 0. {
                step.acceleration + ride.grade()
            } else {
                0.
            };
            ride.integrate(&self.axles, &mut pose, step.yaw, step.dt);
        }
        Some((pose, suspension))
    }

    fn deflect(&self, r: &mut Suspension, impulse: Vec3, horizontal: Vec3) {
        r.velocity.x += impulse.y;
        // A loaded axle transmits the braking moment through the
        // suspension. An airborne contact has no tyre lever arm.
        if self.ride.as_ref().is_some_and(|ride| ride.grip() > 0.) {
            let pitch =
                impulse.dot(horizontal) * r.tune.cg_height_m / (0.4 * self.axles.wheelbase).powi(2);
            r.velocity.y += pitch.clamp(-0.5, 0.5);
        }
    }

    pub(super) fn resolve(
        &mut self,
        step: Step,
        drive: Vec3,
        ground: &Ground<'_>,
    ) -> Option<(Vec3, Pose, Option<Suspension>)> {
        self.missing_ground = false;
        let grip = self.ride.as_ref().map_or(0., Suspension::grip);
        let mut slide = self.slide * (1. - grip * step.dt / self.slide.length().max(0.001)).max(0.);
        let mut delta = drive + slide * step.dt;
        let (Some(index), Some((center, half))) = (&self.obstacles, self.bounds) else {
            let fit = self.fit(&step, delta, ground);
            self.missing_ground = fit.is_none();
            return fit.map(|(pose, ride)| (delta, pose, ride));
        };
        let start = Hull::new(self.pose.body, center, half);
        let sweep = |body| index.sweep(start, Hull::new(body, center, half));
        let forward = -self.pose.road.transform_vector(Vec3::Z);
        let horizontal = Vec3::new(forward.x, 0., forward.z).normalize();
        let mut lift = 0.;
        let mut impulse = Vec3::ZERO;
        let mut speed = self.speed;
        for _ in 0..5 {
            let Some((mut pose, mut ride)) = self.fit(&step, delta, ground) else {
                self.missing_ground = true;
                return None;
            };
            if let Some(r) = &mut ride {
                if lift > 0. {
                    r.lift(lift, &self.axles, &mut pose, step.yaw);
                }
                self.deflect(r, impulse, horizontal);
            }
            let mut contact = sweep(pose.body);
            // A sub-millimetre start can round to zero. Hold a grounded
            // body's pitch if squat alone would prevent pulling away.
            if grip > 0. && contact.is_some_and(|hit| hit.normal.dot(delta) >= 0.) {
                if let (Some(r), Some(previous)) = (&mut ride, &self.ride) {
                    r.constrain(previous, &self.axles, &mut pose, step.yaw);
                    contact = sweep(pose.body);
                }
            }
            let Some(hit) = contact else {
                self.speed = speed;
                self.slide = slide;
                return Some((delta, pose, ride));
            };
            self.hit = Some(hit);
            let n = hit.normal;
            let planar_normal = Vec3::new(n.x, 0., n.z);
            let penetration =
                closing(self.pose.body, pose.body, center, half, n).max(0.) * (1. - hit.time);
            let unsupported = ride.as_ref().is_some_and(|r| r.grip() == 0.);
            let vertical = ride.as_ref().map_or(0., |r| r.velocity.x);
            let velocity = horizontal * speed + slide + Vec3::Y * vertical;
            let closing_speed = (-velocity.dot(n)).max(0.);
            let front = horizontal.dot(n) < -0.35 && speed > 0.;
            let response = self
                .impact
                .as_mut()
                .zip(hit.triangle)
                .map(|(wear, id)| wear.strike(index, id, closing_speed, n, front));
            let change = n * response.as_ref().map_or(closing_speed, |r| r.change);
            let bounce = response.is_some() && closing_speed >= 1.5;
            let broken = response.is_some_and(|r| r.broken);
            if broken || (unsupported && n.y > 0.05) || bounce {
                speed += change.dot(horizontal);
                slide += Vec3::new(change.x, 0., change.z) - horizontal * change.dot(horizontal);
                impulse += change;
            }
            if broken {
                delta += Vec3::new(change.x, 0., change.z) * (step.dt * (1. - hit.time));
                continue;
            }
            self.blocked = true;
            if unsupported && n.y > 0.05 {
                // Keep the tangent velocity. A sloping face redirects a
                // falling chassis outwards even with all wheels off the ground.
                let correction = penetration + 0.004;
                delta += planar_normal * correction;
                lift += n.y * correction;
            } else {
                let out = planar_normal.normalize();
                if out == Vec3::ZERO {
                    return None;
                }
                let along = out.dot(horizontal);
                let correction = penetration / planar_normal.length();
                delta += out * separation(along, -out.dot(delta), correction);
                if !bounce {
                    if speed * along < 0. {
                        speed *= if along.abs() > 0.95 {
                            0.
                        } else {
                            1. - along * along
                        };
                    }
                    slide -= out * slide.dot(out).min(0.);
                }
            }
        }
        None
    }
}
