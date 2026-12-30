//! Governed rotor, cyclic moments and free flight.
mod flight;
pub use flight::{Airframe, Controls, Flight};
mod rotor;
pub use rotor::{Rotor, RotorSpec};
pub const AIR_DENSITY: f32 = 1.225;

#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub mass_kg: f32,
    pub shaft_watts: f32,
    pub rotor_hz: f32,
    pub rotor_radius: f32,
}

impl Drive {
    pub fn tip_speed(self) -> f32 {
        std::f32::consts::TAU * self.rotor_hz * self.rotor_radius
    }

    /// Shared approximation for control authority. At fixed disc geometry,
    /// ideal induced power grows as thrust^1.5, while blade loading at
    /// fixed incidence grows as tip speed squared. Use the lower limit.
    pub fn authority(self, reference: Self) -> f32 {
        let power = (self.shaft_watts.max(0.) / reference.shaft_watts).cbrt();
        let rpm = self.rotor_hz.max(0.) / reference.rotor_hz;
        (power * power).min(rpm * rpm)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CyclicSpec {
    pub reference: Drive,
    pub pitch: Response,
    pub roll: Response,
    pub max_flap: f32,
}

#[derive(Clone, Debug)]
pub struct Cyclic {
    spec: CyclicSpec,
    pitch: Axis,
    roll: Axis,
}

impl Cyclic {
    pub fn new(spec: CyclicSpec) -> Self {
        Self {
            spec,
            pitch: Axis::default(),
            roll: Axis::default(),
        }
    }
    /// Pitch then roll. Each axis stores remaining mouse travel, stick and
    /// mouse flap (rad), then stick and mouse body rates (rad/s).
    pub fn state(&self) -> [[f32; 5]; 2] {
        [&self.pitch, &self.roll].map(|a| {
            [
                a.requested,
                a.stick_flap,
                a.mouse_flap,
                a.stick_rate,
                a.mouse_rate,
            ]
        })
    }

    /// Restore both axes together, leaving the airframe calibration intact.
    ///
    /// # Errors
    /// Returns an error if either axis contains a non-finite value.
    pub fn restore(&mut self, state: [[f32; 5]; 2]) -> Result<(), &'static str> {
        if !state.iter().flatten().all(|v| v.is_finite()) {
            return Err("Non-finite cyclic state");
        }
        [self.pitch, self.roll] = state.map(
            |[requested, stick_flap, mouse_flap, stick_rate, mouse_rate]| Axis {
                requested,
                stick_flap,
                mouse_flap,
                stick_rate,
                mouse_rate,
            },
        );
        Ok(())
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.spec);
    }

    pub fn request(&mut self, pitch: f32, roll: f32) {
        self.pitch.requested += pitch;
        self.roll.requested += roll;
    }

    /// Advance the tip-path plane before applying the resulting hub load.
    /// Flapping response follows shaft travel in radians, independent of fps.
    pub fn deflect(&mut self, drive: Drive, stick: [f32; 2], dt: f32) {
        let blend = 1. - (-std::f32::consts::TAU * drive.rotor_hz * dt).exp();
        self.pitch
            .deflect(&self.spec, &self.spec.pitch, stick[0], blend);
        self.roll
            .deflect(&self.spec, &self.spec.roll, stick[1], blend);
    }

    /// Cabin pitch and roll rates in radians per second.
    pub fn rates(&self) -> [f32; 2] {
        let rate = |axis: &Axis| axis.stick_rate + axis.mouse_rate;
        [rate(&self.pitch), rate(&self.roll)]
    }

    pub fn tilt(&self) -> [f32; 2] {
        [self.pitch.tilt(), self.roll.tilt()]
    }

    /// The hub transmits a bending moment plus r cross F from off-axis lift.
    pub fn integrate(&mut self, drive: Drive, airspeed: f32, thrust_arm: f32, dt: f32) -> [f32; 2] {
        self.integrate_in_air(drive, airspeed, thrust_arm, dt, AIR_DENSITY)
    }

    fn integrate_in_air(
        &mut self,
        drive: Drive,
        airspeed: f32,
        thrust_arm: f32,
        dt: f32,
        density: f32,
    ) -> [f32; 2] {
        let advance = |axis: &mut Axis, response: &Response| {
            let flow = (airspeed, density);
            axis.step(&self.spec, response, drive, flow, thrust_arm, dt)
        };
        [
            advance(&mut self.pitch, &self.spec.pitch),
            advance(&mut self.roll, &self.spec.roll),
        ]
    }

