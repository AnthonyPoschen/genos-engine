//! One contact per wheel. All speeds and forces use the wheel frame.
use super::Tyre;

#[derive(Clone, Copy, Debug)]
pub struct Road {
    pub adhesion: f32,
    pub engagement: f32,
    pub firmness: f32,
    pub sliding: f32,
    pub rolling: f32,
    pub moisture: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Response {
    pub compound: f32,
    pub tread: f32,
    pub inertia: f32,
    pub relaxation_m: f32,
    /// Initial slopes per newton at reference and double reference load.
    pub longitudinal: [f32; 2],
    pub cornering: [f32; 2],
    pub peak_ratio: [f32; 2],
    pub peak_angle: [f32; 2],
    pub sliding: f32,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Spin {
    pub omega: f32,
    pub slip_ratio: f32,
    pub longitudinal_n: f32,
    pub lateral_n: f32,
    pub limit_n: f32,
    pub lift_fraction: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub dt: f32,
    pub radius: f32,
    pub speed: f32,
    pub side: f32,
    pub load: f32,
    pub grip: f32,
    pub film_mm: f32,
    pub torque_nm: f32,
    pub brake_nm: f32,
    pub lateral_stop_n: f32,
    pub longitudinal_stop_n: f32,
}

// Rational rise with an independent initial slope and a flat tangent at peak.
// Smoothly blend to sliding friction by a locked wheel or a broadside skid.
fn curve(slip: f32, peak: f32, slope: f32, sliding: f32) -> f32 {
    let x = slip.abs() / peak;
    if x < 1. {
        let rise = slope * slip.abs();
        (rise / (rise + (1. - x).powi(2))).copysign(slip)
    } else {
        let t = ((slip.abs() - peak) / (1. - peak)).min(1.);
        (1. - (1. - sliding) * t * t * (3. - 2. * t)).copysign(slip)
    }
}

impl Response {
    #[must_use]
    pub fn dry_mu(self, road: Road, grip: f32) -> f32 {
        grip * (road.firmness * road.adhesion * self.compound
            + (1. - road.firmness) * road.engagement * self.tread)
    }

    /// Solve the tyre reaction and spin together. Brake torque can hold a
    /// stopped wheel but cannot drive it backwards.
    #[must_use]
    pub fn step(self, tyre: Tyre, road: Road, contact: Contact, previous: Spin) -> Spin {
        let scale = contact.dt / self.inertia;
        let free = previous.omega + contact.torque_nm * scale;
        let brake = (contact.brake_nm + road.rolling * contact.load * contact.radius) * scale;
        let omega = |force: f32| {
            let w = free - force * contact.radius * scale;
            (w.abs() - brake).max(0.).copysign(w)
        };
        let speed = contact.speed.hypot(contact.side);
        let mu = self.dry_mu(road, contact.grip) * (1. - road.moisture * (1. - tyre.wet_ratio));
        let cap = tyre.capacity(contact.load, mu, contact.film_mm, speed);
        let limit = cap.limit_n;
        if limit <= 0. {
            return Spin {
                omega: omega(0.),
                lift_fraction: cap.lift_fraction,
                ..Spin::default()
            };
        }
        let load = contact.load.min(tyre.saturation_n);
        let load_fraction = (load / tyre.reference_n - 1.).clamp(0., 1.);
        let interpolate = |p: [f32; 2]| p[0] + load_fraction * (p[1] - p[0]);
        let sliding = self.sliding * road.sliding;
        let denom = contact.speed.abs().max(1.);
        let angle = contact.side.atan2(denom);
        let target = -limit
            * curve(
                angle,
                interpolate(self.peak_angle),
                interpolate(self.cornering) * load / limit,
                sliding,
            );
        let retained = (-contact.dt * speed / self.relaxation_m).exp() * (speed / 3.).min(1.);
        let side = target + (previous.lateral_n - target) * retained;
        let side = if side * contact.side > 0. {
            0.
        } else {
            side.clamp(-contact.lateral_stop_n, contact.lateral_stop_n)
        };
        let peak = interpolate(self.peak_ratio);
        let slope = interpolate(self.longitudinal) * load / limit;
        let slip = |force| (omega(force) * contact.radius - contact.speed) / denom;
        // Project both demands together. A locked tyre slides along the
        // velocity vector and loses steering authority.
        let forces = |force| {
            let ratio = slip(force);
            let x = limit * curve(ratio, peak, slope, sliding);
            let lock = ((-ratio * contact.speed.signum() - peak) / (1. - peak)).clamp(0., 1.);
            let y = side * (1. - lock) - limit * sliding * lock * contact.side / speed.max(0.001);
            let x = x * (1. - lock + lock * contact.speed.abs() / speed.max(0.001));
            let factor = limit / (x * x + y * y).sqrt().max(limit);
            (
                x * factor,
                (y * factor).clamp(-contact.lateral_stop_n, contact.lateral_stop_n),
            )
        };
        // Bounded implicit solve prevents the stiff tyre spring from alternating
        // between forward and reverse slip at walking speed.
        let bound = contact.longitudinal_stop_n.min(limit);
        let mut lo = -bound;
        let mut hi = bound;
        for _ in 0..16 {
            let mid = f32::midpoint(lo, hi);
            let demand = forces(mid).0;
            if (demand - mid).abs() < 0.001 {
                lo = mid;
                hi = mid;
                break;
            }
            if demand > mid {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let x = f32::midpoint(lo, hi);
        let reserve = (limit * limit - x * x).max(0.).sqrt();
        Spin {
            omega: omega(x),
            slip_ratio: slip(x),
            longitudinal_n: x,
            lateral_n: forces(x).1.clamp(-reserve, reserve),
            limit_n: limit,
            lift_fraction: cap.lift_fraction,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TYRE: Tyre = Tyre {
        reference_n: 7500.,
        sensitivity: 0.12,
        saturation_n: 16500.,
        drainage_mm: 5.,
        pressure_kpa: 200.,
        wet_ratio: 0.8,
    };
    const ROAD: Road = Road {
        adhesion: 1.,
        engagement: 0.7,
        firmness: 1.,
        sliding: 0.9,
        rolling: 0.,
        moisture: 0.,
    };
    const RESPONSE: Response = Response {
        compound: 1.,
        tread: 1.,
        inertia: 7.,
        relaxation_m: 0.35,
        longitudinal: [18., 15.],
        cornering: [10., 8.],
        peak_ratio: [0.11, 0.12],
        peak_angle: [0.15, 0.18],
        sliding: 0.95,
    };
    const CONTACT: Contact = Contact {
        dt: 1. / 120.,
        radius: 0.5,
        speed: 10.,
        side: 0.,
        load: 7500.,
        grip: 1.,
        film_mm: 0.,
        torque_nm: 0.,
        brake_nm: 0.,
        lateral_stop_n: f32::INFINITY,
        longitudinal_stop_n: f32::INFINITY,
    };

    #[test]
    fn tread_and_compound_act_on_different_surfaces() {
        let slick = Response {
            compound: 1.3,
            tread: 0.05,
            ..RESPONSE
        };
        let loose = Road {
            firmness: 0.1,
            ..ROAD
        };
        assert!(slick.dry_mu(ROAD, 1.) > RESPONSE.dry_mu(ROAD, 1.));
        assert!(slick.dry_mu(loose, 1.) < RESPONSE.dry_mu(loose, 1.));
    }

    #[test]
    fn load_moves_the_peak_and_stiffness_changes_only_the_rise() {
        let force = |r: Response, load, angle: f32| {
            let c = Contact {
                load,
                side: CONTACT.speed * angle.tan(),
                ..CONTACT
            };
            let mut s = Spin {
                omega: 20.,
                ..Spin::default()
            };
            for _ in 0..90 {
                s = r.step(TYRE, ROAD, c, s);
            }
            -s.lateral_n
        };
        let soft = Response {
            cornering: [5., 4.],
            ..RESPONSE
        };
        assert!(force(soft, 7500., 0.02) < force(RESPONSE, 7500., 0.02));
        assert!((force(soft, 7500., 0.15) - 7500.).abs() < 1.);
        let loaded = force(RESPONSE, 15000., 0.18);
        assert!(loaded > force(RESPONSE, 15000., 0.15) && loaded < 15000.);
        assert!(loaded > force(RESPONSE, 15000., 0.5));
    }

    #[test]
    fn a_locked_wheel_slides_then_spins_up_after_release_in_both_directions() {
        for sign in [-1., 1.] {
            let mut c = Contact {
                speed: sign * 10.,
                brake_nm: 6000.,
                ..CONTACT
            };
            let mut s = Spin {
                omega: sign * 20.,
                ..Spin::default()
            };
            for _ in 0..30 {
                s = RESPONSE.step(TYRE, ROAD, c, s);
            }
            assert!(s.omega.abs() < 0.001 && (s.slip_ratio + sign).abs() < 0.001);
            assert!(s.longitudinal_n * sign < -6000.);
            c.brake_nm = 0.;
            for _ in 0..30 {
                s = RESPONSE.step(TYRE, ROAD, c, s);
            }
            assert!(s.slip_ratio.abs() < 0.001 && s.longitudinal_n.abs() < 1.);
        }
    }

    #[test]
    fn combined_slip_shares_grip_and_airborne_spin_carries_no_force() {
        let c = Contact {
            speed: 4.,
            side: 1.,
            torque_nm: 5200.,
            ..CONTACT
        };
        let mut s = Spin::default();
        for _ in 0..60 {
            s = RESPONSE.step(TYRE, ROAD, c, s);
            assert!(s.longitudinal_n.hypot(s.lateral_n) <= s.limit_n + 0.001);
        }
        assert!(s.slip_ratio > 1. && s.lateral_n < -1000. && s.longitudinal_n > 1000.);
        let air = RESPONSE.step(TYRE, ROAD, Contact { load: 0., ..c }, s);
        assert!(air.omega > s.omega && air.longitudinal_n == 0. && air.lateral_n == 0.);
    }
}
