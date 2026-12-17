use super::{river::Wave, Water, WidePos};
use genos_math::{f32_from_f64, Vec3};
use std::{collections::BTreeMap, sync::Arc};

const INTERVAL: f32 = 0.125;
const LIFETIME: f32 = 8.;
const CAPACITY: usize = 512;
const SPREAD: f32 = 2.35;

#[derive(Debug, Clone, PartialEq)]
struct Packet {
    origin: WidePos,
    region: usize,
    born: f32,
    axis: Vec3,
    drift: Vec3,
    beam: f32,
    strength: f32,
}

type Cell = (u64, u64);
fn cell(x: f64, z: f64) -> Cell {
    ((x / 12.).floor().to_bits(), (z / 12.).floor().to_bits())
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Trail {
    packets: Vec<Packet>,
    indexed: f32,
    cells: BTreeMap<Cell, Vec<usize>>,
}

impl Water {
    #[must_use]
    pub fn wake_count(&self) -> usize {
        self.trail.as_ref().map_or(0, |trail| trail.packets.len())
    }

    /// Copy only the dynamic surface, retaining the target scene's appearance.
    pub fn sync_wakes(&mut self, source: &Self) {
        if self.same_columns(source) {
            self.trail.clone_from(&source.trail);
        }
    }

    /// Advance a displayed trail after the last simulated body has left.
    pub fn age_wakes(&mut self, seconds: f32) {
        if self
            .trail
            .as_ref()
            .is_some_and(|t| seconds - t.indexed >= INTERVAL)
        {
            self.refresh(seconds, std::iter::empty());
        }
    }

    pub(crate) fn record_wakes(
        &mut self,
        time: f64,
        dt: f32,
        hulls: impl Iterator<Item = (WidePos, Vec3, Vec3)>,
    ) {
        let interval = f64::from(INTERVAL);
        if self.has_river_motion()
            && (time / interval).floor() > ((time - f64::from(dt)) / interval).floor()
        {
            self.refresh(f32_from_f64(time), hulls);
        }
    }

    fn refresh(&mut self, time: f32, hulls: impl Iterator<Item = (WidePos, Vec3, Vec3)>) {
        let mut trail = self
            .trail
            .take()
            .map_or_else(Trail::default, Arc::unwrap_or_clone);
        trail
            .packets
            .retain(|p| (0.0..LIFETIME).contains(&(time - p.born)));
        for (point, velocity, half) in hulls {
            let Some(hit) = self.sample(point, time) else {
                continue;
            };
            if self.river_motion(hit.region).is_none() {
                continue;
            }
            let relative = velocity - hit.velocity;
            let speed = relative.x.hypot(relative.z);
            if !(1.5..=100.).contains(&speed) || hit.velocity.length() > 25. {
                continue;
            }
            let axis = Vec3::new(relative.x, 0., relative.z) / speed;
            let stern = half.x.max(half.z).min(6.);
            let beam = half.x.min(half.z).clamp(0.15, 2.);
            let origin = WidePos::new(
                point.x - f64::from(stern * axis.x),
                point.y,
                point.z - f64::from(stern * axis.z),
            );
            let strength = ((speed - 1.5) / 6.5).min(1.) * beam.min(1.) * speed.min(10.) * INTERVAL;
            trail.packets.push(Packet {
                origin,
                region: hit.region,
                born: time,
                axis,
                drift: hit.velocity,
                beam,
                strength,
            });
        }
        if trail.packets.is_empty() {
            return;
        }
        if trail.packets.len() > CAPACITY {
            trail.packets.drain(..trail.packets.len() - CAPACITY);
        }
        trail.index(time);
        self.trail = Some(Arc::new(trail));
    }
}

impl Trail {
    fn index(&mut self, time: f32) {
        self.indexed = time;
        self.cells.clear();
        for (id, p) in self.packets.iter().enumerate() {
            let age = time - p.born;
            let x = p.origin.x + f64::from(p.drift.x * age);
            let z = p.origin.z + f64::from(p.drift.z * age);
            let reach = f64::from(p.beam + SPREAD * age);
            // Each lobe fits within one neighbouring cell until the next emission.
            for sign in [-1., 1.] {
                let cx = x + sign * reach * f64::from(p.axis.z);
                let cz = z - sign * reach * f64::from(p.axis.x);
                for dx in [-12., 0., 12.] {
                    for dz in [-12., 0., 12.] {
                        let ids = self.cells.entry(cell(cx + dx, cz + dz)).or_default();
                        if ids.last() != Some(&id) {
                            ids.push(id);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn sample(&self, wave: &mut Wave, region: usize, point: WidePos, time: f32) {
        if (0.0..=0.16).contains(&(time - self.indexed)) {
            if let Some(ids) = self.cells.get(&cell(point.x, point.z)) {
                for &id in ids {
                    self.packets[id].add(wave, region, point, time);
                }
            }
        } else if time - self.indexed < LIFETIME {
            for p in &self.packets {
                p.add(wave, region, point, time);
            }
        }
    }
}

impl Packet {
    fn add(&self, wave: &mut Wave, region: usize, point: WidePos, time: f32) {
        let age = time - self.born;
        if self.region != region || !(0.0..LIFETIME).contains(&age) {
            return;
        }
        let dx = f32_from_f64(point.x - self.origin.x) - self.drift.x * age;
        let dz = f32_from_f64(point.z - self.origin.z) - self.drift.z * age;
        let along = dx * self.axis.x + dz * self.axis.z;
        let length = 2.1 + 0.12 * age;
        if along.abs() >= length {
            return;
        }
        let transverse = dz * self.axis.x - dx * self.axis.z;
        let radius = transverse.abs();
        let u = radius - self.beam - SPREAD * age;
        let width = 2.1 + 0.46 * age;
        let along_window = 1. - (along / length).powi(2);
        let weight = self.strength * along_window.powi(2) / length;
        let foam = weight * (1. - age / 4.).max(0.).powi(2);
        wave.foam += foam * (1. - radius / (self.beam + age * 0.38)).max(0.) * 1.6;
        if u.abs() >= width {
            return;
        }
        let window = 1. - (u / width).powi(2);
        let (sin, cos) = (1.62 * u - 0.55 * age).sin_cos();
        let fade = (1. - age / LIFETIME).powi(2) * (age * 6.).min(1.);
        let gain = 0.205 * fade * weight;
        let shape = window * window * cos;
        let slope =
            gain * (-1.62 * sin * window * window - 4. * u * window * cos / (width * width));
        let side = Vec3::new(-self.axis.z, 0., self.axis.x) * transverse.signum();
        wave.height += gain * shape;
        wave.gradient += side * slope
            - self.axis
                * (4. * along * along_window * self.strength * 0.205 * fade * shape
                    / length.powi(3));
        wave.vertical += -SPREAD * slope + 0.55 * gain * window * window * sin;
        wave.foam += foam * shape.max(0.) * 1.2;
    }
}
