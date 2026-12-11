//! A joint's range of motion and the swing-twist split it is read in.
//!
//! A bone has no roll: its rest frame is the world's axes. A joint's turn is
//! the bone's local rotation (in its parent's frame). It is split about the
//! bone's rest direction (head to tail, the twist axis `t`) into a twist
//! about `t` and a swing that moves `t`. The swing is a rotation vector
//! perpendicular to `t`, read on two axes:
//!
//! - `flex`, about `f`: the world X axis made perpendicular to `t` (for a
//!   vertical bone, X itself; + is the right-hand turn about +X, which bends
//!   a spine bone forward);
//! - `side`, about `s = f x t` (for an upward bone, +Z; + bends the top of
//!   the bone towards -X, the character's right).
//!
//! The angles have the same signs as a clip key's X and Z on a vertical
//! bone, and the twist the sign of its Y (+ turns the front to +X, the
//! character's left). A [`JointLimit`] bounds the three angles: as a box
//! (each angle on its own range: a hinge-like spine or neck joint) or as a
//! cone (the swing inside an ellipse whose four half-axes are the range
//! ends: a ball joint such as the shoulder or the hip), and the twist on its
//! own range. A [`ShareRule`] says how one turn asked of a chain (a head
//! turn, a torso twist) spreads over the chain's bones.

use crate::{Quat, Vec3};

/// The swing-twist axes of one bone: twist, flex and side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointAxes {
    pub twist: Vec3,
    pub flex: Vec3,
    pub side: Vec3,
}

impl JointAxes {
    /// The axes of a bone whose rest direction is `along` (head to tail).
    /// A zero direction is taken as +Y.
    #[must_use]
    pub fn of(along: Vec3) -> Self {
        let mut t = along.normalize();
        if t.length_squared() == 0.0 {
            t = Vec3::new(0.0, 1.0, 0.0);
        }
        let x = Vec3::new(1.0, 0.0, 0.0);
        let mut f = x - t * x.dot(t);
        if f.length_squared() < 1e-6 {
            // A bone along X: flex about -Z made perpendicular.
            let z = Vec3::new(0.0, 0.0, 1.0);
            f = z.cross(t);
        }
        let f = f.normalize();
        Self { twist: t, flex: f, side: f.cross(t) }
    }

    /// The flex and side axes turned about the twist axis by `degrees`
    /// (right hand): a limb joint's flex axis on its anatomical flexion axis.
    #[must_use]
    pub fn rolled(self, degrees: f32) -> Self {
        if degrees == 0.0 {
            return self;
        }
        let (s, c) = degrees.to_radians().sin_cos();
        let flex = (self.flex * c + self.side * s).normalize();
        Self { twist: self.twist, flex, side: flex.cross(self.twist) }
    }
}

/// A turn split into its three angles, degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JointTurn {
    pub flex: f32,
    pub side: f32,
    pub twist: f32,
}

impl JointTurn {
    #[must_use]
    pub fn scaled(self, by: f32) -> Self {
        Self { flex: self.flex * by, side: self.side * by, twist: self.twist * by }
    }
}

fn short(q: Quat) -> Quat {
    if q.w < 0.0 {
        -q
    } else {
        q
    }
}

fn mul(a: Quat, b: Quat) -> Quat {
    Quat::new(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    )
}

/// Split `turn` (unit length) into swing and twist on `axes`: `turn = swing * twist`.
#[must_use]
pub fn decompose(turn: Quat, axes: JointAxes) -> JointTurn {
    let q = short(turn.normalize());
    let t = axes.twist;
    let along = q.x * t.x + q.y * t.y + q.z * t.z;
    let twist = 2.0 * along.atan2(q.w);
    let tq = Quat::new(t.x * along, t.y * along, t.z * along, q.w).normalize();
    let tq = if tq.length() == 0.0 { Quat::IDENTITY } else { tq };
    let s = short(mul(q, Quat::new(-tq.x, -tq.y, -tq.z, tq.w)));
    let v = Vec3::new(s.x, s.y, s.z);
    let sin = v.length();
    let rv = if sin < 1e-7 { Vec3::new(0.0, 0.0, 0.0) } else { v * (2.0 * sin.atan2(s.w) / sin) };
    JointTurn { flex: rv.dot(axes.flex).to_degrees(), side: rv.dot(axes.side).to_degrees(), twist: twist.to_degrees() }
}

