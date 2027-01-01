//! Rock beds use the same surveyed sites as other plants. Slope and burial
//! are baked once so rendering and collision resolve identical roots.
use super::{mix, terrain, Grass};
use genos_json::{float, object, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RockFormation {
    /// Extra separation in metres, above the interlocking pitch.
    pub gap: f32,
    /// Fraction of the rock above ground at its centre.
    pub exposure: f32,
    /// Strength of spatial correlation in the density field.
    pub clumping: f32,
    /// How strongly steep terrain fills in missing rocks.
    pub slope: f32,
    /// Typical scaled footprint in metres.
    pub diameter: f32,
}

impl RockFormation {
    /// # Errors
    /// Rejects missing or out-of-range settings.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let read = |key, min, max| terrain::number(value, key, min, max, None);
        Ok(Self {
            gap: read("gap", 0., 4.)?,
            exposure: read("exposure", 0.05, 1.)?,
            clumping: read("clumping", 0., 1.)?,
            slope: read("slope", 0., 1.)?,
            diameter: read("diameter", 0.5, 12.)?,
        })
    }

    #[must_use]
    pub fn json(self) -> Value {
        object([
            ("gap", float(self.gap.into())),
            ("exposure", float(self.exposure.into())),
            ("clumping", float(self.clumping.into())),
            ("slope", float(self.slope.into())),
            ("diameter", float(self.diameter.into())),
        ])
    }

    pub(super) fn pitch(self) -> f32 {
        0.64 * self.diameter + self.gap
    }

    /// A fractured outcrop shares a principal direction. Each fragment settles
    /// on its own ground sample so a cluster can straddle a steep ledge.
    pub(super) fn pieces(
        self,
        [x, z]: [f32; 2],
        key: u32,
        seed: u32,
    ) -> impl Iterator<Item = [f32; 6]> {
        let roll = move |channel| super::meadow::random(mix(key ^ channel));
        let yaw = roll(3) * std::f32::consts::TAU;
        let band = terrain::noise([x, z], self.diameter * 3.1, mix(seed ^ 0x2a));
        let size = (roll(5) + self.clumping * 0.36 * band).clamp(0., 1.);
        let exposure = move |v: f32| (self.exposure + (v - 0.5) * 0.16).clamp(0.05, 1.);
        let block = [x, z, yaw, roll(4), size, exposure(roll(11))];
        let split = roll(18) < self.clumping * 0.55 * size;
        let fragments = if split {
            1 + u32::from(roll(19) < 0.55)
        } else {
            0
        };
        std::iter::once(block).chain((0..fragments).map(move |i| {
            let draw = |channel| roll(20 + 8 * i + channel);
            let direction = yaw + (draw(0) - 0.5) * 0.8 + if i == 0 { 0. } else { 2.4 };
            let distance = self.diameter * (0.28 + 0.17 * draw(1));
            [
                x + direction.cos() * distance,
                z - direction.sin() * distance,
                yaw + (draw(2) - 0.5) * 0.62,
                draw(3),
                size * (0.24 + 0.5 * draw(4)),
                exposure(draw(5)),
            ]
        }))
    }

    pub(super) fn coverage(
        self,
        stroke: super::Stroke,
        [x, z]: [f32; 2],
        y: f32,
        ground: &mut impl FnMut(f32, f32, f32) -> Option<f32>,
    ) -> f32 {
        let base = genos_math::f32_from_f64(f64::from(stroke.density.min(100)) / 100.);
        if base == 0. || base >= 1. {
            return base;
        }
        let band = |scale, channel| {
            terrain::noise([x, z], self.diameter * scale, mix(stroke.seed ^ channel))
        };
        let noise = 0.8 * band(4.2, 61) + 0.45 * band(1.7, 62);
        let patch = (base + self.clumping * noise * 2. * base.min(1. - base)).clamp(0., 1.);
        if self.slope == 0. {
            return patch;
        }
        let d = self.diameter * 0.35;
        let dx = ground(x + d, z, 0.).unwrap_or(y) - y;
        let dz = ground(x, z + d, 0.).unwrap_or(y) - y;
        let steepness = (dx.hypot(dz) / (0.8 * d)).clamp(0., 1.);
        patch + (1. - patch) * steepness * steepness * self.slope
    }
}

impl Grass {
    #[must_use]
    pub fn zone_formation(&self, id: usize) -> Option<RockFormation> {
        self.formations.get(&id).copied()
    }
}
