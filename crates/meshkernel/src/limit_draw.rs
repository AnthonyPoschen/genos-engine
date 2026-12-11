//! The debug draw of a joint's range of motion: world line segments that the
//! offline renderer (`render_view` with `limits`) and the editor's viewer draw.
//!
//! A bone has no roll: its rest frame is the world's axes, and its local turn
//! is in its parent's frame. So the range of bone B stands at B's posed head,
//! turned by B's parent's posed world rotation. A rim point is the bone's rest
//! direction turned by the swing `(flex, side)` of [`JointLimit::rim`], then by
//! the parent's rotation. The twist range is an arc round the bone's current
//! axis, measured from the bone's flex axis after the swing alone.

use genos_assets::anim::{JointLimit, Skeleton};
use genos_math::joint_limit::{compose, decompose, JointAxes, JointTurn};
use genos_math::{Quat, Vec3};

/// Points on the swing range's rim.
pub const RIM_POINTS: usize = 48;
/// One spoke from the head to the rim every this many rim points.
const SPOKE_EVERY: usize = 6;
/// Points on the twist arc.
const ARC_POINTS: usize = 24;
/// The rim's distance from the head, as a share of the bone's length.
pub const RIM_REACH: f32 = 1.0;
/// The twist arc's centre along the bone, and its radius, as shares of the bone's length.
const ARC_AT: f32 = 0.5;
const ARC_RADIUS: f32 = 0.3;
/// Degrees past the range before a bone is marked past its limit.
pub const PAST_DEGREES: f32 = 0.05;

/// What one segment of the draw shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitPart {
    /// The outline of the swing range.
    Rim,
    /// A line from the head to the rim.
    Spoke,
    /// The twist range's arc and its two end ticks.
    Twist,
    /// The current twist: a tick from the arc's centre.
    TwistNow,
    /// The bone's current direction, head to tail.
    Bone,
}

impl LimitPart {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rim => "rim",
            Self::Spoke => "spoke",
            Self::Twist => "twist",
            Self::TwistNow => "twist_now",
            Self::Bone => "bone",
        }
    }

    /// The draw colour, sRGB bytes. The bone line is `past` red when the
    /// pose is past the range, else white.
    #[must_use]
    pub const fn colour(self, past: bool) -> [u8; 3] {
        match self {
            Self::Rim | Self::Spoke => [0, 230, 230],
            Self::Twist => [255, 0, 255],
            Self::TwistNow => [255, 150, 0],
            Self::Bone => {
                if past {
                    [255, 30, 30]
                } else {
                    [255, 255, 255]
                }
            }
        }
    }
}

/// The draw of one bone's limit in one pose.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitDraw {
    pub bone: String,
    pub lines: Vec<(Vec3, Vec3, LimitPart)>,
    /// The bone's local turn in this pose, split on its axes.
    pub turn: JointTurn,
    /// How far the turn is past the range, degrees (0 inside).
    pub excess: f32,
}

impl LimitDraw {
    /// The turn is past the range.
    #[must_use]
    pub fn past(&self) -> bool {
        self.excess > PAST_DEGREES
    }
}

/// The product `a * b` (apply `b` first).
#[must_use]
pub fn quat_mul(a: Quat, b: Quat) -> Quat {
    Quat::new(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    )
}

/// The inverse of a unit quaternion.
#[must_use]
pub fn quat_inverse(q: Quat) -> Quat {
    Quat::new(-q.x, -q.y, -q.z, q.w)
}