/// The turn of `angles` on `axes`: the swing (a rotation vector on flex and side) after the twist.
#[must_use]
pub fn compose(angles: JointTurn, axes: JointAxes) -> Quat {
    let rv = axes.flex * angles.flex.to_radians() + axes.side * angles.side.to_radians();
    let swing = Quat::from_axis_angle(rv, rv.length());
    let twist = Quat::from_axis_angle(axes.twist, angles.twist.to_radians());
    mul(swing, twist).normalize()
}

/// How the swing range is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitShape {
    /// Flex and side each on their own range.
    Box,
    /// The swing inside the ellipse whose half-axes are the range ends.
    Cone,
}

impl LimitShape {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Cone => "cone",
        }
    }

    /// # Errors
    /// The name is not `box` or `cone`.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "box" => Ok(Self::Box),
            "cone" => Ok(Self::Cone),
            other => Err(format!("limit shape {other}: use box or cone")),
        }
    }
}

/// A joint's range of motion, degrees, each range `[least, most]` with 0 inside.
/// `roll` turns the flex and side axes about the twist axis ([`JointAxes::rolled`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointLimit {
    pub shape: LimitShape,
    pub roll: f32,
    pub flex: [f32; 2],
    pub side: [f32; 2],
    pub twist: [f32; 2],
}

fn clamp_range(v: f32, r: [f32; 2]) -> f32 {
    v.clamp(r[0], r[1])
}

impl JointLimit {
    /// # Errors
    /// A range is not finite, does not hold 0, or is wider than -180 to 180.
    pub fn check(&self) -> Result<(), String> {
        if !self.roll.is_finite() || self.roll.abs() > 180.0 {
            return Err(format!("roll {} must lie within -180 to 180", self.roll));
        }
        for (name, r) in [("flex", self.flex), ("side", self.side), ("twist", self.twist)] {
            if !(r[0].is_finite() && r[1].is_finite()) || r[0] > 0.0 || r[1] < 0.0 || r[0] < -180.0 || r[1] > 180.0 {
                return Err(format!("{name} range {} to {} must hold 0 and lie within -180 to 180", r[0], r[1]));
            }
        }
        Ok(())
    }

    /// The nearest turn inside the range (the swing pulled in along its own
    /// direction for a cone).
    #[must_use]
    pub fn clamp(&self, turn: JointTurn) -> JointTurn {
        let twist = clamp_range(turn.twist, self.twist);
        match self.shape {
            LimitShape::Box => JointTurn { flex: clamp_range(turn.flex, self.flex), side: clamp_range(turn.side, self.side), twist },
            LimitShape::Cone => {
                let r = self.reach(turn);
                if r <= 1.0 {
                    JointTurn { twist, ..turn }
                } else {
                    JointTurn { flex: turn.flex / r, side: turn.side / r, twist }
                }
            }
        }
    }

    /// The swing over its cone (1 on the rim); for a box, the larger of the
    /// two angles over its range end.
    fn reach(&self, turn: JointTurn) -> f32 {
        let over = |v: f32, r: [f32; 2]| {
            let end = if v >= 0.0 { r[1] } else { -r[0] };
            if end <= 0.0 {
                if v == 0.0 {
                    0.0
                } else {
                    f32::INFINITY
                }
            } else {
                v / end
            }
        };
        let (a, b) = (over(turn.flex, self.flex), over(turn.side, self.side));
        match self.shape {
            LimitShape::Box => a.abs().max(b.abs()),
            LimitShape::Cone => (a * a + b * b).sqrt(),
        }
    }

