//! A tree rig in the same local frame as its contact bodies and wind samples.

mod collision;
mod fallen;

pub use collision::{Impact, Response, SweepBox};

use crate::{Contact, Wind};
use fallen::Fallen;
use genos_math::{f32_from_f64, Mat3, Vec3};
use std::f32::consts::TAU;

const TICKS_PER_SECOND: u16 = 120;

/// One capsule in the current pose. A severed branch keeps its original parent index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub parent: Option<usize>,
    pub start: Vec3,
    pub end: Vec3,
    pub radius: f32,
    pub leaf: bool,
    /// Fraction of the breaking impulse accumulated on this segment.
    pub damage: f32,
    /// This is the first segment of a severed assembly.
    pub broken: bool,
    /// This segment or an ancestor broke.
    pub detached: bool,
    /// A stump records the id of the wood cut from its tip.
    pub cut_from: Option<usize>,
}

impl Segment {
    /// The lower part of a cut. An ancestor can later carry it away.
    #[must_use]
    pub fn is_stump(&self) -> bool {
        self.cut_from.is_some()
    }

    /// Total impulse in N·s to snap an undamaged segment.
    #[must_use]
    pub fn break_impulse(&self) -> f32 {
        4000.0 * self.radius * self.radius
    }

    fn closest_point(self, point: Vec3) -> Vec3 {
        let axis = self.end - self.start;
        let t = (point - self.start).dot(axis) / axis.length_squared();
        self.start + axis * t.clamp(0.0, 1.0)
    }
}

#[derive(Clone, Debug)]
struct Bone {
    anchor: Vec3,
    rest: Vec3,
    rotation: Mat3,
    angle: Vec3,
    angular_velocity: Vec3,
}

impl Bone {
    fn bend(&mut self, dt: f32, parent: Mat3, flow: Vec3, radius: f32) -> Vec3 {
        let axis = parent.transform(self.rest).normalize();
        let flexibility = 1.0 / (1.0 + radius * 40.0);
        let target = axis.cross(flow) * (0.044 * flexibility);
        let frequency = 5.0 + 20.0 * flexibility;
        let acceleration = (target - self.angle) * (frequency * frequency)
            - self.angular_velocity * (1.25 * frequency);
        self.angular_velocity += acceleration * dt;
        self.angle += self.angular_velocity * dt;
        if target == Vec3::ZERO
            && self.angle.length_squared() + self.angular_velocity.length_squared() < 1.0e-10
        {
            self.angle = Vec3::ZERO;
            self.angular_velocity = Vec3::ZERO;
        }
        self.rotation = Mat3::from_axis_angle(self.angle, self.angle.length().min(0.5)) * parent;
        self.rotation.transform(self.rest)
    }
}

/// Clone the tree to save its current pose, damage, spring velocities and fallen bodies.
#[derive(Clone, Debug)]
pub struct Tree {
    root: Vec3,
    height: f32,
    revision: u64,
    segments: Vec<Segment>,
    bones: Vec<Bone>,
    fallen: Vec<Fallen>,
    pending_ticks: f64,
}

impl Tree {
    /// Grow a four-part trunk and three tiers of forked branches. Height is in meters.
    #[must_use]
    pub fn new(root: Vec3, height: f32, seed: u32) -> Self {
        let height = height.max(0.1);
        let mut tree = Self {
            root,
            height,
            revision: 0,
            segments: Vec::with_capacity(32),
            bones: Vec::with_capacity(32),
            fallen: Vec::new(),
            pending_ticks: 0.0,
        };
        let mut parent = None;
        for (length, radius, leaf) in [
            (0.38, 0.032, false),
            (0.21, 0.024, false),
            (0.18, 0.017, false),
            (0.23, 0.009, true),
        ] {
            parent = Some(tree.grow(parent, Vec3::Y * (length * height), radius * height, leaf));
        }
        let mut random = seed;
        let mut fraction = || {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [_, _, lo, hi] = random.to_le_bytes();
            f32::from(u16::from_le_bytes([lo, hi])) / f32::from(u16::MAX)
        };
        let mut azimuth = TAU * fraction();
        for (tier, span) in [1.0, 0.89, 0.66].into_iter().enumerate() {
            for _ in 0..3 {
                let (x, z) = (azimuth + 0.35 * fraction()).sin_cos();
                azimuth += TAU / 3.0;
                let out = Vec3::new(x, 0.0, z);
                let side = Vec3::new(z, 0.0, -x);
                let reach = span * (0.15 + 0.06 * fraction());
                let fork = tree.grow(
                    Some(tier),
                    (out * reach + Vec3::Y * 0.10) * height,
                    0.013 * span * height,
                    false,
                );
                for sign in [-1.0, 1.0] {
                    let tip = (out + side * sign) * (0.083 * span)
                        + Vec3::Y * (0.075 + 0.05 * fraction());
                    tree.grow(Some(fork), tip * height, 0.006 * span * height, true);
                }
            }
            azimuth += TAU / 6.0;
        }
        tree
    }

