//! The cosmetic casing a shot throws out: a rigid particle with gravity, a
//! bounce on a ground plane and a fade. Local only: each client spawns it
//! from the replicated fire event, seeded by the shot count, so every client
//! draws the same throw without sending it.

use crate::mechanism::Mechanism;
use crate::motion::Rigid;

/// Gravity, metres a second squared.
pub const GRAVITY: f64 = 9.81;
/// The integration step, seconds.
pub const STEP: f64 = 1.0 / 240.0;

/// A casing as it left the port.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Casing {
    /// Seconds on the weapon's clock.
    pub spawn: f64,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    /// Tumble rate, radians a second, about `axis`.
    pub spin: f64,
    pub axis: [f64; 3],
    pub lifetime: f64,
    pub restitution: f64,
}

/// A casing at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CasingAt {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    /// Radians turned about the casing's axis since it left.
    pub angle: f64,
    /// 1 while fresh, to 0 over the last quarter of the lifetime.
    pub alpha: f64,
    pub bounces: u32,
}

/// `SplitMix64`: a small, fixed, portable generator.
#[derive(Clone, Copy, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        // The top 32 bits, exactly representable.
        let top = u32::try_from(self.next_u64() >> 32).unwrap_or(0);
        f64::from(top) / 4_294_967_296.0
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f64; 3]) -> [f64; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// The casing of shot number `shot`, leaving the port socket at `port`
/// (weapon frame, already placed by the weapon's pose) at `spawn` seconds.
#[must_use]
pub fn spawn(mech: &Mechanism, port: [f64; 3], shot: u32, spawn: f64) -> Casing {
    let e = &mech.ejection;
    let mut rng = Rng(u64::from(shot) ^ 0xC0FF_EE00_D15E_A5E5);
    let theta = e.spread_deg.to_radians() * rng.unit().sqrt();
    let phi = std::f64::consts::TAU * rng.unit();
    let d = e.direction;
    let helper = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = norm(cross(d, helper));
    let v = cross(d, u);
    let (st, ct) = theta.sin_cos();
    let (sp, cp) = phi.sin_cos();
    let dir = norm([
        d[0] * ct + (u[0] * cp + v[0] * sp) * st,
        d[1] * ct + (u[1] * cp + v[1] * sp) * st,
        d[2] * ct + (u[2] * cp + v[2] * sp) * st,
    ]);
    let speed = e.speed[0] + (e.speed[1] - e.speed[0]) * rng.unit();
    let spin = e.spin[0] + (e.spin[1] - e.spin[0]) * rng.unit();
    // The case lies along the bore and tumbles end over end.
    let axis = norm(cross([0.0, 0.0, 1.0], dir));
    Casing { spawn, pos: port, vel: [dir[0] * speed, dir[1] * speed, dir[2] * speed], spin, axis, lifetime: e.lifetime, restitution: e.restitution }
}

/// The casing at `now` seconds over a ground plane at height `ground`;
/// `None` before it spawns and after its lifetime.
#[must_use]
pub fn at(c: &Casing, ground: f64, now: f64) -> Option<CasingAt> {
    let age = now - c.spawn;
    if !(0.0..c.lifetime).contains(&age) {
        return None;
    }
    let mut s = CasingAt { pos: c.pos, vel: c.vel, angle: 0.0, alpha: 1.0, bounces: 0 };
    let mut spin = c.spin;
    let mut t = 0.0;
    while t < age {
        let dt = STEP.min(age - t);
        s.vel[1] -= GRAVITY * dt;
        for k in 0..3 {
            s.pos[k] += s.vel[k] * dt;
        }
        s.angle += spin * dt;
        if s.pos[1] < ground {
            s.pos[1] = ground;
            if s.vel[1] < -0.3 {
                s.vel[1] = -s.vel[1] * c.restitution;
                s.bounces += 1;
            } else {
                s.vel[1] = 0.0;
            }
            s.vel[0] *= 0.6;
            s.vel[2] *= 0.6;
            spin *= 0.5;
        }
        t += dt;
    }
    let fade_from = c.lifetime * 0.75;
    s.alpha = if age < fade_from { 1.0 } else { (1.0 - (age - fade_from) / (c.lifetime - fade_from)).max(0.0) };
    Some(s)
}

/// The transform that carries a casing modelled at `rest` (its centre) to
/// its place at `now`.
#[must_use]
pub fn transform(c: &Casing, s: &CasingAt, rest: [f64; 3]) -> Rigid {
    let half = s.angle * 0.5;
    let sn = half.sin();
    let rot = [c.axis[0] * sn, c.axis[1] * sn, c.axis[2] * sn, half.cos()];
    let r = Rigid { rot, trans: [0.0; 3] }.apply(rest);
    Rigid { rot, trans: [s.pos[0] - r[0], s.pos[1] - r[1], s.pos[2] - r[2]] }
}

/// The least distance from `point` to the casing's path over its first
/// `seconds`, sampled every step, and the time it happens.
#[must_use]
pub fn closest(c: &Casing, ground: f64, point: [f64; 3], seconds: f64) -> (f64, f64) {
    let mut best = (f64::MAX, 0.0);
    let mut t = 0.0;
    while t <= seconds.min(c.lifetime) {
        if let Some(s) = at(c, ground, c.spawn + t) {
            let d = ((s.pos[0] - point[0]).powi(2) + (s.pos[1] - point[1]).powi(2) + (s.pos[2] - point[2]).powi(2)).sqrt();
            if d < best.0 {
                best = (d, t);
            }
        }
        t += STEP;
    }
    best
}
