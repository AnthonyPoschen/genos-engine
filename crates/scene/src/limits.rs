//! Joint limits on a pose: each limited joint's turn from rest, how far it
//! is past its range, and the clamp that pulls it back
//! (`genos_math::joint_limit`). The animator and its IK use these; the
//! skeleton file holds the ranges.

use genos_math::joint_limit::{compose, decompose, JointAxes, JointLimit, JointTurn, ShareRule};
use genos_math::Quat;

use crate::ik::{conj, mul};
use crate::pose::{JointTransform, Skeleton};

/// The limits of a bound skeleton, by joint slot, and its share rules with
/// their bones' slots (root first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    pub joints: Vec<Option<(JointLimit, JointAxes)>>,
    pub shares: Vec<(ShareRule, Vec<usize>)>,
}

/// One joint past its limit: the bone, how far the asked pose was past (degrees), and how far the pose that was kept is past.
#[derive(Clone, Debug, PartialEq)]
pub struct PastLimit {
    pub bone: String,
    pub asked: f32,
    pub kept: f32,
}

/// The first failure in skeleton order. Angles and excess are in degrees.
#[derive(Clone, Debug, PartialEq)]
pub enum PoseViolation {
    SlotCount { bones: usize, transforms: usize, limits: usize },
    InvalidTransform { bone: String },
    OverRotation { bone: String, turn: JointTurn, limit: JointLimit, excess: f32 },
}

impl std::fmt::Display for PoseViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SlotCount { bones, transforms, limits } => write!(f, "{bones} bones, {transforms} transforms and {limits} limit slots do not match"),
            Self::InvalidTransform { bone } => write!(f, "{bone} has a non-finite transform or a non-unit rotation"),
            Self::OverRotation { bone, turn, limit, excess } => write!(
                f,
                "{bone} exceeds its {} by {excess:.3} degrees (flex {:.3} {:?}, side {:.3} {:?}, twist {:.3} {:?})",
                limit.shape.name(), turn.flex, limit.flex, turn.side, limit.side, turn.twist, limit.twist
            ),
        }
    }
}

impl std::error::Error for PoseViolation {}

// Round trips through the parent frame and swing-twist decomposition lose a few ulps.
const ROUNDING_DEG: f32 = 0.001;