    fn grow(&mut self, parent: Option<usize>, rest: Vec3, radius: f32, leaf: bool) -> usize {
        let start = parent.map_or(self.root, |i| self.segments[i].end);
        let index = self.segments.len();
        self.segments.push(Segment {
            parent,
            start,
            end: start + rest,
            radius,
            leaf,
            damage: 0.0,
            broken: false,
            detached: false,
            cut_from: None,
        });
        self.bones.push(Bone {
            anchor: start - self.root,
            rest,
            rotation: Mat3::IDENTITY,
            angle: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
        });
        index
    }

    /// World origin of the upright skeleton, even after the trunk detaches.
    #[must_use]
    pub fn root(&self) -> Vec3 {
        self.root
    }

    /// Parent before child, with stable indices through a break. The trunk starts at index 0.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Return the cut skeleton in upright, root-relative coordinates. A
    /// renderer can attach a species mesh even after the crown has fallen.
    #[must_use]
    pub fn rest_segments(&self) -> Vec<Segment> {
        self.segments
            .iter()
            .zip(&self.bones)
            .map(|(segment, bone)| Segment {
                start: bone.anchor,
                end: bone.anchor + bone.rest,
                ..*segment
            })
            .collect()
    }

    /// Detached pieces rotate around all three axes. Segment endpoints
    /// alone cannot express a rolling trunk.
    #[must_use]
    pub fn fallen_rotation(&self, index: usize) -> genos_math::Quat {
        self.fallen
            .iter()
            .find(|body| body.contains(index))
            .map_or(genos_math::Quat::IDENTITY, |body| body.body.orientation)
    }

    /// Bind geometry changes at a cut. Equal-length arrays can contain different cuts.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Translate all poses with the ground when a terrain sample gains detail.
    pub fn set_root_height(&mut self, height: f32) {
        let offset = height - self.root.y;
        if !offset.is_finite() {
            return;
        }
        self.root.y = height;
        for segment in &mut self.segments {
            segment.start.y += offset;
            segment.end.y += offset;
        }
        for fallen in &mut self.fallen {
            fallen.body.position.y += offset;
        }
    }

