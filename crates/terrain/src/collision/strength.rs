/// Resistance of one contact area to impacts and sustained pressure.
#[derive(Debug, Clone, Copy)]
pub struct Strength {
    /// Total impact energy in kJ that breaks an undamaged area.
    pub endurance_kj: f32,
    /// A steady force at or below this threshold causes no damage.
    pub yield_n: f32,
    /// Time to failure at twice the threshold or higher.
    pub yield_seconds: f32,
}

/// Permanent damage to one contact area, from zero (intact) to one (broken).
#[derive(Default, Debug, Clone, Copy)]
pub struct Fatigue {
    damage: f64,
}

impl Fatigue {
    /// Apply steady force for `dt` seconds. Pass each impact's energy only once.
    /// Damage from force rises linearly between the threshold and twice that force.
    pub fn load(&mut self, material: Strength, dt: f32, impact_kj: f32, force_n: f32) -> f32 {
        if impact_kj > 0. && material.endurance_kj > 0. {
            self.damage += f64::from(impact_kj) / f64::from(material.endurance_kj);
        }
        if force_n > material.yield_n
            && material.yield_n > 0.
            && material.yield_seconds > 0.
            && dt > 0.
        {
            let overload = ((force_n - material.yield_n) / material.yield_n).min(1.);
            self.damage += f64::from(overload) * f64::from(dt) / f64::from(material.yield_seconds);
        }
        self.damage = self.damage.min(1.);
        self.fraction()
    }

    #[must_use]
    pub fn fraction(&self) -> f32 {
        genos_math::f32_from_f64(self.damage)
    }
}

#[cfg(test)]
mod tests {
    use super::{Fatigue, Strength};

    const PANEL: Strength = Strength {
        endurance_kj: 12.,
        yield_n: 4000.,
        yield_seconds: 1.,
    };

    #[test]
    fn modest_impacts_accumulate_but_resting_contact_does_no_work() {
        let mut panel = Fatigue::default();
        let dt = 1. / 120.;
        assert!((panel.load(PANEL, dt, 4., 0.) - 1. / 3.).abs() < f32::EPSILON);
        for force in [0., 3500., 4000.] {
            for _ in 0..1200 {
                panel.load(PANEL, dt, 0., force);
            }
        }
        assert!((panel.fraction() - 1. / 3.).abs() < f32::EPSILON);
        assert!(panel.load(PANEL, dt, 4., 0.) < 1.);
        assert!(panel.load(PANEL, dt, 4., 0.) >= 1.);
        assert!(panel.load(PANEL, dt, 4., 0.) <= 1.);
    }

    #[test]
    fn sustained_pressure_breaks_the_panel_at_the_same_time_across_step_sizes() {
        for hz in [30_u16, 120, 240] {
            let dt = 1. / f32::from(hz);
            for (force, seconds) in [(6000., 2), (8000., 1), (40_000., 1)] {
                let mut panel = Fatigue::default();
                for _ in 1..hz * seconds {
                    panel.load(PANEL, dt, 0., force);
                }
                assert!((0.9..1.).contains(&panel.fraction()));
                assert!(panel.load(PANEL, dt, 0., force) >= 1.);
            }
        }
    }
}