impl Limits {
    /// Limits for the joints named `joints` (slot order): `limit(name)`
    /// gives a bone's range and its swing-twist axes. Share rules whose
    /// bones are not all on the skeleton are left out.
    #[must_use]
    pub fn bind(joints: &[String], limit: impl Fn(&str) -> Option<(JointLimit, JointAxes)>, shares: &[ShareRule]) -> Self {
        let slot = |n: &String| joints.iter().position(|j| j == n);
        Self {
            joints: joints.iter().map(|j| limit(j)).collect(),
            shares: shares.iter().filter_map(|r| Some((r.clone(), r.bones.iter().map(slot).collect::<Option<Vec<usize>>>()?))).collect(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.joints.iter().all(Option::is_none)
    }

    /// The share rule named `name` with its slots.
    #[must_use]
    pub fn share(&self, name: &str) -> Option<&(ShareRule, Vec<usize>)> {
        self.shares.iter().find(|(r, _)| r.name == name)
    }

    /// Check the final local pose after blending and IK, without changing it.
    /// Keep the previous pose on failure, or clamp the candidate and check again.
    ///
    /// # Errors
    /// Returns the first slot mismatch, invalid transform or rotation outside
    /// its joint range by more than 0.001 degrees of numerical tolerance.
    pub fn validate_pose(&self, skeleton: &Skeleton, pose: &[JointTransform]) -> Result<(), PoseViolation> {
        let bones = skeleton.joints();
        if bones.len() != pose.len() || (!self.joints.is_empty() && self.joints.len() != bones.len()) {
            return Err(PoseViolation::SlotCount { bones: bones.len(), transforms: pose.len(), limits: self.joints.len() });
        }
        for (slot, (bone, joint)) in bones.iter().zip(pose).enumerate() {
            if !(joint.translation.length_squared().is_finite() && joint.scale.length_squared().is_finite() && (joint.rotation.dot(joint.rotation) - 1.0).abs() <= 1e-4) {
                return Err(PoseViolation::InvalidTransform { bone: bone.name.clone() });
            }
            if let Some(&(limit, axes)) = self.joints.get(slot).and_then(Option::as_ref) {
                let turn = decompose(turn_from_rest(skeleton, slot, joint.rotation), axes);
                let excess = limit.excess(turn);
                if !excess.is_finite() || excess > ROUNDING_DEG {
                    return Err(PoseViolation::OverRotation { bone: bone.name.clone(), turn, limit, excess });
                }
            }
        }
        Ok(())
    }

    /// How far each joint of `pose` is past its limit (degrees; 0 inside or unlimited).
    #[must_use]
    pub fn excess(&self, skeleton: &Skeleton, pose: &[JointTransform]) -> Vec<f32> {
        (0..pose.len()).map(|slot| self.joint_excess(skeleton, pose, slot)).collect()
    }

    /// How far joint `slot` of `pose` is past its limit (degrees; 0 inside or unlimited).
    #[must_use]
    pub fn joint_excess(&self, skeleton: &Skeleton, pose: &[JointTransform], slot: usize) -> f32 {
        match (self.joints.get(slot).copied().flatten(), pose.get(slot)) {
            (Some((limit, axes)), Some(joint)) => limit.excess(decompose(turn_from_rest(skeleton, slot, joint.rotation), axes)),
            _ => 0.0,
        }
    }

    /// Pull joint `slot` of `pose` inside its limit. Returns how far it was past (degrees).
    pub fn clamp_joint(&self, skeleton: &Skeleton, pose: &mut [JointTransform], slot: usize) -> f32 {
        let (Some((limit, axes)), Some(joint)) = (self.joints.get(slot).copied().flatten(), pose.get_mut(slot)) else { return 0.0 };
        let turn = decompose(turn_from_rest(skeleton, slot, joint.rotation), axes);
        let past = limit.excess(turn);
        if past > 0.0 {
            let rest = rest_rotation(skeleton, slot);
            joint.rotation = mul(rest, compose(limit.clamp(turn), axes)).normalize();
        }
        past
    }

    /// Ease the socket turn through a wrist stop. Average symmetric samples
    /// in swing-twist space so free motion is unchanged and no sample can
    /// pull the hand past its joint limit. Return the original excess.
    pub(crate) fn clamp_grip(&self, skeleton: &Skeleton, pose: &mut [JointTransform], slot: usize) -> f32 {
        let (Some((limit, axes)), Some(joint)) = (self.joints.get(slot).copied().flatten(), pose.get_mut(slot)) else { return 0.0 };
        let turn = decompose(turn_from_rest(skeleton, slot, joint.rotation), axes);
        let excess = limit.excess(turn);
        if limit.excess(turn.scaled(1.06)) > 0.0 {
            let mut eased = genos_math::joint_limit::JointTurn::default();
            for scale in [0.94, 0.98, 1.02, 1.06] {
                let sample = limit.clamp(turn.scaled(scale));
                eased.flex += sample.flex * 0.25;
                eased.side += sample.side * 0.25;
                eased.twist += sample.twist * 0.25;
            }
            joint.rotation = mul(rest_rotation(skeleton, slot), compose(limit.clamp(eased), axes)).normalize();
        }
        excess
    }

    /// Pull every limited joint of `pose` inside its limit.
    pub fn clamp(&self, skeleton: &Skeleton, pose: &mut [JointTransform]) {
        for slot in 0..pose.len() {
            self.clamp_joint(skeleton, pose, slot);
        }
    }
}

fn rest_rotation(skeleton: &Skeleton, slot: usize) -> Quat {
    skeleton.joints().get(slot).map_or(Quat::IDENTITY, |j| j.rest.rotation)
}

/// The joint's local rotation relative to its rest rotation.
fn turn_from_rest(skeleton: &Skeleton, slot: usize, rotation: Quat) -> Quat {
    mul(conj(rest_rotation(skeleton, slot)), rotation).normalize()
}

/// The part of the world turn `full` that bone `index` of `rule` takes:
/// `full` in the bone's parent frame (`parent` is the parent's world
/// rotation), split on the bone's axes, each angle times the bone's share
/// of what the bones from `index` on share (so the last bone takes the rest).
#[must_use]
pub fn share_part(rule: &ShareRule, index: usize, axes: JointAxes, parent: Quat, full: Quat) -> Quat {
    let local = mul(mul(conj(parent), full), parent).normalize();
    let turn = decompose(local, axes);
    let left = |parts: &[f32]| {
        let rest: f32 = parts.iter().skip(index).sum();
        let own = parts.get(index).copied().unwrap_or(0.0);
        if rest > 1e-6 {
            own / rest
        } else {
            0.0
        }
    };
    let part = genos_math::joint_limit::JointTurn { flex: turn.flex * left(&rule.flex), side: turn.side * left(&rule.side), twist: turn.twist * left(&rule.twist) };
    compose(part, axes)
}
