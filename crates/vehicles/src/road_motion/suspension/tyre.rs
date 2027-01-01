//! Vertical force and its inverse share the same piecewise linear curve.
//! The end segment continues past the last sample to avoid a force plateau.
#[derive(Clone, Copy)]
pub(crate) struct TyreSpring {
    step_m: f32,
    loads_n: [f32; 17],
    last: u8,
}

impl TyreSpring {
    pub(crate) fn linear(rate: f32) -> Self {
        let mut loads_n = [0.; 17];
        loads_n[1] = rate;
        Self {
            step_m: 1.,
            loads_n,
            last: 1,
        }
    }

    pub(crate) fn sampled(step_m: f32, loads: &[f32], max_rate: f32) -> Result<Self, String> {
        let mut curve = Self::linear(0.);
        if !(2..=curve.loads_n.len()).contains(&loads.len()) || loads[0] != 0. {
            return Err("tyre curve needs 2 to 17 loads starting at zero".into());
        }
        for pair in loads.windows(2) {
            let slope = (pair[1] - pair[0]) / step_m;
            if !(slope > 0. && slope <= max_rate) {
                return Err(format!(
                    "tyre curve slope must be positive and at most {max_rate} N/m"
                ));
            }
        }
        curve.step_m = step_m;
        curve.last = u8::try_from(loads.len() - 1).map_err(|_| "too many tyre samples")?;
        curve.loads_n[..loads.len()].copy_from_slice(loads);
        Ok(curve)
    }

    pub(crate) fn depth(&self, load: f32) -> f32 {
        let mut i = 0_u8;
        while i + 1 < self.last && load > self.loads_n[usize::from(i + 1)] {
            i += 1;
        }
        let a = self.loads_n[usize::from(i)];
        let b = self.loads_n[usize::from(i + 1)];
        self.step_m * (f32::from(i) + (load - a) / (b - a))
    }

    pub(crate) fn force(&self, depth: f32) -> f32 {
        let sample = depth.max(0.) / self.step_m;
        let mut i = 0_u8;
        while i + 1 < self.last && sample > f32::from(i + 1) {
            i += 1;
        }
        let a = self.loads_n[usize::from(i)];
        let b = self.loads_n[usize::from(i + 1)];
        a + (b - a) * (sample - f32::from(i))
    }

    pub(crate) fn secant_rate(&self, depth: f32) -> f32 {
        if depth > 0. {
            self.force(depth) / depth
        } else {
            self.loads_n[1] / self.step_m
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TyreSpring;

    #[test]
    fn tyre_preload_and_force_agree_between_and_beyond_samples() -> Result<(), String> {
        let curve = TyreSpring::sampled(0.01, &[0., 1000., 4000.], 400_000.)?;
        for (depth, force) in [(0., 0.), (0.005, 500.), (0.015, 2500.), (0.03, 7000.)] {
            assert!((curve.force(depth) - force).abs() < 0.01);
            assert!((curve.depth(force) - depth).abs() < 1e-6);
        }
        for loads in [[1., 2., 3.], [0., 1., 1.], [0., 2., 1.], [0., 1., 5000.]] {
            assert!(TyreSpring::sampled(0.01, &loads, 400_000.).is_err());
        }
        Ok(())
    }
}