    /// One pressure sample per detached assembly, including sleeping wood.
    pub fn fallen_contacts(&self) -> impl Iterator<Item = Contact> + '_ {
        self.fallen
            .iter()
            .filter_map(|piece| piece.support(&self.segments))
    }

    /// Apply a point impulse in N·s to the nearest attached capsule that contains the point.
    pub fn hit(&mut self, point: Vec3, impulse: Vec3) -> Option<usize> {
        let magnitude = impulse.length_squared();
        if !magnitude.is_finite() || magnitude <= 0.0 {
            return None;
        }
        let mut nearest = None;
        let mut best = f32::INFINITY;
        for (index, segment) in self.segments.iter().enumerate() {
            if segment.detached
                || (segment.is_stump()
                    && (point - segment.end).dot(segment.end - segment.start) >= 0.)
            {
                continue;
            }
            let distance = (point - segment.closest_point(point)).length_squared();
            if distance <= segment.radius * segment.radius && distance < best {
                nearest = Some(index);
                best = distance;
            }
        }
        let index = nearest?;
        self.impact(index, point, impulse);
        Some(index)
    }

    fn impact(&mut self, index: usize, point: Vec3, impulse: Vec3) {
        let segment = &mut self.segments[index];
        let strength = segment.break_impulse();
        segment.damage = (segment.damage + impulse.length() / strength).min(1.0);
        if segment.damage >= 1.0 {
            self.sever(index, point, impulse);
        } else {
            self.bend(index, point, impulse / strength);
        }
    }

    fn bend(&mut self, index: usize, point: Vec3, fraction: Vec3) {
        let bone = &mut self.bones[index];
        let arm = (point - self.segments[index].start) / bone.rest.length();
        bone.angular_velocity += arm.cross(fraction) * 8.0;
    }

    fn sever(&mut self, index: usize, point: Vec3, impulse: Vec3) {
        use std::hash::{DefaultHasher, Hash, Hasher};

        let original = self.segments[index];
        let axis = original.end - original.start;
        let length = axis.length();
        // A hit on the distal cap still needs a finite piece for the rigid body.
        let fraction = ((point - original.start).dot(axis) / axis.length_squared())
            .clamp(0.0, 1.0 - (0.001 / length).min(0.5));
        let cut = original.start + axis * fraction;
        if (cut - original.start).length_squared() > 1.0e-10 && cut != original.end {
            // Keep the original id with the crown. Its descendants still point to
            // it, and the new stump follows the original parent if that moves.
            let mut lower = self.bones[index].clone();
            lower.rest = lower.rest * fraction;
            let upper = &mut self.bones[index];
            upper.anchor += lower.rest;
            upper.rest -= lower.rest;
            self.bones.push(lower);
            self.segments.push(Segment {
                end: cut,
                leaf: false,
                damage: 0.0,
                cut_from: Some(index),
                ..original
            });
            self.segments[index].start = cut;
            let mut key = DefaultHasher::new();
            self.revision.hash(&mut key);
            index.hash(&mut key);
            fraction.to_bits().hash(&mut key);
            self.revision = key.finish();
        }
        let upper = &mut self.segments[index];
        upper.damage = 1.0;
        upper.broken = true;
        upper.cut_from = None;
        self.fallen.push(Fallen::sever(
            &mut self.segments,
            index,
            point,
            impulse,
            self.root.y,
        ));
    }

    /// Step from `time_s` for `dt` seconds. Integrate up to one second per call at 120 Hz.
    pub fn step(&mut self, dt: f32, time_s: f32, wind: &Wind, contacts: &[Contact]) {
        if dt <= 0.0 || !dt.is_finite() || !time_s.is_finite() {
            return;
        }
        let rate = f64::from(TICKS_PER_SECOND);
        let tick = 1.0 / f32::from(TICKS_PER_SECOND);
        let mut time = time_s - f32_from_f64(self.pending_ticks / rate);
        self.pending_ticks += f64::from(dt.min(1.0)) * rate;
        if wind.velocity == Vec3::ZERO
            && contacts.is_empty()
            && self.fallen.is_empty()
            && self
                .bones
                .iter()
                .all(|b| b.angle == Vec3::ZERO && b.angular_velocity == Vec3::ZERO)
        {
            self.pending_ticks = self.pending_ticks.fract();
            return;
        }
        while self.pending_ticks >= 1.0 {
            self.pending_ticks -= 1.0;
            self.step_attached(tick, time, wind, contacts);
            for fallen in &mut self.fallen {
                fallen.step(tick, self.root.y, &mut self.segments);
            }
            time += tick;
        }
    }

    fn step_attached(&mut self, dt: f32, time: f32, wind: &Wind, contacts: &[Contact]) {
        for i in 0..self.segments.len() {
            let segment = self.segments[i];
            if segment.detached {
                continue;
            }
            let mut flow = wind.sample(segment.end, time);
            for contact in contacts {
                if segment.is_stump() {
                    break;
                }
                let point = segment.closest_point(contact.center);
                let offset = point - contact.center;
                let reach = segment.radius + contact.radius;
                let distance = offset.length();
                if !distance.is_finite()
                    || !reach.is_finite()
                    || distance >= reach
                    || contact.radius <= 0.0
                    || contact.mass <= 0.0
                    || !contact.mass.is_finite()
                {
                    continue;
                }
                let normal = if distance > 1.0e-4 {
                    offset / distance
                } else if contact.velocity.length_squared() > 0.0 {
                    contact.velocity.normalize()
                } else {
                    Vec3::X
                };
                let speed = normal.dot(contact.velocity).max(0.0);
                let overlap = 1.0 - distance / reach;
                let load = contact.mass / (contact.mass + 1.0);
                flow += normal * (overlap * load * 18.0);
                let impulse = contact.mass * speed * (speed * dt / (2.0 * reach)).min(1.0);
                if impulse > 0.0 && impulse.is_finite() {
                    self.impact(i, point, normal * (0.12 * impulse));
                    if self.segments[i].detached {
                        break;
                    }
                }
            }
            if self.segments[i].detached || !flow.length_squared().is_finite() {
                continue;
            }
            let (start, parent) = segment.parent.map_or((self.root, Mat3::IDENTITY), |p| {
                (self.segments[p].end, self.bones[p].rotation)
            });
            self.segments[i].start = start;
            self.segments[i].end = start + self.bones[i].bend(dt, parent, flow, segment.radius);
        }
    }
}
