//! Two-bone IK (animation plan stage 5): the end reaches a target in reach,
//! the middle joint keeps its side, and the end keeps its world rotation.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use genos_scene::ik::{two_bone, world};
use genos_scene::{JointIndex, JointTransform, Mat4, Quat, Skeleton, SkeletonJoint, Vec3};

fn arm() -> (Skeleton, Vec<JointTransform>) {
    let joint = |name: &str, parent: Option<u16>, t: [f32; 3]| SkeletonJoint {
        name: name.to_owned(),
        parent: parent.map(JointIndex::new),
        inverse_bind: Mat4::IDENTITY,
        rest: JointTransform::from_parts(t, [0.0, 0.0, 0.0, 1.0], [1.0; 3]),
        ancestor: Mat4::IDENTITY,
    };
    let skeleton = Skeleton::try_from_joints(vec![joint("shoulder", None, [0.0, 1.4, 0.0]), joint("elbow", Some(0), [0.3, 0.0, -0.02]), joint("hand", Some(1), [0.25, 0.0, 0.0])]).expect("arm");
    let mut pose: Vec<JointTransform> = skeleton.joints().iter().map(|j| j.rest).collect();
    pose[2].rotation = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 0.4);
    (skeleton, pose)
}

#[test]
fn the_hand_reaches_a_target_in_reach_and_the_elbow_keeps_its_side() {
    let (skeleton, mut pose) = arm();
    let mut w = Vec::new();
    world(&skeleton, &pose, &mut w);
    let hand_rotation = w[2].0;
    let target = Vec3::new(0.35, 1.15, 0.2);
    let miss = two_bone(&skeleton, &mut pose, [0, 1, 2], target, 1.0, &mut w);
    assert!(miss < 1e-3, "the hand is {miss} m from the target");
    world(&skeleton, &pose, &mut w);
    assert!(w[1].1.z < w[0].1.z.max(target.z), "the elbow stays on its side (-z of the line): {:?}", w[1].1);
    let d = (w[2].0.x * hand_rotation.x + w[2].0.y * hand_rotation.y + w[2].0.z * hand_rotation.z + w[2].0.w * hand_rotation.w).abs();
    assert!(d > 0.9999, "the hand keeps its world rotation: {d}");
    let far = Vec3::new(3.0, 1.4, 0.0);
    let short = two_bone(&skeleton, &mut pose, [0, 1, 2], far, 1.0, &mut w);
    assert!((short - (3.0 - 0.5507)).abs() < 0.01, "out of reach, the arm points at the target and stops short: {short}");
    let (_, mut untouched) = arm();
    let before = untouched.clone();
    let _ = two_bone(&skeleton, &mut untouched, [0, 1, 2], target, 0.0, &mut w);
    for (a, b) in untouched.iter().zip(&before) {
        assert!((a.rotation.x - b.rotation.x).abs() < 1e-6 && (a.rotation.w - b.rotation.w).abs() < 1e-6, "weight 0 changes nothing");
    }
}

#[test]
fn a_hinted_arm_straightens_softly_as_its_target_leaves_reach() {
    use genos_scene::ik::two_bone_toward;
    // The target moves away 1 cm a step through full reach (0.55 m). The
    // exact clamp turns the elbow fastest in the last centimetres before
    // straight (a released rifle took the support arm straight at 12 degrees
    // a tick); the hinted arm's largest turn a step is much smaller.
    // The pose bends the elbow 60 degrees (its own reach 0.48 m): past that the hinted arm straightens softly.
    let (skeleton, mut rest) = arm();
    rest[1].rotation = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 60.0_f32.to_radians());
    let fastest = |hint: Vec3| {
        let mut w = Vec::new();
        let (mut last, mut top) = (None::<f32>, 0.0_f32);
        for k in 0..40_u8 {
            let mut pose = rest.clone();
            let target = Vec3::new(0.40 + 0.01 * f32::from(k), 1.4, 0.0);
            let _ = two_bone_toward(&skeleton, &mut pose, [0, 1, 2], target, 1.0, hint, &mut w);
            world(&skeleton, &pose, &mut w);
            let (a, b) = (w[1].1 - w[0].1, w[2].1 - w[1].1);
            let bend = (a.dot(b) / (a.length() * b.length())).clamp(-1.0, 1.0).acos().to_degrees();
            if let Some(before) = last {
                top = top.max((bend - before).abs());
            }
            last = Some(bend);
        }
        top
    };
    let (exact, soft) = (fastest(Vec3::new(0.0, 0.0, 0.0)), fastest(Vec3::new(0.0, -1.0, 0.0)));
    assert!(soft < 0.6 * exact, "the hinted elbow turns at most {soft:.2} deg a step, the exact clamp {exact:.2}");
}
