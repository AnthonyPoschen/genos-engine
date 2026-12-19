//! Approximate peak tangential force at one pneumatic contact.
//! Parameters are fitted per tyre. The support solver supplies the actual
//! normal force. This is a reduced model, with no soil or fluid simulation.
mod rolling;
pub use rolling::{Contact, Response, Road, Spin};

#[derive(Clone, Copy, Debug)]
pub struct Tyre {
    /// Load at which the authored surface friction coefficient is measured.
    pub reference_n: f32,
    /// Fractional loss of friction coefficient near the reference load.
    pub sensitivity: f32,
    /// Limit on load that contributes to traction, independent of support.
    pub saturation_n: f32,
    /// Effective water clearance of the tread in millimetres.
    pub drainage_mm: f32,
    /// Effective footprint pressure in kilopascals.
    pub pressure_kpa: f32,
    /// Wet to dry friction ratio before hydrodynamic lift.
    pub wet_ratio: f32,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Capacity {
    pub limit_n: f32,
    pub lift_fraction: f32,
}

impl Tyre {
    /// A concave force curve gives diminishing returns as load transfers.
    /// Water pressure scales with speed squared. Drainage reduces the fraction
    /// of incident flow trapped at the leading edge of the contact.
    #[must_use]
    pub fn capacity(self, load_n: f32, dry_mu: f32, film_mm: f32, speed_mps: f32) -> Capacity {
        if load_n <= 0. || self.reference_n <= 0. {
            return Capacity::default();
        }
        let load = load_n.min(self.saturation_n);
        let ratio = load / self.reference_n;
        let dry = dry_mu * load / (1. + self.sensitivity * (ratio - 1.));
        let depth = film_mm.max(0.);
        let trapped = depth / (depth + 0.45 + self.drainage_mm);
        let pressure = self.pressure_kpa * ratio.clamp(0.25, 2.).powf(0.15);
        let dynamic_kpa = 0.5 * speed_mps.powi(2) * trapped;
        let lift_fraction = (dynamic_kpa / pressure).clamp(0., 1.);
        let wet = 1. - (1. - self.wet_ratio) * (depth / (depth + 0.15));
        Capacity {
            limit_n: dry * wet * (1. - lift_fraction),
            lift_fraction,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Tyre;
    const TYRE: Tyre = Tyre {
        reference_n: 7500.,
        sensitivity: 0.15,
        saturation_n: 16000.,
        drainage_mm: 5.,
        pressure_kpa: 220.,
        wet_ratio: 0.82,
    };

    #[test]
    fn weight_transfer_costs_axle_grip_and_an_airborne_wheel_cannot_push() {
        let peak = |load| TYRE.capacity(load, 1., 0., 20.).limit_n;
        assert_eq!(peak(0.), 0.);
        assert!(peak(12000.) > peak(7500.));
        assert!(peak(12000.) + peak(3000.) < 2. * peak(7500.));
        assert_eq!(peak(16000.), peak(25000.));
    }

    #[test]
    fn water_lift_depends_on_tread_pressure_depth_and_speed() {
        let slick = Tyre {
            drainage_mm: 0.,
            ..TYRE
        };
        let force = |t: Tyre, film, speed| t.capacity(7500., 1., film, speed).limit_n;
        assert!(force(slick, 0., 32.) > force(slick, 0.1, 32.));
        assert!(force(slick, 0.1, 32.) > force(slick, 2., 32.));
        assert_eq!(force(slick, 2., 32.), 0.);
        assert!(force(TYRE, 2., 32.) > 2000.);
        assert!(force(slick, 2., 8.) > 5000.);
        assert!(
            force(
                Tyre {
                    pressure_kpa: 300.,
                    ..slick
                },
                2.,
                23.
            ) > force(slick, 2., 23.)
        );
    }
}
