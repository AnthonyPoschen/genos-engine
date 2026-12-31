//! Joint limits in the animator: the look spreads its turn over the
//! skeleton's share rule and keeps each bone inside its limit, the IK keeps
//! its chain inside, the clamp can be turned off, and the probe reports the
//! joints the pose asked past their limits.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;

use genos_load::Clip;
use genos_math::joint_limit::{decompose, JointAxes, JointLimit, LimitShape, ShareRule};
use genos_scene::animator::{Animator, AnimatorDef};
use genos_scene::ik::world;
use genos_scene::limits::Limits;
use genos_scene::{AnimFrame, AnimQuality, AnimationSettings, JointIndex, JointTransform, Mat4, PoseSource, Quat, Skeleton, SkeletonJoint, Vec3};

const BONES: [(&str, Option<u16>, [f32; 3]); 4] = [("pelvis", None, [0.0, 1.0, 0.0]), ("spine", Some(0), [0.0, 0.3, 0.0]), ("neck", Some(1), [0.0, 0.3, 0.0]), ("head", Some(2), [0.0, 0.12, 0.0])];

const DOC: &str = r#"{"format":"genos-anim","version":1,
  "params":[{"name":"speed"},{"name":"move_angle"},{"name":"aim_yaw","min":-180,"max":180},{"name":"aim_pitch","min":-90,"max":90},{"name":"look","default":1},{"name":"reach"}],
  "base":{"directional":{"angle":"move_angle","speed":"speed","samples":[[0, 0, "still"]]}},
  "layers":[],
  "ik":[{"name":"lean","chain":["spine","neck","head"],"target":"ahead","weight":"reach"}],
  "look":{"chain":"look","yaw":"aim_yaw","pitch":"aim_pitch","weight":"look"}}"#;

struct Body {
    skeleton: Skeleton,
    clips: Vec<Clip>,
    rest_t: Vec<[f32; 3]>,
    rest_r: Vec<[f32; 4]>,
    rest_s: Vec<[f32; 3]>,
}

fn vertical(flex: f32, twist: f32) -> (JointLimit, JointAxes) {
    (JointLimit { shape: LimitShape::Box, roll: 0.0, flex: [-flex, flex], side: [-flex, flex], twist: [-twist, twist] }, JointAxes::of(Vec3::new(0.0, 1.0, 0.0)))
}

impl Body {
    fn new() -> Body {
        let joints = BONES
            .iter()
            .map(|(name, parent, t)| SkeletonJoint { name: (*name).to_owned(), parent: parent.map(JointIndex::new), inverse_bind: Mat4::IDENTITY, rest: JointTransform::from_parts(*t, [0.0, 0.0, 0.0, 1.0], [1.0; 3]), ancestor: Mat4::IDENTITY })
            .collect();
        Body {
            skeleton: Skeleton::try_from_joints(joints).expect("body"),
            clips: vec![Clip { name: "still".to_owned(), duration: 1.0, skin: 0, animation: 0, channels: Vec::new() }],
            rest_t: BONES.iter().map(|b| b.2).collect(),
            rest_r: vec![[0.0, 0.0, 0.0, 1.0]; BONES.len()],
            rest_s: vec![[1.0; 3]; BONES.len()],
        }
    }

    fn source(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest_t, rest_r: &self.rest_r, rest_s: &self.rest_s }
    }

    /// The neck twists at most `neck_twist` and the head at most 50; the look shares the twist 60/40.
    fn animator(&self, neck_twist: f32, clamp: bool) -> Animator {
        let def = AnimatorDef::parse(DOC, &["still".to_owned()]).expect("parse");
        let names: Vec<String> = BONES.iter().map(|b| b.0.to_owned()).collect();
        let mut settings = AnimationSettings::preset(AnimQuality::High);
        settings.set_key("limits", if clamp { "on" } else { "off" }).expect("key");
        let mut animator = Animator::bind(def, &names, &BTreeMap::new(), settings).expect("bind");
        animator.set_skeleton(self.skeleton.clone());
        let rule = ShareRule { name: "look".into(), bones: vec!["neck".into(), "head".into()], flex: vec![0.5, 0.5], side: vec![0.5, 0.5], twist: vec![0.6, 0.4] };
        animator.set_limits(Limits::bind(
            &names,
            |n| match n {
                "spine" => Some(vertical(20.0, 30.0)),
                "neck" => Some(vertical(20.0, neck_twist)),
                "head" => Some(vertical(30.0, 50.0)),
                _ => None,
            },
            &[rule],
        ));
        animator
    }

    fn frames(&self, pose: &[JointTransform]) -> Vec<(Quat, Vec3)> {
        let mut out = Vec::new();
        world(&self.skeleton, pose, &mut out);
        out
    }
}

fn twist(q: Quat) -> f32 {
    decompose(q, JointAxes::of(Vec3::new(0.0, 1.0, 0.0))).twist
}

fn face_yaw(body: &Body, pose: &[JointTransform]) -> f32 {
    let f = body.frames(pose)[3].0.rotate(Vec3::new(0.0, 0.0, 1.0));
    f.x.atan2(f.z).to_degrees()
}

fn look(animator: &mut Animator, body: &Body, yaw: f32) -> Vec<JointTransform> {
    animator.set("aim_yaw", yaw).expect("yaw");
    animator.tick(&body.source(), AnimFrame { tick: 0, distance_m: 1.0 }).to_vec()
}

