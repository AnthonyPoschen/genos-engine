//! One rigid body from stationary suspension through free flight and back.
//! Coordinates accumulate in f64 since a regional position can be 20 km out.
use super::{f32_from_f64, Ground, Hull, Mat4, RoadCar, Suspension, Vec3};
use genos_physics::Body;

#[derive(Clone, Copy)]
pub(super) struct Handling {
    pub support: Option<(f32, Vec3)>,
    pub touch: Option<Vec3>,
    pub angular: Vec3,
    pub vertical: f32,
    pub airtime: f32,
    pub last_flight: f32,
    pub peak_gap: f32,
    pub rubble_delta: Vec3,
}

impl RoadCar {
    /// # Errors
    /// Rejects non-finite inputs, negative time or mass, and positive loads
    /// on a vehicle without suspension.
    pub fn settle(
        &mut self,
        seconds: f32,
        kg: f32,
        point: Vec3,
        ground: &Ground<'_>,
        trees: &mut [&mut super::Tree],
    ) -> Result<(), &'static str> {
        if ![seconds, kg, point.x, point.y, point.z]
            .into_iter()
            .all(f32::is_finite)
            || kg < 0.
            || seconds < 0.
        {
            return Err("invalid parked vehicle load or time step");
        }
        if kg > 0. && self.ride.is_none() {
            return Err("a vehicle load needs suspension");
        }
        self.park();
        self.handling.support = Some((kg, point));
        self.step_with_trees(seconds, 0., 0., 1., ground, trees);
        self.handling.support = None;
        self.park();
        Ok(())
    }

    pub(super) fn axes(&self) -> (Vec3, Vec3) {
        let (sin, cos) = self.yaw.sin_cos();
        (Vec3::new(sin, 0., -cos), Vec3::new(cos, 0., sin))
    }

    pub(super) fn velocity(&self) -> Vec3 {
        self.axes().0 * self.speed + self.slide + Vec3::Y * self.handling.vertical
    }

    pub fn tumbling(&self) -> bool {
        self.pose.body.cols[5] < 0.7
    }

    fn flight(&mut self, dt: f32, ride: &Suspension) {
        let h = &mut self.handling;
        let supported = ride.loads.iter().any(|n| *n > 0.)
            || ride.solid.iter().any(|contact| contact.2 > 0.);
        if !supported && self.pose.body.cols[5] > 0. {
            h.airtime += dt;
            h.peak_gap = h.peak_gap.max(ride.offset.x);
        } else if h.airtime > 0. {
            h.last_flight = h.airtime;
            h.airtime = 0.;
        }
    }

    pub(super) fn translate_body(&mut self, delta: Vec3) {
        self.x += f64::from(delta.x);
        self.z += f64::from(delta.z);
        self.pose.body.cols[12] = f32_from_f64(self.x);
        self.pose.body.cols[13] += delta.y;
        self.pose.body.cols[14] = f32_from_f64(self.z);
    }

    // Wheel vertical speeds already carry m * distance² about roll and pitch.
    // Subtract those moments from the chassis proxy without changing yaw.
    pub(super) fn inertia_box(&self, ride: &Suspension, half: Vec3) -> Vec3 {
        let t = ride.tune;
        let whole = Vec3::new(half.x, half.y.hypot(t.roll_arm_m), half.z);
        let half = self.payload.inertia(ride, whole);
        let Some(wheel) = t.wheel else {
            return half;
        };
        // Include the parallel-axis shift between sprung and total mass.
        let height = half.y;
        let fraction = 4. * wheel.unsprung_kg / t.mass_kg;
        let offset = (1. - fraction).recip();
        let roll = (0.5 * self.axles.track).powi(2) + ride.cg.x.powi(2) * offset;
        let pitch = (0.5 * self.axles.wheelbase).powi(2) + ride.cg.z.powi(2) * offset;
        // A box cannot represent arbitrary principal moments. Limit the
        // subtraction if a squared dimension would otherwise go negative.
        let shift = roll.midpoint(pitch);
        let adjust = 0.5 * (pitch - roll);
        let scale = (3. * fraction)
            .min(height.powi(2) / shift)
            .min(if adjust > 0. {
                half.z.powi(2) / adjust
            } else if adjust < 0. {
                half.x.powi(2) / -adjust
            } else {
                f32::INFINITY
            });
        Vec3::new(
            (half.x.powi(2) + scale * adjust).max(0.).sqrt(),
            (height.powi(2) - scale * shift).max(0.).sqrt(),
            (half.z.powi(2) - scale * adjust).max(0.).sqrt(),
        )
    }

    pub(super) fn chassis(&self, ride: &Suspension, start: Mat4) -> Body {
        let half = self.bounds.map_or(
            Vec3::new(
                self.axles.track * 0.6,
                ride.curb_cg.y,
                self.axles.wheelbase * 0.75,
            ),
            |b| b.1,
        );
        let inertia = self.inertia_box(ride, half);
        let mut body = Body::cuboid(start.transform_point(ride.cg), ride.tune.mass_kg, inertia);
        body.orientation = Hull::new(start, Vec3::ZERO, half).orientation();
        body
    }

    pub(super) fn integrate(
        &mut self,
        dt: f32,
        mut ride: Suspension,
        base: &Ground<'_>,
        ground: &Ground<'_>,
        trees: &mut [&mut super::Tree],
        obstacles: Option<&super::Obstacles>,
    ) -> Option<()> {
        let t = ride.tune;
        let cg = ride.cg;
        let start = self.pose.body;
        let mut body = self.chassis(&ride, start);
        body.velocity = self.velocity();
        body.angular_velocity = self.handling.angular;
        body.restitution = self.impact.as_ref().map_or(0.15, |d| d.restitution);
        body.friction = 0.23;
        self.payload.apply(&ride, &mut body, dt);
        let origin = body.position;
        let field = genos_math::curvature::acceleration(origin, body.velocity, genos_physics::GRAVITY.y);
        if let Some((kg, point)) = self.handling.support {
            let arm = start.transform_vector(point - cg);
            let impulse = field * (kg * dt);
            if let Some(wheel) = t.wheel {
                ride.apply_chassis(&mut body, wheel, arm, impulse);
            } else {
                body.apply_impulse(arm, impulse);
            }
        }
        if t.wheel.is_none() {
            body.velocity += field * dt;
        }
        ride.support(&self.axles, &mut self.pose, &mut body, ground, dt)?;
        let contacts = self.tread_contacts(&body, &ride, obstacles);
        if contacts.is_empty() {
            self.traction(&mut body, &mut ride, dt, obstacles);
        }
        if let Some(wheel) = t.wheel {
            body.velocity += field * dt;
            ride.compliant_support(wheel, &mut body, self.axles.track, dt, field.y);
        }
        if !contacts.is_empty() {
            self.crawl(&mut body, &mut ride, contacts, dt, obstacles);
        }
        if let (Some(index), Some(hull)) = (obstacles.filter(|_| !self.read_only_world), self.hull()) {
            let before = body.velocity;
            let reactions = ride.patches.map(|patch| (patch.point, -patch.impulse));
            index.step_with_body(dt, base, hull, &mut body, &reactions);
            self.handling.rubble_delta += body.velocity - before;
        }
        body.friction = 0.55;
        if let Some(wheel) = t.wheel {
            ride.advance_wheels(wheel, &mut body, dt);
        }
        body.advance_rotation(dt);
        let delta = body.position - origin + body.velocity * dt + start.transform_vector(cg)
            - body.orientation.rotate(cg);
        self.pose.body = Mat4::from_translation(start.transform_point(Vec3::ZERO))
            * Mat4::from_quat(body.orientation);
        if self.handling.support.is_some() {
            self.translate_body(Vec3::Y * delta.y);
        } else {
            self.translate_body(delta);
        }
        self.terrain_contacts(&mut body, base, cg);
        self.solid_contacts(&mut body, start, cg, &ride, dt, trees, obstacles);
        let nose = body.orientation.rotate(-Vec3::Z);
        self.yaw = nose.x.atan2(-nose.z);
        let (forward, right) = self.axes();
        self.speed = body.velocity.dot(forward);
        self.slide = right * body.velocity.dot(right);
        self.handling.angular = body.angular_velocity;
        self.handling.vertical = body.velocity.y;
        self.flight(dt, &ride);
        self.ride = Some(ride);
        Some(())
    }
}

impl Default for Handling {
    fn default() -> Self {
        Self {
            support: None,
            touch: None,
            angular: Vec3::ZERO,
            vertical: 0.,
            airtime: 0.,
            last_flight: 0.,
            peak_gap: 0.,
            rubble_delta: Vec3::ZERO,
        }
    }
}