    pub fn step(&mut self, drive: Drive, airspeed: f32, stick: [f32; 2], dt: f32) -> [f32; 2] {
        self.deflect(drive, stick, dt);
        self.integrate(drive, airspeed, 0., dt)
    }
}

/// One cyclic axis in body coordinates. Mouse travel requests a displacement
/// in radians. The remaining travel is consumed only by actual rotation.
#[derive(Clone, Debug, Default)]
struct Axis {
    requested: f32,
    stick_flap: f32,
    mouse_flap: f32,
    stick_rate: f32,
    mouse_rate: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Response {
    // Radius of gyration (m), available rotor moment (N m), rotor damping
    // (N m s/rad) and effective aerodynamic area times arm squared (m^4).
    pub radius: f32,
    pub moment: f32,
    pub damping: f32,
    pub area_arm_squared: f32,
}

impl Axis {
    fn tilt(&self) -> f32 {
        self.stick_flap + self.mouse_flap
    }

    fn deflect(&mut self, spec: &CyclicSpec, axis: &Response, stick: f32, blend: f32) {
        let stiffness = axis.damping.powi(2) / (4. * spec.reference.mass_kg * axis.radius.powi(2));
        let target = (stick + self.requested * stiffness / axis.moment).clamp(-1., 1.);
        self.stick_flap += (stick * spec.max_flap - self.stick_flap) * blend;
        self.mouse_flap += ((target - stick) * spec.max_flap - self.mouse_flap) * blend;
    }

    fn step(
        &mut self,
        spec: &CyclicSpec,
        axis: &Response,
        drive: Drive,
        (airspeed, density): (f32, f32),
        thrust_arm: f32,
        dt: f32,
    ) -> f32 {
        let mass = drive.mass_kg;
        let inertia = mass * axis.radius.powi(2);
        // Rotation adds local crossflow rate * arm. Linearizing the
        // aerodynamic moment about the current airspeed gives damping
        // proportional to rho * speed * area * arm².
        // At the representative two-thirds blade station the additional
        // aerodynamic resistance scales with the ratio of dynamic pressures.
        let speed_ratio = airspeed / (drive.tip_speed() * (2. / 3.)).max(1.);
        let rotor_damping = axis.damping * (1. + 2. * speed_ratio.powi(2));
        let damping = rotor_damping * (mass / spec.reference.mass_kg).sqrt()
            + 0.5 * density * airspeed * axis.area_arm_squared;
        // Small-angle hub stiffness and thrust moment, in N m per radian.
        let stiffness = axis.moment * drive.authority(spec.reference) / spec.max_flap + thrust_arm;
        let stick_torque = self.stick_flap * stiffness;
        let mouse_torque = self.mouse_flap * stiffness;
        self.stick_rate += (stick_torque - damping * self.stick_rate) / inertia * dt;
        self.mouse_rate += (mouse_torque - damping * self.mouse_rate) / inertia * dt;
        self.requested -= self.mouse_rate * dt;
        (self.mouse_rate + self.stick_rate) * dt
    }
}

pub const HOVER_TRIM: f32 = 0.5;

#[test]
fn cyclic_resume_keeps_both_control_sources() {
    let drive = Drive {
        mass_kg: 1250.,
        shaft_watts: 317_000.,
        rotor_hz: 7.875,
        rotor_radius: 4.17,
    };
    let axis = Response {
        radius: 1.,
        moment: 5000.,
        damping: 500.,
        area_arm_squared: 2.,
    };
    let spec = CyclicSpec {
        reference: drive,
        pitch: axis,
        roll: axis,
        max_flap: 0.1,
    };
    let mut live = Cyclic::new(spec);
    live.request(0.2, -0.3);
    live.step(drive, 20., [-0.4, 0.35], 0.01);
    let mut loaded = Cyclic::new(spec);
    loaded.restore(live.state()).unwrap();
    let mut invalid = live.state();
    invalid[0][1] = 0.;
    invalid[1][4] = f32::NAN;
    assert!(loaded.restore(invalid).is_err());
    for _ in 0..120 {
        let advance = |c: &mut Cyclic| c.step(drive, 30., [0.; 2], 0.01).map(f32::to_bits);
        assert_eq!(advance(&mut live), advance(&mut loaded));
    }
}
