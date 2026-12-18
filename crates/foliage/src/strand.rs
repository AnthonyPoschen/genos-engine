//! Fixed roots share four spring guides. A step never visits individual strands.

use crate::{Contact, Wind};
use genos_math::Vec3;
use std::sync::Arc;

/// Position in the bind pose, rest direction and dimensions in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Root {
    pub position: Vec3,
    pub direction: Vec3,
    pub length: f32,
    pub width: f32,
    /// Bilinear coordinates in the guide patch, from (0, 0) to (1, 1).
    pub uv: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
struct Guide {
    offset: Vec3,
    velocity: Vec3,
}

/// A local ground plane for a fan of render-only stems at one anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    pub radius: f32,
    /// Change in elevation per metre along world X and Z.
    pub slope: [f32; 2],
}

#[derive(Clone, Debug)]
pub struct Batch {
    pub(crate) footprints: Arc<[Footprint]>,
    roots: Arc<[Root]>,
    pub(crate) spacing: u16,
    corners: [Vec3; 4],
    direction: Vec3,
    length: f32,
    support: f32,
    guides: [Guide; 4],
    translation: Vec3,
    travel: Vec3,
}

impl Batch {
    /// Corners follow UV order 00, 10, 01, 11. The direction and length define
    /// the rest segment for wind and contact at each corner.
    ///
    /// # Errors
    /// Rejects empty batches, invalid geometry or UVs outside the patch.
    pub fn new(
        corners: [Vec3; 4],
        direction: Vec3,
        length: f32,
        mut roots: Vec<Root>,
    ) -> Result<Self, String> {
        if !corners.into_iter().all(finite) || !positive(length) || roots.is_empty() {
            return Err("strand batch needs finite corners, positive length and roots".into());
        }
        let direction = unit(direction)?;
        for root in &mut roots {
            if !finite(root.position)
                || !positive(root.length)
                || !positive(root.width)
                || !root.uv.iter().all(|v| (0.0..=1.0).contains(v))
            {
                return Err("invalid strand position, length, width or UV".into());
            }
            root.direction = unit(root.direction)?;
        }
        let diagonal = |v| transverse(v, direction).length();
        let support =
            0.5 * diagonal(corners[3] - corners[0]).max(diagonal(corners[2] - corners[1]));
        Ok(Self {
            roots: roots.into(),
            footprints: Arc::default(),
            spacing: 0,
            corners,
            direction,
            length,
            support,
            guides: [Guide {
                offset: Vec3::ZERO,
                velocity: Vec3::ZERO,
            }; 4],
            translation: Vec3::ZERO,
            travel: Vec3::ZERO,
        })
    }

    #[must_use]
    pub fn footprints(&self) -> &[Footprint] {
        &self.footprints
    }

    #[must_use]
    pub fn roots(&self) -> &[Root] {
        &self.roots
    }

    /// Width in metres of a camera-selected patch. Zero for a standalone patch.
    #[must_use]
    pub fn spacing(&self) -> u16 {
        self.spacing
    }

    /// The two nearest resolutions follow physics. Coarser clumps have no palette.
    #[must_use]
    pub fn simulated(&self) -> bool {
        self.spacing <= 4
    }

    /// Unchanged bind data keeps the same allocation across edits and terrain reloads.
    #[must_use]
    pub fn shared_roots(&self) -> &Arc<[Root]> {
        &self.roots
    }

    #[must_use]
    pub fn corners(&self) -> [Vec3; 4] {
        self.corners.map(|corner| corner + self.translation)
    }

    /// World-space bends as fractions of strand length, in corner order.
    #[must_use]
    pub fn offsets(&self) -> [Vec3; 4] {
        self.guides.map(|guide| guide.offset)
    }

    /// Add this displacement to each bind position at draw time.
    #[must_use]
    pub fn translation(&self) -> Vec3 {
        self.translation
    }

    /// Move the patch. The next step uses its travel to compute relative air speed.
    pub fn translate(&mut self, delta: Vec3) {
        if finite(delta) {
            self.translation += delta;
            self.travel += delta;
        }
    }

    pub(crate) fn resume(&mut self, previous: &Self) {
        self.guides = previous.guides;
        if self.roots == previous.roots && self.footprints == previous.footprints {
            self.footprints.clone_from(&previous.footprints);
            self.roots.clone_from(&previous.roots);
        }
    }

    /// Advance the critically damped springs with a constant target over this step.
    pub fn step(&mut self, dt_s: f32, time_s: f32, wind: &Wind, contacts: &[Contact]) {
        if !positive(dt_s) || !time_s.is_finite() {
            return;
        }
        let motion = self.travel / dt_s;
        self.travel = Vec3::ZERO;
        let axis = self.direction;
        let decay = (-SPRING_RATE * dt_s).exp();
        for (index, corner) in self.corners().into_iter().enumerate() {
            let air = wind.sample(corner + axis * (0.5 * self.length), time_s) - motion;
            let mut target = transverse(air, axis) * 0.09;
            for contact in contacts {
                target += self.pressure(corner, contact);
            }
            let bend = target.length();
            if !bend.is_finite() {
                continue;
            }
            if bend > MAX_BEND {
                target = target * (MAX_BEND / bend);
            }
            let guide = &mut self.guides[index];
            let error = guide.offset - target;
            let slope = guide.velocity + error * SPRING_RATE;
            guide.offset = target + error * decay + slope * (dt_s * decay);
            guide.velocity = guide.velocity * decay - slope * (SPRING_RATE * (dt_s * decay));
        }
    }

    fn pressure(&self, corner: Vec3, contact: &Contact) -> Vec3 {
        let axis = self.direction;
        let delta = corner - contact.center;
        let along = -delta.dot(axis);
        let gap = along - along.clamp(0.0, self.length);
        if !positive(contact.mass) || !positive(contact.radius) || gap.abs() >= contact.radius {
            return Vec3::ZERO;
        }
        let across = delta + axis * along;
        let reach = self.support + (contact.radius * contact.radius - gap * gap).sqrt();
        let weight = 1.0 - across.length_squared() / (reach * reach);
        if weight <= 0.0 {
            return Vec3::ZERO;
        }
        let slip = transverse(contact.velocity, axis);
        let away = if across.length_squared() > 1e-8 {
            across.normalize()
        } else if axis.x.abs() < 0.9 {
            axis.cross(Vec3::X).normalize()
        } else {
            axis.cross(Vec3::Y).normalize()
        };
        let load = contact.mass / (contact.mass + 1.0);
        (away * MAX_BEND + slip * 0.7) * (weight * load)
    }
}

const SPRING_RATE: f32 = 16.0;
const MAX_BEND: f32 = 2.5;

fn positive(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn unit(v: Vec3) -> Result<Vec3, String> {
    let length = v.length();
    if !positive(length) {
        return Err("strand direction must be finite and nonzero".into());
    }
    Ok(if (length - 1.0).abs() < 1e-6 {
        v
    } else {
        v / length
    })
}

fn transverse(v: Vec3, axis: Vec3) -> Vec3 {
    v - axis * v.dot(axis)
}
