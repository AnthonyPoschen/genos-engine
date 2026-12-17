//! Frame-thread paths for resident world sounds. Positions use the same local frame.

mod playback;
mod reflection;
mod water;
pub use water::{Medium, WATER_SPEED};

use genos_math::Vec3;

use crate::space::{pan_gains, segment_thickness, REFERENCE_DISTANCE};
use crate::{Barrier, Listener};
pub use playback::Propagation;

pub const MAX_SURFACES: usize = 32;
pub const MAX_ECHOES: usize = 4;
const MAX_PATHS: usize = 1 + MAX_ECHOES;
const POLES: usize = 4;

/// Keep the id stable when a box moves. Cutoffs are in Hz. Zero bypasses a pole.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub id: u32,
    pub barrier: Barrier,
    pub cutoff_hz: f32,
    /// Pressure multiplier at a bounce, from zero to one.
    pub reflection: f32,
    pub reflection_hz: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    pub surface: u32,
    /// Outward normals in order −X, +X, −Y, +Y, −Z, +Z.
    pub side: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Direct,
    Bounce(Face),
    Double(Face, Face),
    WaterSurface,
}

#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    pub route: Route,
    pub direction: Vec3,
    pub meters: f32,
    pub water_meters: f32,
    pub interface_crossings: f32,
    pub seconds: f32,
    pub gain: f32,
    pub crossings: u16,
    pub cutoffs_hz: [f32; POLES],
    pan: (f32, f32),
}

impl Arrival {
    #[must_use]
    pub fn frame(&self, rate: u32) -> usize {
        crate::mix::usize_from_f64((f64::from(self.seconds) * f64::from(rate)).round())
    }

    fn poles(&self, rate: u32) -> [f32; POLES + 1] {
        let pole = |hz: f32| {
            if hz == 0.0 {
                0.0
            } else {
                crate::poly::exp_f(
                    -std::f32::consts::TAU * hz.max(10.0)
                        / genos_math::f32_from_f64(f64::from(rate)),
                )
            }
        };
        let mut poles = [0.0; POLES + 1];
        poles[..POLES].copy_from_slice(&self.cutoffs_hz.map(pole));
        poles[POLES] = pole(950.0) * self.interface_crossings.min(1.0);
        poles
    }

    /// Steady pressure gain at one frequency before pan or bus gain.
    #[must_use]
    pub fn gain_at(&self, hz: f32, rate: u32) -> f32 {
        if rate == 0 || !hz.is_finite() {
            return 0.0;
        }
        let radians = std::f32::consts::TAU * hz / genos_math::f32_from_f64(f64::from(rate));
        let sine = crate::poly::sin_f(0.5 * radians);
        self.poles(rate)
            .into_iter()
            .fold(self.gain.abs(), |gain, p| {
                let a = 1.0 - p;
                gain * a / (a * a + 4.0 * p * sine * sine).sqrt()
            })
    }

    fn filter(&mut self, mut hz: f32) {
        if hz > 0.0 {
            for pole in &mut self.cutoffs_hz {
                if *pole == 0.0 || *pole > hz {
                    std::mem::swap(pole, &mut hz);
                    if hz == 0.0 {
                        break;
                    }
                }
            }
        }
    }
}

/// Immutable frame snapshot. The first path is always direct.
#[derive(Clone, Copy, Debug)]
pub struct Paths {
    arrivals: [Arrival; MAX_PATHS],
    count: usize,
    pub source_medium: Medium,
    pub listener_medium: Medium,
    pub omitted_echoes: usize,
    pub omitted_faces: usize,
}

impl Paths {
    #[must_use]
    pub fn arrivals(&self) -> &[Arrival] {
        &self.arrivals[..self.count]
    }

    fn echo(&mut self, mut arrival: Arrival) {
        if arrival.gain == 0.0 {
            return;
        }
        for slot in &mut self.arrivals[1..self.count] {
            if slot.gain.abs() < arrival.gain.abs() {
                std::mem::swap(slot, &mut arrival);
            }
        }
        if self.count == MAX_PATHS {
            self.omitted_echoes += 1;
        } else {
            self.arrivals[self.count] = arrival;
            self.count += 1;
        }
    }
}

pub struct AcousticScene<'a> {
    surfaces: &'a [Surface],
    water: Option<water::WaterFrame<'a>>,
}

impl<'a> AcousticScene<'a> {
    /// # Errors
    /// Supply at most 32 nearby solids with distinct ids and finite acoustic properties.
    pub fn new(surfaces: &'a [Surface]) -> Result<Self, &'static str> {
        if surfaces.len() > MAX_SURFACES {
            return Err("select at most 32 nearby acoustic surfaces");
        }
        for (index, surface) in surfaces.iter().enumerate() {
            if surfaces[..index].iter().any(|other| other.id == surface.id) {
                return Err("duplicate acoustic surface id");
            }
            let b = surface.barrier;
            if !finite(b.min)
                || !finite(b.max)
                || !(0.0..=1.0).contains(&surface.reflection)
                || [b.absorption, surface.cutoff_hz, surface.reflection_hz]
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0.0)
            {
                return Err("invalid acoustic surface");
            }
        }
        Ok(Self {
            surfaces,
            water: None,
        })
    }

    /// # Errors
    /// Rejects non-finite positions, directions and lengths.
    pub fn trace(&self, source: Vec3, listener: &Listener) -> Result<Paths, &'static str> {
        if !finite(source) || !finite(listener.position) || !finite(listener.facing) {
            return Err("invalid acoustic pose");
        }
        let direct = self.path(source, &[], listener, Route::Direct, 1.0);
        if !direct.meters.is_finite() {
            return Err("invalid acoustic distance");
        }
        let mut paths = Paths {
            arrivals: [direct; MAX_PATHS],
            count: 1,
            source_medium: self.medium_at(source),
            listener_medium: self.medium_at(listener.position),
            omitted_echoes: 0,
            omitted_faces: 0,
        };
        if let Some(echo) = self.surface_echo(source, listener) {
            paths.echo(echo);
        }
        self.reflections(source, listener, &mut paths);
        Ok(paths)
    }

    fn path(
        &self,
        source: Vec3,
        points: &[Vec3],
        listener: &Listener,
        route: Route,
        gain: f32,
    ) -> Arrival {
        let mut path = Arrival {
            route,
            gain,
            meters: 0.0,
            water_meters: 0.0,
            interface_crossings: 0.0,
            seconds: 0.0,
            direction: Vec3::ZERO,
            pan: (0.0, 0.0),
            crossings: 0,
            cutoffs_hz: [0.0; POLES],
        };
        let mut start = source;
        for end in points.iter().copied().chain([listener.position]) {
            path.meters += (end - start).length();
            if let Some(water) = self.water.filter(|_| route != Route::WaterSurface) {
                water.segment(&mut path, start, end);
            }
            for surface in self.surfaces {
                let b = surface.barrier;
                let thickness = segment_thickness(start, end, b.min, b.max);
                if thickness > 0.0 {
                    path.crossings += 1;
                    path.gain *= crate::poly::exp_f(-b.absorption * thickness);
                    path.filter(surface.cutoff_hz);
                }
            }
            start = end;
        }
        let last = points.last().copied().unwrap_or(source);
        path.direction = (last - listener.position).normalize();
        path.pan = pan_gains(last, listener.position, listener.facing);
        path.gain *= REFERENCE_DISTANCE / path.meters.max(REFERENCE_DISTANCE);
        path.through_water();
        path
    }
}

fn finite(v: Vec3) -> bool {
    v.length_squared().is_finite()
}
