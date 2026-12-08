//! A weapon held on a hand by sockets (animation plan stage 5): its grip
//! lands on the hand's socket, it follows the posed hand, and its foregrip
//! is an IK target the other hand reaches.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use genos_scene::attach::{Attachment, Frame};
use genos_scene::ik::{two_bone, world};
use genos_scene::{JointIndex, JointTransform, Mat4, Quat, Skeleton, SkeletonJoint, Vec3};

/// A chest with two arms: right shoulder, elbow, hand (1 to 3), left (4 to 6).
fn body() -> Skeleton {
    let joint = |name: &str, parent: Option<u16>, t: [f32; 3]| SkeletonJoint {
        name: name.to_owned(),
        parent: parent.map(JointIndex::new),
        inverse_bind: Mat4::IDENTITY,
        rest: JointTransform::from_parts(t, [0.0, 0.0, 0.0, 1.0], [1.0; 3]),
        ancestor: Mat4::IDENTITY,
    };
    Skeleton::try_from_joints(vec![
        joint("chest", None, [0.0, 1.4, 0.0]),
        joint("upper_arm_r", Some(0), [-0.12, 0.0, 0.0]),
        joint("forearm_r", Some(1), [-0.05, -0.28, 0.05]),
        joint("hand_r", Some(2), [0.0, -0.25, 0.1]),
        joint("upper_arm_l", Some(0), [0.12, 0.0, 0.0]),
        joint("forearm_l", Some(4), [0.05, -0.3, 0.05]),
        joint("hand_l", Some(5), [0.0, -0.28, 0.1]),
    ])
    .expect("body")
}

fn near(a: Vec3, b: Vec3) -> f32 {
    let d = a - b;
    (d.x * d.x + d.y * d.y + d.z * d.z).sqrt()
}

#[test]
fn the_weapon_follows_the_hand_and_the_off_hand_reaches_its_foregrip() {
    let skeleton = body();
    let rest: Vec<JointTransform> = skeleton.joints().iter().map(|j| j.rest).collect();
    let mut frames = Vec::new();
    world(&skeleton, &rest, &mut frames);
    let hand_rest = Frame::new(Quat::IDENTITY, frames[3].1);
    // The hand's socket: 3 cm into the palm, the weapon pitched 20 degrees down.
    let socket = Frame::new(Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 20f32.to_radians()), frames[3].1 + Vec3::new(0.0, -0.03, 0.02));
    // The weapon's grip: under the slide, tilted back as a pistol grip is.
    let grip = Frame::new(Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -0.3), Vec3::new(0.0, -0.06, -0.02));
    let held = Attachment::new(3, hand_rest, socket, grip);
    let placed = held.rest(hand_rest);
    assert!(near(placed.point(grip.translation), socket.translation) < 1e-5, "at rest the grip lands on the socket");
    let along = placed.rotation.rotate(grip.rotation.rotate(Vec3::new(0.0, 0.0, 1.0)));
    assert!(near(along, socket.rotation.rotate(Vec3::new(0.0, 0.0, 1.0))) < 1e-5, "and the grip's axes take the socket's");
    let foregrip = Vec3::new(0.1, 0.12, 0.08);
    let mut pose = rest.clone();
    for step in 0..60u8 {
        // Swing the right arm through a walk's arc, and bend the elbow.
        let t = f32::from(step) / 60.0;
        pose[1].rotation = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), (t * std::f32::consts::TAU).sin() * 0.6);
        pose[2].rotation = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -0.4 - t);
        pose[3].rotation = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), t * 0.5);
        world(&skeleton, &pose, &mut frames);
        let weapon = held.world(&frames).expect("the hand is in the pose");
        let (q, at) = frames[3];
        let socket_now = at + q.rotate(socket.translation - hand_rest.translation);
        assert!(near(weapon.point(grip.translation), socket_now) < 1e-4, "step {step}: the grip stays on the hand's socket");
        // The left hand reaches the foregrip the weapon carries.
        let target = at + q.rotate(held.offset_of(foregrip));
        assert!(near(weapon.point(foregrip), target) < 1e-4, "the foregrip target is the weapon's own foregrip");
        let miss = two_bone(&skeleton, &mut pose, [4, 5, 6], target, 1.0, &mut frames);
        assert!(miss < 1e-3, "step {step}: the left wrist is {miss} m from the foregrip");
    }
}