/// The lines of `limit` on `axes` for a bone whose posed head is `head`,
/// whose parent's posed world rotation is `parent`, whose local turn is
/// `local` and whose rest length is `length` metres.
#[must_use]
pub fn draw(bone: &str, limit: &JointLimit, axes: JointAxes, head: Vec3, parent: Quat, local: Quat, length: f32) -> LimitDraw {
    let length = if length > 1e-5 { length } else { 0.1 };
    let turn = decompose(local, axes);
    let excess = limit.excess(turn);
    let mut lines = Vec::new();
    let rim: Vec<Vec3> = limit
        .rim(RIM_POINTS)
        .into_iter()
        .map(|(flex, side)| {
            let swing = compose(JointTurn { flex, side, twist: 0.0 }, axes);
            head + quat_mul(parent, swing).rotate(axes.twist) * (length * RIM_REACH)
        })
        .collect();
    for (i, at) in rim.iter().enumerate() {
        lines.push((*at, rim[(i + 1) % rim.len()], LimitPart::Rim));
        if i % SPOKE_EVERY == 0 {
            lines.push((head, *at, LimitPart::Spoke));
        }
    }
    // The twist range: round the current axis, from the flex axis after the swing alone.
    let swing = compose(JointTurn { twist: 0.0, ..turn }, axes);
    let frame = quat_mul(parent, swing);
    let along = frame.rotate(axes.twist);
    let centre = head + along * (length * ARC_AT);
    let spoke = |degrees: f32| centre + quat_mul(frame, Quat::from_axis_angle(axes.twist, degrees.to_radians())).rotate(axes.flex) * (length * ARC_RADIUS);
    let [lo, hi] = limit.twist;
    let arc: Vec<Vec3> = (0..=ARC_POINTS)
        .map(|i| {
            let k = u16::try_from(i).map_or(0.0, f32::from) / u16::try_from(ARC_POINTS).map_or(1.0, f32::from);
            spoke(lo + (hi - lo) * k)
        })
        .collect();
    for pair in arc.windows(2) {
        lines.push((pair[0], pair[1], LimitPart::Twist));
    }
    lines.push((centre, spoke(lo), LimitPart::Twist));
    lines.push((centre, spoke(hi), LimitPart::Twist));
    lines.push((centre, spoke(turn.twist), LimitPart::TwistNow));
    let now = quat_mul(parent, local).rotate(axes.twist);
    lines.push((head, head + now * length, LimitPart::Bone));
    LimitDraw { bone: bone.to_owned(), lines, turn, excess }
}

/// A posed bone as the draw reads it: its head, its world rotation from rest,
/// and its parent's name.
#[derive(Clone, Debug, PartialEq)]
pub struct PosedJoint {
    pub name: String,
    pub parent: Option<String>,
    pub head: Vec3,
    pub rotation: Quat,
}

/// The bones `names` asks for (`all` for every bone with a limit), checked
/// against `skeleton`.
///
/// # Errors
/// A name is not a bone of the skeleton, or names a bone with no limit.
pub fn chosen(skeleton: &Skeleton, names: &[String]) -> Result<Vec<String>, String> {
    if names.iter().any(|n| n == "all") {
        return Ok(skeleton.bones.iter().filter(|b| b.limit.is_some()).map(|b| b.name.clone()).collect());
    }
    for name in names {
        let bone = skeleton.bone(name).ok_or_else(|| format!("{name} is not a bone of the skeleton"))?;
        if bone.limit.is_none() {
            return Err(format!("{name} has no limit in the skeleton"));
        }
    }
    Ok(names.to_vec())
}

