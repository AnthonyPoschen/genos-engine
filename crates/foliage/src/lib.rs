//! The same world-space wind and contact samples drive bones and strand guides.

pub mod assembly;
pub mod biome;
pub mod catalogue;
pub mod dynamic_wind;
pub mod grass;
pub mod procedural;
pub mod strand;
pub mod tree;

use genos_math::Vec3;
use genos_physics::{Body, Piece, Presence, Shape};
use genos_scene::EngineSettings;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    pub velocity: Vec3,
    /// Peak modulation as a fraction of the base speed.
    pub gust: f32,
    pub seed: u32,
}

impl Default for Wind {
    fn default() -> Self {
        Self::new(Vec3::ZERO, 0.0, 0)
    }
}

impl Wind {
    #[must_use]
    pub const fn new(velocity: Vec3, gust: f32, seed: u32) -> Self {
        Self {
            velocity,
            gust,
            seed,
        }
    }

    #[must_use]
    pub fn phase(&self) -> f32 {
        f32::from(u16::try_from(self.seed.wrapping_mul(2_654_435_769) >> 16).unwrap_or_default())
            * (std::f32::consts::TAU / 65536.0)
    }

    #[must_use]
    pub fn sample(&self, position: Vec3, time_s: f32) -> Vec3 {
        if self.gust == 0.0 || self.velocity == Vec3::ZERO {
            return self.velocity;
        }
        let phase = self.phase();
        let p = position - self.velocity * time_s;
        let broad = (p.dot(Vec3::new(0.41, 0.18, 0.32)) + phase).sin();
        let ripple = (p.dot(Vec3::new(-0.79, 0.53, 1.28)) + phase * 3.0).sin();
        self.velocity * (1.0 + self.gust * (0.7 * broad + 0.3 * ripple))
    }
}

impl EngineSettings for Wind {
    fn to_text(&self) -> String {
        let Vec3 { x, y, z } = self.velocity;
        format!(
            "x {x}\ny {y}\nz {z}\ngust {}\nseed {}\n",
            self.gust, self.seed
        )
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut wind = Self::default();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let (key, value) = line
                .trim()
                .split_once(' ')
                .ok_or("expected wind key and value")?;
            wind.set_key(key, value.trim())?;
        }
        Ok(wind)
    }

    fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        if key == "seed" {
            self.seed = value.parse().map_err(|_| "expected unsigned wind seed")?;
            return Ok(());
        }
        let (target, range) = match key {
            "x" => (&mut self.velocity.x, -100.0..=100.0),
            "y" => (&mut self.velocity.y, -100.0..=100.0),
            "z" => (&mut self.velocity.z, -100.0..=100.0),
            "gust" => (&mut self.gust, 0.0..=1.0),
            _ => return Err(format!("unknown wind key {key}")),
        };
        *target = value
            .parse::<f32>()
            .ok()
            .filter(|v| range.contains(v))
            .ok_or_else(|| format!("wind {key} must be in {range:?}"))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub center: Vec3,
    pub radius: f32,
    pub velocity: Vec3,
    pub mass: f32,
}

impl Contact {
    /// One bounding sphere per dynamic body. Pass smaller spheres for individual limbs.
    #[must_use]
    pub fn from_body(body: &Body) -> Option<Self> {
        if body.presence == Presence::Culled || body.inverse_mass <= 0.0 {
            return None;
        }
        let radius = match &body.shape {
            Shape::Sphere { radius } => *radius,
            Shape::Capsule {
                radius,
                half_height,
            } => radius + half_height,
            Shape::Box { half_extents } => half_extents.length(),
            Shape::Plane { .. } => return None,
            Shape::Mesh(mesh) => mesh
                .pieces
                .iter()
                .take(usize::from(mesh.count))
                .map(|piece| match piece {
                    Piece::Cuboid { center, half } => center.length() + half.length(),
                    Piece::Hull(hull) => hull
                        .verts
                        .iter()
                        .take(usize::from(hull.vert_count))
                        .map(|v| v.length())
                        .fold(0.0, f32::max),
                })
                .fold(0.0, f32::max),
        };
        Some(Self {
            center: body.position,
            radius,
            velocity: body.velocity,
            mass: body.inverse_mass.recip(),
        })
    }
}