    /// How far `turn` is past the range, degrees (0 inside): the largest of
    /// the swing's and the twist's distances to their nearest allowed angle.
    #[must_use]
    pub fn excess(&self, turn: JointTurn) -> f32 {
        let inside = self.clamp(turn);
        let swing = ((turn.flex - inside.flex).powi(2) + (turn.side - inside.side).powi(2)).sqrt();
        swing.max((turn.twist - inside.twist).abs())
    }

    /// The rim of the swing range as `count` (flex, side) points, degrees.
    #[must_use]
    pub fn rim(&self, count: usize) -> Vec<(f32, f32)> {
        let n = count.max(4);
        (0..n)
            .map(|i| {
                let k = u16::try_from(i).map_or(0.0, f32::from) / u16::try_from(n).map_or(1.0, f32::from);
                let (s, c) = (k * std::f32::consts::TAU).sin_cos();
                let fx = if c >= 0.0 { self.flex[1] } else { -self.flex[0] };
                let sx = if s >= 0.0 { self.side[1] } else { -self.side[0] };
                match self.shape {
                    LimitShape::Cone => (c * fx, s * sx),
                    LimitShape::Box => {
                        // The box's outline: the ray from 0 at this angle, cut at the box.
                        let scale = (c.abs() / fx.max(1e-6)).max(s.abs() / sx.max(1e-6));
                        if scale <= 0.0 {
                            (0.0, 0.0)
                        } else {
                            (c / scale, s / scale)
                        }
                    }
                }
            })
            .collect()
    }
}

/// How a turn asked of a chain spreads over its bones: per axis, each bone's
/// part (root first; each axis's parts sum to 1).
#[derive(Clone, Debug, PartialEq)]
pub struct ShareRule {
    pub name: String,
    pub bones: Vec<String>,
    pub flex: Vec<f32>,
    pub side: Vec<f32>,
    pub twist: Vec<f32>,
}

impl ShareRule {
    /// # Errors
    /// The rule has no bones, an axis has the wrong count, a part is outside
    /// 0 to 1, or an axis's parts do not sum to 1 (within 0.01).
    pub fn check(&self) -> Result<(), String> {
        if self.bones.is_empty() {
            return Err(format!("share {}: no bones", self.name));
        }
        for (axis, parts) in [("flex", &self.flex), ("side", &self.side), ("twist", &self.twist)] {
            if parts.len() != self.bones.len() {
                return Err(format!("share {}: {axis} has {} parts for {} bones", self.name, parts.len(), self.bones.len()));
            }
            if parts.iter().any(|p| !(0.0..=1.0).contains(p)) {
                return Err(format!("share {}: each {axis} part is 0 to 1", self.name));
            }
            let sum: f32 = parts.iter().sum();
            if (sum - 1.0).abs() > 0.01 {
                return Err(format!("share {}: the {axis} parts sum to {sum}, not 1", self.name));
            }
        }
        Ok(())
    }

