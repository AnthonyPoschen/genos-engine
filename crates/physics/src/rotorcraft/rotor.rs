//! One governed rotor. Supply the mass and shaft power supported by this
//! disc, and resolve hub airspeed into components normal and parallel to it.
use super::{Drive, AIR_DENSITY, HOVER_TRIM};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug)]
pub struct RotorSpec {
    pub solidity: f32,
    pub lift_slope: f32,
    pub max_mean_cl: f32,
    pub profile_cd: f32,
    pub inertia_kg_m2: f32,
    pub governor_seconds: f32,
    pub transmission_efficiency: f32,
    pub stall_radians: f32,
    pub max_pitch_radians: f32,
}

#[derive(Clone, Debug)]
pub struct Rotor {
    pub speed_ratio: f32,
    pub shaft_torque_nm: f32,
    spec: RotorSpec,
    pub(super) density_kg_m3: f32,
}

impl Rotor {
    /// Enter the running simulation at governed speed after startup.
    pub fn running(spec: RotorSpec, drive: Drive) -> Self {
        let mut rotor = Self {
            spec,
            density_kg_m3: AIR_DENSITY,
            speed_ratio: 1.,
            shaft_torque_nm: 0.,
        };
        let (_, power) = rotor.load(drive, HOVER_TRIM, 0., 0.);
        rotor.shaft_torque_nm = power / (TAU * drive.rotor_hz);
        rotor
    }

    /// Positive axial velocity moves the disc into the air above it.
    pub fn step(
        &mut self,
        drive: Drive,
        collective: f32,
        axial: f32,
        in_plane: f32,
        dt: f32,
    ) -> f32 {
        let (thrust, power) = self.load(drive, collective, axial, in_plane);
        let rated = drive.shaft_watts * self.spec.transmission_efficiency;
        let omega = TAU * drive.rotor_hz;
        let speed = self.speed_ratio * omega;
        let inertia = self.spec.inertia_kg_m2;
        // A freewheel transmits positive engine torque only. The governor
        // responds over time while rotor angular momentum carries the load.
        let load = power / speed;
        let recovery = (omega - speed) * inertia / (2. * self.spec.governor_seconds);
        let limit = rated / speed.max(omega);
        let target = (load + recovery).clamp(0., limit);
        self.shaft_torque_nm +=
            (target - self.shaft_torque_nm) * (1. - (-dt / self.spec.governor_seconds).exp());
        self.shaft_torque_nm = self.shaft_torque_nm.min(limit);
        self.speed_ratio =
            ((speed + dt * (self.shaft_torque_nm - load) / inertia) / omega).max(0.01);
        thrust
    }

    fn load(&self, drive: Drive, collective: f32, axial: f32, plane: f32) -> (f32, f32) {
        let s = self.spec;
        let area = PI * drive.rotor_radius.powi(2);
        let reference_flow = 2. * AIR_DENSITY * area;
        let flow = 2. * self.density_kg_m3 * area;
        let nominal = drive.tip_speed();
        let tip = nominal * self.speed_ratio;
        let station = 2. / 3. * tip;
        let mu = plane / tip;
        let max_force = AIR_DENSITY * area * s.solidity * s.max_mean_cl * nominal * nominal / 6.;
        let weight = drive.mass_kg * -crate::GRAVITY.y;
        let saturation = s.max_mean_cl / s.lift_slope;
        // A disc without enough pitch authority cannot trim out its load.
        let trim = (saturation * (weight / max_force).min(0.999).atanh()
            + (weight / reference_flow).sqrt() / (2. / 3. * nominal))
            .min(s.max_pitch_radians);
        let travel = (collective - HOVER_TRIM) / HOVER_TRIM;
        let range = if travel < 0. {
            trim
        } else {
            s.max_pitch_radians - trim
        };
        let slope = 0.065_f32.min(range);
        let pitch = trim + travel * (slope + (range - slope) * travel.abs());
        let incidence = pitch * (1. + 1.5 * mu * mu) - axial / station;
        let peak = max_force * (self.density_kg_m3 / AIR_DENSITY) * self.speed_ratio.powi(2);

        // At high reverse flow the wake is swept through the disc. Blend
        // from hover to the windmill branch outside the recirculating wake.
        let hover_inflow = (weight / flow).sqrt();
        let reverse = (-axial / hover_inflow - 2.).clamp(0., 1.);
        let windmill = reverse * reverse * (3. - 2. * reverse);
        let blade = |vi: f32| {
            let angle = incidence - vi / station;
            // Disc-average stall polar. Separated sections lose lift
            // progressively instead of holding peak Cl at every incidence.
            let excess = (angle.abs() / s.stall_radians - 1.).max(0.);
            let attached = 1. / (1. + excess * excess);
            (peak * (angle / saturation).tanh() * attached, attached)
        };
        // Intersect signed blade thrust with wake momentum. Bracketing
        // remains stable on the descending side of the lift curve.
        let momentum = |vi: f32| {
            let normal = vi.abs() + axial.max(0.);
            let sweep = normal + windmill * ((axial + vi).abs() - normal);
            flow * vi * plane.hypot(sweep)
        };
        let bound = (peak / flow).sqrt();
        let (mut lo, mut hi) = if incidence >= 0. {
            (0., bound)
        } else {
            (-bound, 0.)
        };
        for _ in 0..20 {
            let mid = f32::midpoint(lo, hi);
            if momentum(mid) < blade(mid).0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let vi = f32::midpoint(lo, hi);
        let (thrust, attached) = blade(vi);
        // Separated flow still pushes on the projected blade area.
        // This form drag dissipates energy instead of driving the shaft.
        let normal = axial + vi;
        let drag =
            -0.5 * self.density_kg_m3 * area * s.solidity * normal * normal.abs() * (1. - attached);
        let profile = self.density_kg_m3
            * area
            * s.solidity
            * s.profile_cd
            * tip.powi(3)
            * (1. + 4.65 * mu * mu)
            / 8.;
        let induced = thrust * (axial + vi);
        // Only attached flow can transfer wind power back into the shaft.
        // The remainder dissipates in the separated wake.
        let power = profile
            + if induced < 0. {
                induced * attached / (1. + ((incidence - vi / station) / s.stall_radians).powi(4))
            } else {
                induced
            };
        // Under-speed unloads collective proportionally to dynamic
        // pressure, leaving torque headroom to recover governed speed.
        let available =
            drive.shaft_watts * s.transmission_efficiency * self.speed_ratio.min(1.).powi(2);
        if thrust <= 0. || power <= available {
            return (thrust + drag, power);
        }
        // Unload the blades as the transmission reaches its rated power.
        let mut lo = 0.;
        let mut hi = vi;
        for _ in 0..16 {
            let mid = f32::midpoint(lo, hi);
            if momentum(mid) * (axial + mid) + profile > available {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        (momentum(lo), available.max(profile))
    }
}