/// The draws of `names` (bones with a limit) in the pose `joints`: each
/// bone's length is its skeleton rest length, its local turn its parent's
/// world rotation undone from its own.
#[must_use]
pub fn draws(skeleton: &Skeleton, joints: &[PosedJoint], names: &[String]) -> Vec<LimitDraw> {
    let rotation = |name: &str| joints.iter().find(|j| j.name == name).map(|j| j.rotation);
    names
        .iter()
        .filter_map(|name| {
            let bone = skeleton.bone(name)?;
            let limit = bone.limit?;
            let axes = skeleton.axes(name)?;
            let joint = joints.iter().find(|j| &j.name == name)?;
            let parent = joint.parent.as_deref().and_then(rotation).unwrap_or(Quat::IDENTITY);
            let local = quat_mul(quat_inverse(parent), joint.rotation);
            let length = bone.tail.map_or(0.1, |t| {
                let d = [t[0] - bone.position[0], t[1] - bone.position[1], t[2] - bone.position[2]];
                genos_math::f32_from_f64((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt())
            });
            Some(draw(name, &limit, axes, joint.head, parent, local, length))
        })
        .collect()
}

/// A clip key's turn (Euler degrees, X then Y then Z) as a quaternion.
#[must_use]
pub fn euler(degrees: [f64; 3]) -> Quat {
    let axis = |d: f64, v: Vec3| Quat::from_axis_angle(v, genos_math::f32_from_f64(d.to_radians()));
    quat_mul(
        quat_mul(axis(degrees[2], Vec3::new(0.0, 0.0, 1.0)), axis(degrees[1], Vec3::new(0.0, 1.0, 0.0))),
        axis(degrees[0], Vec3::new(1.0, 0.0, 0.0)),
    )
}

/// The bones of `mesh` posed by `turns` (bone to its keyed local turn; a
/// bone left out is at rest): each world rotation is its parent's after its
/// own turn, each head from `heads` (the posed heads), or the rest head.
#[must_use]
pub fn mesh_joints(mesh: &crate::Mesh, turns: &std::collections::BTreeMap<String, [f64; 3]>, heads: &std::collections::BTreeMap<String, [f64; 3]>) -> Vec<PosedJoint> {
    let bones = &mesh.model.bones;
    let mut world: Vec<Option<Quat>> = vec![None; bones.len()];
    // Parents first: at most one pass per level of the tree.
    for _ in 0..bones.len() {
        let mut moved = false;
        for (i, bone) in bones.iter().enumerate() {
            if world[i].is_some() {
                continue;
            }
            let parent = match &bone.parent {
                None => Some(Quat::IDENTITY),
                Some(p) => match bones.iter().position(|b| &b.name == p) {
                    None => Some(Quat::IDENTITY),
                    Some(at) => world[at],
                },
            };
            if let Some(parent) = parent {
                let own = turns.get(&bone.name).map_or(Quat::IDENTITY, |d| euler(*d));
                world[i] = Some(quat_mul(parent, own).normalize());
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    bones
        .iter()
        .zip(world)
        .map(|(bone, rotation)| {
            let h = heads.get(&bone.name).copied().unwrap_or(bone.position);
            PosedJoint {
                name: bone.name.clone(),
                parent: bone.parent.clone(),
                head: Vec3::new(genos_math::f32_from_f64(h[0]), genos_math::f32_from_f64(h[1]), genos_math::f32_from_f64(h[2])),
                rotation: rotation.unwrap_or(Quat::IDENTITY),
            }
        })
        .collect()
}

/// Read the skeleton file at `path`: as given when it exists, else from the
/// first folder up from the working directory that holds it (a document's
/// link is a path from the repository root).
///
/// # Errors
/// The file is not found, or does not read as a skeleton.
pub fn read_skeleton(path: &str) -> Result<Skeleton, String> {
    let given = std::path::Path::new(path);
    let mut found = given.is_file().then(|| given.to_path_buf());
    if found.is_none() && given.is_relative() {
        let mut dir = std::env::current_dir().ok();
        while let Some(at) = dir {
            if at.join(given).is_file() {
                found = Some(at.join(given));
                break;
            }
            dir = at.parent().map(std::path::Path::to_path_buf);
        }
    }
    let file = found.ok_or_else(|| format!("skeleton {path} is not found from the working directory"))?;
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    Skeleton::from_json(&genos_json::parse(&text)?).map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::{draw, LimitPart, RIM_REACH};
    use genos_assets::anim::{JointLimit, LimitShape};
    use genos_math::joint_limit::{compose, JointAxes, JointTurn};
    use genos_math::{Quat, Vec3};

    fn limit() -> JointLimit {
        JointLimit { shape: LimitShape::Cone, roll: 0.0, flex: [-30.0, 60.0], side: [-20.0, 20.0], twist: [-45.0, 45.0] }
    }

    #[test]
    fn the_rim_lies_at_the_range_ends_round_the_head() {
        let axes = JointAxes::of(Vec3::new(0.0, 1.0, 0.0));
        let head = Vec3::new(0.0, 1.0, 0.0);
        let parent = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 0.5);
        let d = draw("neck", &limit(), axes, head, parent, Quat::IDENTITY, 0.2);
        let rim: Vec<Vec3> = d.lines.iter().filter(|l| l.2 == LimitPart::Rim).map(|l| l.0).collect();
        assert_eq!(rim.len(), super::RIM_POINTS);
        for p in &rim {
            assert!(((*p - head).length() - 0.2 * RIM_REACH).abs() < 1e-4, "{p:?}");
        }
        // The first rim point is the flex range's top end, turned by the parent.
        let want = head + parent.rotate(compose(JointTurn { flex: 60.0, side: 0.0, twist: 0.0 }, axes).rotate(axes.twist)) * 0.2;
        assert!((rim[0] - want).length() < 1e-4, "{:?} vs {want:?}", rim[0]);
        assert!(d.lines.iter().any(|l| l.2 == LimitPart::Spoke && l.0 == head));
        assert!(d.excess == 0.0 && !d.past());
    }

    #[test]
    fn a_turn_past_the_range_is_marked() {
        let axes = JointAxes::of(Vec3::new(0.0, 1.0, 0.0));
        let local = compose(JointTurn { flex: 90.0, side: 0.0, twist: 0.0 }, axes);
        let d = draw("neck", &limit(), axes, Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, local, 0.2);
        assert!((d.excess - 30.0).abs() < 0.1, "{}", d.excess);
        assert!(d.past());
        let bone = d.lines.iter().find(|l| l.2 == LimitPart::Bone).map(|l| l.1);
        assert!(bone.is_some_and(|tip| (tip - local.rotate(axes.twist) * 0.2).length() < 1e-4), "{bone:?}");
    }
}
