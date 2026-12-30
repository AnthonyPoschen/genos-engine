//! World-space bursts and continuous sources. Units are metres and seconds.
mod gfx;
mod stream;
pub use stream::{EffectStats, GpuEffects};
pub(crate) use stream::{Stream, Frame};
mod wind;
mod streak;
pub use streak::Streak;
pub(crate) use streak::pack_streaks;

pub use crate::effect_draw::present;
pub use wind::{ForceField, Wind};

use genos_math::Vec3;
use std::f32::consts::TAU;

fn vec([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(x, y, z)
}
fn xyz(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub center: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
    pub opacity: f32,
    pub rotation: f32,
    pub seed: u32,
    pub density: f32,
    pub emission: f32,
}

/// GPU appearance. Smooth keeps the original soft density profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Smooth,
    /// Rolling, eroding smoke with internal relief.
    Billow,
    /// Irregular tumbling solid fragments.
    Shard,
}

/// Curves sample the start, midpoint and end of life. Spread gives the
/// maximum velocity deviation along each world axis. Gravity is positive down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    pub shape: Shape,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub spread: [f32; 3],
    pub spawn_radius: f32,
    pub gravity: f32,
    pub drag: f32,
    pub life: f32,
    pub radius: [f32; 3],
    pub opacity: [f32; 3],
    pub color: [f32; 3],
    pub end_color: Option<[f32; 3]>,
    pub density: f32,
    pub emission: f32,
    pub spin: f32,
    pub bounce: f32,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            shape: Shape::Smooth,
            origin: [0.; 3],
            velocity: [0.; 3],
            spread: [0.; 3],
            spawn_radius: 0.,
            gravity: 0.,
            drag: 0.,
            life: 1.,
            radius: [0.1; 3],
            opacity: [1., 1., 0.],
            color: [1.; 3],
            end_color: None,
            density: 0.,
            emission: 0.,
            spin: 0.,
            bounce: 0.,
        }
    }
}

#[derive(Clone, Debug)]
struct Live {
    emitter: Emitter,
    position: Vec3,
    velocity: Vec3,
    age: f64,
    rotation: f32,
    seed: u32,
}

fn random(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    f32::from(u16::try_from(*seed >> 16).unwrap_or_default()) / 65536.
}

impl Live {
    fn new(emitter: Emitter, rng: &mut u32) -> Self {
        let (sin, cos) = (random(rng) * TAU).sin_cos();
        let radius = random(rng).sqrt() * emitter.spawn_radius;
        let jitter = emitter.spread.map(|s| s * (2. * random(rng) - 1.));
        Self {
            emitter,
            position: vec(emitter.origin) + Vec3::new(cos, 0., sin) * radius,
            velocity: vec(emitter.velocity) + vec(jitter),
            age: 0.,
            rotation: random(rng) * TAU,
            seed: *rng,
        }
    }

    fn particle(&self) -> Particle {
        let e = self.emitter;
        let age = genos_math::f32_from_f64(self.age);
        let t = age / e.life;
        let curve = |[a, b, c]: [f32; 3]| {
            if t < 0.5 {
                a + (b - a) * 2. * t
            } else {
                b + (c - b) * (2. * t - 1.)
            }
        };
        let start = vec(e.color);
        let end = vec(e.end_color.unwrap_or(e.color));
        Particle {
            center: xyz(self.position),
            radius: curve(e.radius),
            color: xyz(start + (end - start) * t),
            opacity: curve(e.opacity),
            rotation: self.rotation + age * e.spin,
            density: e.density,
            emission: e.emission,
            seed: self.seed,
        }
    }

