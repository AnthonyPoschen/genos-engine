//! Two-bone IK on a local pose (animation plan stages 5 and 6).
//!
//! The chain is three joints, root, middle and end (upper arm, forearm,
//! hand). The middle joint stays in the plane the chain bends in now, so the
//! elbow keeps its side; the end joint keeps its world rotation, so a hand
//! pose does not twist. Local transforms are translation and rotation; scale
//! is taken as one.

use genos_math::{Quat, Vec3};

use crate::pose::{JointTransform, Skeleton};

pub(crate) fn mul(a: Quat, b: Quat) -> Quat {
    Quat::new(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    )
}

pub(crate) fn conj(q: Quat) -> Quat {
    Quat::new(-q.x, -q.y, -q.z, q.w)
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

fn len(a: Vec3) -> f32 {
    dot(a, a).sqrt()
}

/// The shortest rotation taking direction `from` to direction `to`.
pub(crate) fn between(from: Vec3, to: Vec3) -> Quat {
    let (lf, lt) = (len(from), len(to));
    if lf < 1e-9 || lt < 1e-9 {
        return Quat::IDENTITY;
    }
    let (f, t) = (from * (1.0 / lf), to * (1.0 / lt));
    let c = dot(f, t);
    if c < -0.999_999 {
        let side = if f.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
        let axis = cross(f, side);
        let n = len(axis);
        return Quat::new(axis.x / n, axis.y / n, axis.z / n, 0.0);
    }
    let axis = cross(f, t);
    Quat::new(axis.x, axis.y, axis.z, 1.0 + c).normalize()
}

/// World rotation and position of every joint of `pose`, parents first,
/// into `out` (cleared; it keeps its capacity, so a tick does not allocate).
pub fn world(skeleton: &Skeleton, pose: &[JointTransform], out: &mut Vec<(Quat, Vec3)>) {
    out.clear();
    for (joint, local) in skeleton.joints().iter().zip(pose) {
        let placed = match joint.parent.and_then(|p| out.get(p.as_usize()).copied()) {
            Some((q, t)) => (mul(q, local.rotation).normalize(), t + q.rotate(local.translation)),
            None => (local.rotation, local.translation),
        };
        out.push(placed);
    }
}

/// Move `chain` (root, middle, end joint slots) so the end joint reaches
/// `target` (world), as far as the bones reach, blended by `weight` (0 to 1).
/// Returns the distance left from the end joint to the target.
pub fn two_bone(skeleton: &Skeleton, pose: &mut [JointTransform], chain: [usize; 3], target: Vec3, weight: f32, frames: &mut Vec<(Quat, Vec3)>) -> f32 {
    let [root, mid, end] = chain;
    if root >= pose.len() || mid >= pose.len() || end >= pose.len() {
        return f32::INFINITY;
    }
    world(skeleton, pose, frames);
    let (pa, pb, pc) = (frames[root].1, frames[mid].1, frames[end].1);
    let (l1, l2) = (len(pb - pa), len(pc - pb));
    let to_target = target - pa;
    let reach = len(to_target).clamp(1e-4, (l1 + l2) * 0.9999);
    let toward = to_target * (1.0 / len(to_target).max(1e-9));
    // The bend plane: the elbow's current offset from the root-to-target line.
    let off = (pb - pa) - toward * dot(pb - pa, toward);
    let bend = if len(off) > 1e-6 { off * (1.0 / len(off)) } else { Vec3::new(0.0, -1.0, 0.0) };
    let cos_a = ((l1 * l1 + reach * reach - l2 * l2) / (2.0 * l1 * reach)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
    let elbow = pa + toward * (l1 * cos_a) + bend * (l1 * sin_a);
    let end_world_rot = frames[end].0;
    let parent_rot = |slot: usize, world: &[(Quat, Vec3)]| skeleton.joints()[slot].parent.map_or(Quat::IDENTITY, |p| world[p.as_usize()].0);
    // Turn the root so the middle joint lands on the elbow point.
    let turn_a = between(pb - pa, elbow - pa);
    let new_a = mul(turn_a, frames[root].0).normalize();
    let blended_a = frames[root].0.slerp(new_a, weight.clamp(0.0, 1.0));
    pose[root].rotation = mul(conj(parent_rot(root, frames)), blended_a).normalize();
    world(skeleton, pose, frames);
    // Turn the middle so the end joint lands on the target.
    let turn_b = between(frames[end].1 - frames[mid].1, target - frames[mid].1);
    let new_b = mul(turn_b, frames[mid].0).normalize();
    let blended_b = frames[mid].0.slerp(new_b, weight.clamp(0.0, 1.0));
    pose[mid].rotation = mul(conj(parent_rot(mid, frames)), blended_b).normalize();
    world(skeleton, pose, frames);
    // Keep the end joint's world rotation.
    let keep = frames[end].0.slerp(end_world_rot, weight.clamp(0.0, 1.0));
    pose[end].rotation = mul(conj(parent_rot(end, frames)), keep).normalize();
    world(skeleton, pose, frames);
    len(frames[end].1 - target)
}
