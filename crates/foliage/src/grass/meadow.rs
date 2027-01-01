//! The same seeded planting pattern supplies the brush preview and terrain.
//! Habitat varies across patch boundaries, independently of camera residency.
use super::{mix, Root, Stroke};
use genos_math::{floor_i32, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    Fescue,
    Ryegrass,
    WildOat,
}

// A slice of terrain_noise in gbuffer.frag. Use the same lattice for the
// colour of the distant meadow so a dry stand stays dry during the approach.
pub(super) fn noise(x: f32, z: f32) -> f32 {
    let cell = |v: f32| floor_i32(v.into()).cast_unsigned();
    let stride = 0x9e37_79b9;
    let key = cell(x).wrapping_add(cell(z).wrapping_mul(stride));
    let fade = |v: f32| {
        let t = v - v.floor();
        t * t * (3. - 2. * t)
    };
    let row = |k: u32| {
        let a = random(k);
        a + (random(k.wrapping_add(1)) - a) * fade(x)
    };
    let a = row(key);
    (a + (row(key.wrapping_add(stride)) - a) * fade(z)) * 2. - 1.
}

pub(super) fn random(key: u32) -> f32 {
    f32::from_bits(1.0_f32.to_bits() | (mix(key) >> 9)) - 1.
}

/// Moisture bands several metres wide, broken up by small competing clumps.
#[must_use]
fn habitat(p: Vec3) -> f32 {
    let band = |f| noise(p.x * f, p.z * f);
    0.57 * band(0.0625) + 0.68 * band(0.375) + 0.71 * band(1.75)
}

/// The species of one plant and the underlying dryness of its stand.
#[must_use]
pub fn stand(p: Vec3) -> (Species, f32) {
    let local = random(mix(p.x.to_bits()) ^ p.z.to_bits());
    let dryness = habitat(p);
    let dry = dryness + (local - 0.5) * 0.58;
    let species = if dry < -0.21 {
        Species::Fescue
    } else if dry < 0.34 {
        Species::Ryegrass
    } else {
        Species::WildOat
    };
    (species, dryness)
}

/// Number of stems the vertex shader grows per landscape anchor.
/// A near root already contains the full blade.
#[must_use]
pub fn stems(spacing: u16) -> u16 {
    match spacing {
        4 => 14,
        8 => 24,
        16 => 36,
        32 => 64,
        64 => 92,
        128 | 256 => 104,
        512 => 80,
        _ => 1,
    }
}

impl Stroke {
    /// Place small bunches of blades around a common crown. Leave some
    /// solitary blades in the gaps. Reflect at the square edge to avoid
    /// pinning roots in rows along it. Larger grids already draw a whole
    /// bunch per candidate and must sample the full square.
    pub(super) fn candidates(
        self,
        origin: [f32; 2],
        size: f32,
        count: u32,
    ) -> impl Iterator<Item = Root> {
        self.selected_candidates(origin, size, count, |_, _| true)
    }

    // Reject unsuitable mesh rolls before sampling the habitat and plant height.
    pub(super) fn selected_candidates(
        self,
        [x, z]: [f32; 2],
        size: f32,
        count: u32,
        mut accept: impl FnMut(f32, f32) -> bool,
    ) -> impl Iterator<Item = Root> {
        let mut state = mix(self.seed ^ mix(x.to_bits())).wrapping_add(mix(z.to_bits()));
        let mut crown = [0.; 2];
        let mut radius = 0.;
        (0..count).filter_map(move |i| {
            let [mut u, mut v, scale, mut dx, mut dz] = std::array::from_fn(|_| {
                state = state.wrapping_add(0x9e37_79b9);
                random(state)
            });
            dx -= 0.5;
            dz -= 0.5;
            if size <= 1. {
                if i % 9 == 0 {
                    crown = [u, v];
                    radius = 0.07 + scale * 0.21;
                } else if i % 9 < 7 {
                    let reflect = |t: f32| 1. - (1. - t.abs()).abs();
                    dx = 0.75 * (u - 0.5) + dx * 0.25;
                    dz = 0.75 * (v - 0.5) + dz * 0.25;
                    u = reflect(crown[0] + radius * dx);
                    v = reflect(crown[1] + radius * dz);
                }
            }
            let px = (x + u * size).min((x + size).next_down());
            let pz = (z + v * size).min((z + size).next_down());
            if !accept(px, pz) {
                return None;
            }
            let position = Vec3::new(px, 0., pz);
            let (growth, spread) = match stand(position).0 {
                Species::Fescue => (scale * scale, 0.95),
                Species::Ryegrass => (scale, 0.7),
                Species::WildOat => (1. - (1. - scale).powi(2), 0.38),
            };
            let [min, max] = self.length;
            Some(Root {
                position,
                direction: Vec3::new(dx * spread, 1., dz * spread),
                length: min + growth * (max - min),
                width: self.width,
                uv: [(px - x) / size, (pz - z) / size],
            })
        })
    }
}