    fn integrate(
        &mut self,
        dt: f32,
        air: Vec3,
        accel: Vec3,
        ground: &impl Fn([f32; 3]) -> Option<f32>,
    ) {
        let e = self.emitter;
        let acceleration = accel - Vec3::Y * e.gravity;
        let old = self.velocity;
        if e.drag > 0. {
            let response = -(-e.drag * dt).exp_m1();
            self.velocity += (air - old) * response + acceleration * (response / e.drag);
        } else {
            self.velocity += acceleration * dt;
        }
        self.position += (old + self.velocity) * (dt * 0.5);
        if let Some(height) = ground(xyz(self.position)) {
            if self.position.y < height {
                self.position.y = height;
                if self.velocity.y < 0. {
                    self.velocity.y *= -e.bounce;
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceId(u64);

#[derive(Clone, Debug)]
struct Source {
    id: SourceId,
    emitter: Emitter,
    rate: f32,
    carry: f64,
    seed: u32,
}

#[derive(Clone, Debug)]
pub struct Effects {
    pub wind: Wind,
    pub fields: Vec<ForceField>,
    capacity: usize,
    time: f32,
    live: Vec<Live>,
    sources: Vec<Source>,
    next_id: u64,
    dropped: u64,
}

impl Default for Effects {
    fn default() -> Self {
        Self::new(4096)
    }
}

impl Effects {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            wind: Wind::default(),
            fields: Vec::new(),
            capacity,
            time: 0.,
            live: Vec::new(),
            sources: Vec::new(),
            next_id: 0,
            dropped: 0,
        }
    }

    pub fn set_time(&mut self, time_s: f32) {
        self.time = time_s;
    }

    pub fn burst(&mut self, emitter: Emitter, count: usize, mut seed: u32) {
        let accepted = count.min(self.capacity - self.live.len());
        self.live
            .extend((0..accepted).map(|_| Live::new(emitter, &mut seed)));
        self.dropped = self
            .dropped
            .saturating_add(u64::try_from(count - accepted).unwrap_or(u64::MAX));
    }

    pub fn start(&mut self, emitter: Emitter, rate: f32, seed: u32) -> SourceId {
        let id = SourceId(self.next_id);
        self.next_id += 1;
        self.sources.push(Source {
            id,
            emitter,
            rate,
            carry: 0.,
            seed,
        });
        id
    }

    pub fn emitter_mut(&mut self, id: SourceId) -> Option<&mut Emitter> {
        self.sources
            .iter_mut()
            .find(|s| s.id == id)
            .map(|s| &mut s.emitter)
    }

    pub fn stop(&mut self, id: SourceId) {
        self.sources.retain(|s| s.id != id);
    }

    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    #[must_use]
    pub fn particles(&self) -> Vec<Particle> {
        self.live.iter().map(Live::particle).collect()
    }

    pub fn step(&mut self, dt: f32, ground: impl Fn([f32; 3]) -> Option<f32>) {
        let wind = self.wind;
        self.advance(dt, ground, |p, t| wind.sample(p, t));
    }

    pub fn step_with_wind(
        &mut self,
        dt: f32,
        ground: impl Fn([f32; 3]) -> Option<f32>,
        wind: impl Fn([f32; 3]) -> [f32; 3],
    ) {
        self.advance(dt, ground, |p, _| wind(p));
    }

    fn advance(
        &mut self,
        dt: f32,
        ground: impl Fn([f32; 3]) -> Option<f32>,
        wind: impl Fn([f32; 3], f32) -> [f32; 3],
    ) {
        let max_step = f64::from(1.0_f32 / 60.);
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        let mut dt = f64::from(dt.min(10.));
        while dt > 0. {
            if self.live.is_empty() && self.sources.is_empty() {
                self.time += genos_math::f32_from_f64(dt);
                return;
            }
            let h = dt.min(max_step);
            self.live.retain_mut(|p| {
                p.age += h;
                if p.age >= f64::from(p.emitter.life) {
                    return false;
                }
                let mut accel = Vec3::ZERO;
                for field in &self.fields {
                    accel += field.acceleration(p.position);
                }
                let air = vec(wind(xyz(p.position), self.time));
                p.integrate(genos_math::f32_from_f64(h), air, accel, &ground);
                true
            });
            for source in &mut self.sources {
                if !source.rate.is_finite() || source.rate <= 0. {
                    continue;
                }
                source.carry += f64::from(source.rate) * h;
                while source.carry >= 1. && self.live.len() < self.capacity {
                    self.live.push(Live::new(source.emitter, &mut source.seed));
                    source.carry -= 1.;
                }
                if source.carry >= 1. {
                    self.dropped = self.dropped.saturating_add(whole_count(source.carry));
                    source.carry = source.carry.fract();
                }
            }
            self.time += genos_math::f32_from_f64(h);
            dt -= h;
        }
    }
}

fn whole_count(count: f64) -> u64 {
    let bits = count.to_bits();
    let exponent = i32::from(u16::try_from(bits >> 52).unwrap_or(0)) - 1023;
    let significand = (1_u64 << 52) | (bits & ((1_u64 << 52) - 1));
    match exponent {
        ..0 => 0,
        0..=52 => significand >> (52 - exponent),
        53..=63 => significand << (exponent - 52),
        _ => u64::MAX,
    }
}
