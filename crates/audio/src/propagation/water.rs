use genos_math::f32_from_f64;
use genos_physics::{
    water::{Water, WaterSample},
    WidePos, World,
};

use super::{AcousticScene, Arrival, Listener, Route, Vec3};

pub const WATER_SPEED: f32 = 1480.0;
const BLEND_METERS: f32 = 0.12;
const INTERFACE_GAIN: f32 = 0.034;
const SLICES: u16 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Air,
    Water,
}

#[derive(Clone, Copy)]
pub(super) struct WaterFrame<'a> {
    water: &'a Water,
    origin: WidePos,
    seconds: f32,
}

impl<'a> AcousticScene<'a> {
    /// Use local positions and the same water clock as buoyancy.
    #[must_use]
    pub fn with_world(self, world: &'a World) -> Self {
        self.with_water(
            &world.water,
            world.origin,
            f32_from_f64(world.water_seconds),
        )
    }

    /// For a scene without a physics step, supply its origin and wave time.
    #[must_use]
    pub fn with_water(mut self, water: &'a Water, origin: WidePos, seconds: f32) -> Self {
        self.water = (!water.is_empty()).then_some(WaterFrame {
            water,
            origin,
            seconds,
        });
        self
    }

    /// The same column is available to callers that generate contact sounds.
    #[must_use]
    pub fn water_sample(&self, point: Vec3) -> Option<WaterSample> {
        self.water?.sample(point)
    }

    #[must_use]
    pub fn medium_at(&self, point: Vec3) -> Medium {
        if self.water_sample(point).is_some_and(wet) {
            Medium::Water
        } else {
            Medium::Air
        }
    }

    pub(super) fn surface_echo(&self, source: Vec3, listener: &Listener) -> Option<Arrival> {
        let emitter = self.water_sample(source)?;
        let receiver = self.water_sample(listener.position)?;
        if emitter.region != receiver.region
            || wet(emitter) != wet(receiver)
            || emitter.immersion > emitter.depth
            || receiver.immersion > receiver.depth
        {
            return None;
        }
        let fade = (emitter.immersion.abs().min(receiver.immersion.abs()) / BLEND_METERS).min(1.0);
        if fade == 0.0 {
            return None;
        }
        let fraction =
            emitter.immersion.abs() / (emitter.immersion.abs() + receiver.immersion.abs());
        let mut point = source + (listener.position - source) * fraction;
        for _ in 0..2 {
            let hit = self.water_sample(point)?;
            if hit.region != emitter.region {
                return None;
            }
            point.y += hit.immersion;
            let normal = hit.normal;
            let source_height = (source - point).dot(normal);
            let listener_height = (listener.position - point).dot(normal);
            if source_height * listener_height <= 0.0 {
                return None;
            }
            let image = source - normal * (2.0 * source_height);
            point = image
                + (listener.position - image) * (source_height / (source_height + listener_height));
        }
        let hit = self.water_sample(point)?;
        if hit.region != emitter.region {
            return None;
        }
        point.y += hit.immersion;
        for end in [source, listener.position] {
            for i in 1..SLICES {
                let position = point + (end - point) * (f32::from(i) / f32::from(SLICES));
                if self.water_sample(position).is_some_and(wet) != wet(emitter) {
                    return None;
                }
            }
        }
        let mut path = self.path(source, &[point], listener, Route::WaterSurface, 0.94 * fade);
        if wet(emitter) {
            path.gain = -path.gain;
            path.water_meters = path.meters;
            path.seconds = path.meters / WATER_SPEED;
        }
        path.filter(6500.0);
        Some(path)
    }
}

fn wet(hit: WaterSample) -> bool {
    hit.immersion > 0.0 && hit.immersion <= hit.depth
}

fn blend(hit: Option<WaterSample>) -> f32 {
    hit.filter(|s| s.immersion <= s.depth).map_or(0.0, |s| {
        let x = (0.5 + 0.5 * s.immersion / BLEND_METERS).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    })
}

impl WaterFrame<'_> {
    fn sample(self, point: Vec3) -> Option<WaterSample> {
        self.water.sample(
            WidePos::new(
                self.origin.x + f64::from(point.x),
                self.origin.y + f64::from(point.y),
                self.origin.z + f64::from(point.z),
            ),
            self.seconds,
        )
    }

    pub(super) fn segment(self, path: &mut Arrival, start: Vec3, end: Vec3) {
        let delta = end - start;
        let meters = delta.length() / f32::from(SLICES);
        let first = self.sample(start);
        let mut a = first;
        let mut transitions = 0_u16;
        let mut prev = start;
        for i in 1..=SLICES {
            let p = if i == SLICES {
                end
            } else {
                start + delta * (f32::from(i) / f32::from(SLICES))
            };
            let b = self.sample(p);
            let fraction = match (a, b) {
                (Some(left), Some(right)) if left.region == right.region => {
                    wet_fraction(left, right)
                }
                _ if a.is_some_and(wet) != b.is_some_and(wet) => {
                    self.bank_fraction(prev, p, a.is_some_and(wet))
                }
                _ => f32::from(u8::from(a.is_some_and(wet))),
            };
            path.water_meters += meters * fraction;
            if a.is_some_and(wet) != b.is_some_and(wet) {
                transitions += 1;
            } else if fraction > 0.0 && !a.is_some_and(wet) {
                transitions += 2;
            }
            a = b;
            prev = p;
        }
        path.interface_crossings += if transitions == 0 {
            (blend(first) - blend(a)).abs()
        } else {
            let proximity = |hit: Option<WaterSample>| {
                (blend(hit) - f32::from(u8::from(hit.is_some_and(wet)))).abs()
            };
            f32::from(transitions) - proximity(first) - proximity(a)
        };
    }

    fn bank_fraction(self, start: Vec3, end: Vec3, from_water: bool) -> f32 {
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..8 {
            let t = lo.midpoint(hi);
            if self.sample(start + (end - start) * t).is_some_and(wet) == from_water {
                lo = t;
            } else {
                hi = t;
            }
        }
        let t = lo.midpoint(hi);
        if from_water {
            t
        } else {
            1.0 - t
        }
    }
}

fn wet_fraction(a: WaterSample, b: WaterSample) -> f32 {
    if a.immersion <= 0.0 && b.immersion <= 0.0 {
        return 0.0;
    }
    let mut enter = 0.0_f32;
    let mut exit = 1.0_f32;
    for (left, right) in [
        (a.immersion, b.immersion),
        (a.depth - a.immersion, b.depth - b.immersion),
    ] {
        if left < 0.0 && right < 0.0 {
            return 0.0;
        }
        if left < 0.0 {
            enter = enter.max(left / (left - right));
        } else if right < 0.0 {
            exit = exit.min(left / (left - right));
        }
    }
    (exit - enter).max(0.0)
}

impl Arrival {
    pub(super) fn through_water(&mut self) {
        self.water_meters = self.water_meters.min(self.meters);
        self.seconds = (self.meters - self.water_meters) / crate::SPEED_OF_SOUND
            + self.water_meters / WATER_SPEED;
        let mut crossings = self.interface_crossings;
        while crossings >= 1.0 {
            self.gain *= INTERFACE_GAIN;
            crossings -= 1.0;
        }
        self.gain *= 1.0 - crossings * (1.0 - INTERFACE_GAIN);
    }
}