    /// Bone `index`'s part of `turn`.
    #[must_use]
    pub fn part(&self, index: usize, turn: JointTurn) -> JointTurn {
        let at = |parts: &[f32]| parts.get(index).copied().unwrap_or(0.0);
        JointTurn { flex: turn.flex * at(&self.flex), side: turn.side * at(&self.side), twist: turn.twist * at(&self.twist) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_turn_survives_the_split_and_the_join() {
        let axes = JointAxes::of(Vec3::new(0.3, 1.0, 0.1));
        let turn = JointTurn { flex: 25.0, side: -12.0, twist: 33.0 };
        let back = decompose(compose(turn, axes), axes);
        assert!(close(back.flex, 25.0) && close(back.side, -12.0) && close(back.twist, 33.0), "{back:?}");
    }

    #[test]
    fn a_vertical_bone_reads_the_keys_axes_and_signs() {
        let axes = JointAxes::of(Vec3::new(0.0, 1.0, 0.0));
        let about = |axis: Vec3| decompose(Quat::from_axis_angle(axis, 20f32.to_radians()), axes);
        let x = about(Vec3::new(1.0, 0.0, 0.0));
        let y = about(Vec3::new(0.0, 1.0, 0.0));
        let z = about(Vec3::new(0.0, 0.0, 1.0));
        assert!(close(x.flex, 20.0) && close(x.side, 0.0) && close(x.twist, 0.0), "{x:?}");
        assert!(close(y.twist, 20.0) && close(y.flex, 0.0), "{y:?}");
        assert!(close(z.side, 20.0) && close(z.flex, 0.0), "{z:?}");
        // + flex takes the bone's top forward (+Z); + side takes it to -X.
        let up = Vec3::new(0.0, 1.0, 0.0);
        assert!(Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 0.3).rotate(up).z > 0.0);
        assert!(Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 0.3).rotate(up).x < 0.0);
    }

    #[test]
    fn a_box_clamps_each_angle_and_a_cone_pulls_the_swing_in() {
        let boxed = JointLimit { shape: LimitShape::Box, roll: 0.0, flex: [-10.0, 40.0], side: [-20.0, 20.0], twist: [-30.0, 30.0] };
        let c = boxed.clamp(JointTurn { flex: 60.0, side: -5.0, twist: -50.0 });
        assert_eq!(c, JointTurn { flex: 40.0, side: -5.0, twist: -30.0 });
        assert!(close(boxed.excess(JointTurn { flex: 60.0, side: -5.0, twist: -50.0 }), 20.0));
        assert!(boxed.excess(JointTurn { flex: 30.0, side: 19.0, twist: 0.0 }).abs() < 1e-6);
        let cone = JointLimit { shape: LimitShape::Cone, ..boxed };
        // On a cone the corner of the box is outside.
        let corner = JointTurn { flex: 39.0, side: 19.0, twist: 0.0 };
        assert!(cone.excess(corner) > 1.0);
        let pulled = cone.clamp(corner);
        assert!(close((pulled.flex / 40.0).powi(2) + (pulled.side / 20.0).powi(2), 1.0), "{pulled:?}");
        assert!(close(pulled.flex / pulled.side, 39.0 / 19.0));
    }

    #[test]
    fn a_share_rule_needs_parts_that_sum_to_one() {
        let mut rule = ShareRule { name: "head".into(), bones: vec!["a".into(), "b".into()], flex: vec![0.5, 0.5], side: vec![0.3, 0.7], twist: vec![0.4, 0.6] };
        assert!(rule.check().is_ok());
        rule.twist = vec![0.4, 0.4];
        assert!(rule.check().is_err());
        rule.twist = vec![1.0];
        assert!(rule.check().is_err());
    }

    #[test]
    fn a_roll_turns_the_flex_axis_about_the_bone() {
        // A bone hanging down: unrolled, + flex is about +X; rolled 180, about -X.
        let axes = JointAxes::of(Vec3::new(0.0, -1.0, 0.0));
        let forward = Quat::from_axis_angle(Vec3::new(-1.0, 0.0, 0.0), 30f32.to_radians());
        assert!(close(decompose(forward, axes).flex, -30.0));
        assert!(close(decompose(forward, axes.rolled(180.0)).flex, 30.0));
        let quarter = axes.rolled(90.0);
        assert!(close(quarter.flex.dot(axes.side).abs(), 1.0) && close(quarter.side.dot(axes.flex).abs(), 1.0));
    }

    #[test]
    fn a_range_must_hold_rest() {
        let bad = JointLimit { shape: LimitShape::Box, roll: 0.0, flex: [5.0, 40.0], side: [-1.0, 1.0], twist: [-1.0, 1.0] };
        assert!(bad.check().is_err());
    }
}
