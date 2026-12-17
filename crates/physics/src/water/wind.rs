//! A small directional approximation of a fetch-limited wind sea.
//! The equations, approximations and limits are in docs/systems/water.md.

use super::GerstnerWave;
use std::f32::consts::{PI, TAU};

/// Wind blowing over open water. Generate the waves once when placing the ocean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindSea {
    /// Wind speed in m/s at 10 m above the water.
    pub speed: f32,
    /// Direction of travel in degrees, from +X towards +Z.
    pub heading_degrees: f32,
    /// Distance in metres over which the wind blows across water.
    pub fetch: f32,
}

// Frequency relative to the peak, bin width, direction relative to the wind.
// Spread short waves farther across the wind than the dominant swell.
const BANDS: [(f32, f32, f32); 6] = [
    (0.79, 0.16, -24.0),
    (0.92, 0.11, 15.0),
    (1.00, 0.10, 0.0),
    (1.13, 0.20, -12.0),
    (1.41, 0.39, 31.0),
    (1.91, 0.60, -43.0),
];
const G: f32 = -crate::GRAVITY.y;

impl WindSea {
    /// Build at most six Gerstner components for [`super::Water::add_ocean`].
    /// Calm conditions return an empty list.
    ///
    /// # Errors
    /// Rejects invalid depth, speed outside 0–40 m/s, heading outside
    /// 0–360 degrees and fetch outside 1–1,000,000 metres.
    pub fn waves(self, depth: f32) -> Result<Vec<GerstnerWave>, String> {
        super::validate_level(0.0, depth)?;
        if !(0.0..=40.0).contains(&self.speed)
            || !(0.0..=360.0).contains(&self.heading_degrees)
            || !(1.0..=1_000_000.0).contains(&self.fetch)
        {
            return Err("ocean wind needs 0–40 m/s, 0–360 degrees and 1–1000000 m fetch".into());
        }
        if self.speed == 0.0 {
            return Ok(Vec::new());
        }

        // JONSWAP peak frequency and variance, bounded by a fully developed sea.
        let peak = (22.0 * (G * G / (self.speed * self.fetch)).cbrt()).max(G / (1.17 * self.speed));
        let scale = self.speed.powi(2) / G;
        let variance = (1.67e-7 * scale * self.fetch).min((0.055 * scale).powi(2));
        let weights = BANDS.map(|(ratio, width, _)| {
            let sigma = if ratio <= 1.0 { 0.07 } else { 0.09 };
            let enhancement = (-0.5 * ((ratio - 1.0) / sigma).powi(2)).exp();
            width * (-1.25 / ratio.powi(4)).exp() * 3.3_f32.powf(enhancement) / ratio.powi(5)
        });
        let total = weights.iter().sum::<f32>();
        let mut waves = Vec::with_capacity(BANDS.len());
        let mut excursion = 0.0;
        let mut compression = 0.0;
        for ((ratio, _, angle), weight) in BANDS.into_iter().zip(weights) {
            let omega = peak * ratio;
            let Some(k) = wave_number(omega, depth) else {
                continue;
            };
            let (z, x) = (self.heading_degrees % 360.0 + angle)
                .to_radians()
                .sin_cos();
            let wave = GerstnerWave {
                direction: [x, z],
                amplitude: (2.0 * variance * weight / total).sqrt(),
                wavelength: TAU / k,
                speed: omega / k,
                steepness: 0.55,
            };
            excursion += wave.amplitude;
            compression += k * wave.amplitude * wave.steepness;
            waves.push(wave);
        }
        // Keep even coincident crests inside the shore cap and away from a fold.
        let divisor = (2.0 * excursion / (super::optics::SHORE_CAP * depth))
            .max(compression / 0.65)
            .max(1.0);
        for wave in &mut waves {
            wave.amplitude /= divisor;
        }
        Ok(waves)
    }
}

// Solve omega² = g k tanh(k h) at load time. Drop wavelengths shorter than
// four cells on the finest 0.5 m grid, without redistributing their energy.
fn wave_number(omega: f32, depth: f32) -> Option<f32> {
    let target = omega * omega / G;
    let mut lo = 0.0;
    let mut hi = PI;
    if target > hi * (hi * depth).tanh() {
        return None;
    }
    for _ in 0..28 {
        let mid = f32::midpoint(lo, hi);
        if mid * (mid * depth).tanh() < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(hi)
}