#[test]
fn a_look_spreads_its_turn_by_the_share_rule() {
    let body = Body::new();
    let mut animator = body.animator(45.0, true);
    let pose = look(&mut animator, &body, 40.0);
    let (neck, head) = (twist(pose[2].rotation), twist(pose[3].rotation));
    assert!((neck - 24.0).abs() < 0.5 && (head - 16.0).abs() < 0.5, "60 % of 40 on the neck, the rest on the head: neck {neck}, head {head}");
    assert!((face_yaw(&body, &pose) - 40.0).abs() < 0.5);
    assert_eq!(animator.past_limits(&BONES.map(|b| b.0.to_owned())).len(), 0);
}

#[test]
fn a_joint_past_its_limit_is_clamped_and_reported_and_the_head_takes_the_rest() {
    let body = Body::new();
    let names = BONES.map(|b| b.0.to_owned());
    let mut animator = body.animator(15.0, true);
    let pose = look(&mut animator, &body, 40.0);
    let (neck, head) = (twist(pose[2].rotation), twist(pose[3].rotation));
    assert!((neck - 15.0).abs() < 0.1, "the neck stops at its 15: {neck}");
    assert!((head - 25.0).abs() < 0.5 && (face_yaw(&body, &pose) - 40.0).abs() < 0.5, "the head takes what is left: {head}");
    let past = animator.past_limits(&names);
    assert_eq!(past.len(), 1, "{past:?}");
    assert!(past[0].bone == "neck" && (past[0].asked - 9.0).abs() < 0.5 && past[0].kept < 1e-3, "{past:?}");
    // The clamp off: the pose keeps what was asked and the probe says so.
    let mut free = body.animator(15.0, false);
    let pose = look(&mut free, &body, 40.0);
    assert!((twist(pose[2].rotation) - 24.0).abs() < 0.5);
    let past = free.past_limits(&names);
    assert!(past.len() == 1 && (past[0].kept - 9.0).abs() < 0.5, "{past:?}");
}

#[test]
fn the_ik_keeps_its_chain_inside_the_limits_and_reports_the_miss() {
    let body = Body::new();
    let names = BONES.map(|b| b.0.to_owned());
    // A target far in front of the head: the spine and neck would fold forward past 20.
    let reach = |clamp: bool| {
        let mut animator = body.animator(45.0, clamp);
        animator.set("look", 0.0).expect("look");
        animator.set("reach", 1.0).expect("reach");
        animator.set_socket("ahead", 0, Vec3::new(0.0, 0.2, 0.45));
        let pose = animator.tick(&body.source(), AnimFrame { tick: 0, distance_m: 1.0 }).to_vec();
        let flex = |q: Quat| decompose(q, JointAxes::of(Vec3::new(0.0, 1.0, 0.0))).flex;
        (flex(pose[1].rotation), flex(pose[2].rotation), animator.ik_misses()[0].1, animator.past_limits(&names))
    };
    let (spine, neck, miss, past) = reach(true);
    assert!(spine <= 20.01 && neck <= 20.01, "spine {spine}, neck {neck}");
    assert!(miss > 0.01, "the clamped chain does not reach: {miss}");
    assert!(past.iter().any(|p| p.asked > 1.0) && past.iter().all(|p| p.kept < 1e-3), "{past:?}");
    let (spine, neck, miss, _) = reach(false);
    assert!(spine > 20.5 || neck > 20.5, "unclamped the chain folds past: spine {spine}, neck {neck}, miss {miss}");
}

#[test]
fn a_candidate_must_pass_the_joint_stops_after_ik_and_blending() {
    use genos_math::joint_limit::{compose, JointTurn};
    use genos_scene::limits::PoseViolation;

    let body = Body::new();
    let skeleton = &body.skeleton;
    let names = BONES.map(|b| b.0.to_owned());
    let (mut cone, axes) = vertical(20.0, 30.0);
    cone.shape = LimitShape::Cone;
    let limits = Limits::bind(&names, |name| (name == "neck").then_some((cone, axes)), &[]);
    let mut pose = [JointTransform::IDENTITY; 4];
    // Each swing angle alone is legal. Together they are outside the cone.
    let turn = JointTurn { flex: 18.0, side: 18.0, twist: 0.0 };
    pose[2].rotation = compose(turn, axes);
    let rejected = limits.validate_pose(skeleton, &pose).expect_err("cone");
    assert!(matches!(&rejected, PoseViolation::OverRotation { bone, excess, .. } if bone == "neck" && (excess - 5.456).abs() < 0.001));
    assert!(rejected.to_string().contains("flex 18.000 [-20.0, 20.0]"));
    limits.clamp(skeleton, &mut pose);
    limits.validate_pose(skeleton, &pose).expect("on cone rim");
    pose[2].rotation = compose(JointTurn { twist: -35.0, ..JointTurn::default() }, axes);
    assert!(matches!(limits.validate_pose(skeleton, &pose), Err(PoseViolation::OverRotation { excess, .. }) if (excess - 5.0).abs() < 0.001));
    limits.clamp(skeleton, &mut pose);
    limits.validate_pose(skeleton, &pose).expect("on twist stop");
}

#[test]
fn invalid_transforms_cannot_pass_as_zero_excess() {
    use genos_scene::limits::PoseViolation;

    let body = Body::new();
    let skeleton = &body.skeleton;
    let limits = Limits::default();
    let mut pose = [JointTransform::IDENTITY; 4];
    assert!(matches!(limits.validate_pose(skeleton, &pose[..3]), Err(PoseViolation::SlotCount { .. })));
    for w in [0.0, f32::NAN, f32::INFINITY] {
        pose[2].rotation.w = w;
        assert!(matches!(limits.validate_pose(skeleton, &pose), Err(PoseViolation::InvalidTransform { bone }) if bone == "neck"));
    }
    pose[2].rotation = Quat::IDENTITY;
    pose[3].translation.y = f32::NAN;
    assert!(matches!(limits.validate_pose(skeleton, &pose), Err(PoseViolation::InvalidTransform { bone }) if bone == "head"));
}
