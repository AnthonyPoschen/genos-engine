//! Torque bias across a driven axle with no locking preload.

#[derive(Clone, Copy, Debug)]
pub struct Axle {
    /// Maximum high-side to low-side torque ratio. One is an open axle.
    pub bias: f32,
}

impl Axle {
    /// Split shaft torque between equal-inertia wheels. Predict their free
    /// speeds using the last signed tyre reactions. The coupling opposes
    /// that difference up to the bias limit. Excess drive still spins wheels.
    #[must_use]
    pub fn drive(
        self,
        request_nm: f32,
        omega: [f32; 2],
        reaction_nm: [f32; 2],
        inertia: f32,
        dt: f32,
    ) -> [f32; 2] {
        let half = 0.5 * request_nm;
        let bias = self.bias.max(1.);
        let limit = half.abs() * (bias - 1.) / (bias + 1.);
        let equalise =
            0.5 * ((omega[1] - omega[0]) * inertia / dt + reaction_nm[0] - reaction_nm[1]);
        let transfer = equalise.clamp(-limit, limit);
        [half + transfer, half - transfer]
    }

    /// Steady state for callers without wheel inertia. Return signed left and right torques in N m. Share equally until
    /// one tyre saturates, then transfer only what its mate can support.
    /// No locking preload: a wheel in the air cannot provide reaction.
    #[must_use]
    pub fn split(self, request_nm: f32, capacities_nm: [f32; 2]) -> [f32; 2] {
        let [left, right] = capacities_nm.map(|n| n.max(0.));
        let demand = request_nm.abs();
        let low = (0.5 * demand).min(left.min(right));
        let high = (demand - low)
            .min(low * self.bias.max(1.))
            .min(left.max(right));
        let pair = if left < right {
            [low, high]
        } else {
            [high, low]
        };
        pair.map(|torque| torque.copysign(request_nm))
    }
}

#[cfg(test)]
mod tests {
    use super::Axle;

    #[test]
    fn coupling_conserves_shaft_torque_and_limits_speed_correction() {
        let axle = Axle { bias: 3. };
        for sign in [-1., 1.] {
            let drive = |diff: Axle, speed: f32| {
                diff.drive(400. * sign, [0., speed * sign], [0.; 2], 2., 0.01)
            };
            assert_eq!(drive(axle, 0.5), [250. * sign, 150. * sign]);
            assert_eq!(drive(axle, -5.), [100. * sign, 300. * sign]);
            assert_eq!(drive(Axle { bias: 1. }, -5.), [200. * sign; 2]);
        }
        assert_eq!(
            axle.drive(400., [1.; 2], [200., 0.], 2., 0.01),
            [300., 100.]
        );
        assert_eq!(axle.drive(0., [1., 20.], [200., 0.], 2., 0.01), [0.; 2]);
    }

    #[test]
    fn the_weak_wheel_limits_both_outputs_in_either_direction() {
        let axle = Axle { bias: 3. };
        assert_eq!(axle.split(100., [80., 500.]), [50., 50.]);
        assert_eq!(axle.split(300., [80., 500.]), [80., 220.]);
        assert_eq!(axle.split(-600., [500., 80.]), [-240., -80.]);
        assert_eq!(axle.split(600., [0., 500.]), [0., 0.]);
        assert_eq!(Axle { bias: 1. }.split(600., [500., 80.]), [80., 80.]);
    }

    #[test]
    fn torque_never_exceeds_request_grip_or_bias() {
        for bias in [1., 2.5, 4.5] {
            for left in [0., 25., 250., 1000.] {
                for right in [0., 25., 250., 1000.] {
                    for demand in [-500., 0., 100., 500., 3000.] {
                        let [a, b] = Axle { bias }.split(demand, [left, right]);
                        assert!(a * demand >= 0. && b * demand >= 0.);
                        assert!(a.abs() <= left && b.abs() <= right);
                        assert!(a.abs() + b.abs() <= demand.abs());
                        assert!(a.abs().max(b.abs()) <= bias * a.abs().min(b.abs()));
                    }
                }
            }
        }
    }
}
