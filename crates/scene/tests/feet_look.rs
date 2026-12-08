//! Feet and head after the layers (animation plan stage 6): a leg follows
//! its clip's plant curve, the feet ease by real frame time, a foot turns to
//! the ground's normal, and the head looks where the aim points, each bone
//! within its limit.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;
use std::sync::Arc;

use genos_load::Clip;
use genos_scene::animator::{Animator, AnimatorDef};
use genos_scene::ik::world;
use genos_scene::{AnimFrame, AnimQuality, AnimationSettings, JointIndex, JointTransform, Mat4, PoseSource, Quat, Skeleton, SkeletonJoint, Vec3};

const BONES: [(&str, Option<u16>, [f32; 3]); 10] = [
    ("pelvis", None, [0.0, 1.0, 0.0]),
    ("thigh_l", Some(0), [0.1, 0.0, 0.0]),
    ("shin_l", Some(1), [0.0, -0.45, 0.03]),
    ("foot_l", Some(2), [0.0, -0.45, -0.03]),
    ("thigh_r", Some(0), [-0.1, 0.0, 0.0]),
    ("shin_r", Some(4), [0.0, -0.45, 0.03]),
    ("foot_r", Some(5), [0.0, -0.45, -0.03]),
    ("spine", Some(0), [0.0, 0.3, 0.0]),
    ("neck", Some(7), [0.0, 0.3, 0.0]),
    ("head", Some(8), [0.0, 0.12, 0.0]),
];

const DOC: &str = r#"{"format":"genos-anim","version":1,
  "params":[{"name":"speed","default":1},{"name":"move_angle"},{"name":"aim_yaw","min":-180,"max":180},{"name":"aim_pitch","min":-90,"max":90},{"name":"look","default":1}],
  "base":{"directional":{"angle":"move_angle","speed":"speed","samples":[[0, 1, "walk"]]}},
  "layers":[],
  "feet":{"pelvis":"pelvis","legs":[["thigh_l","shin_l","foot_l"],["thigh_r","shin_r","foot_r"]],"plant":["foot_l_plant","foot_r_plant"],"ease":EASE,"align":true},
  "look":{"bones":[{"bone":"neck","share":0.4,"limit":30},{"bone":"head","share":1,"limit":50}],"yaw":"aim_yaw","pitch":"aim_pitch","weight":"look"}}"#;

struct Body {
    skeleton: Skeleton,
    clips: Vec<Clip>,
    rest_t: Vec<[f32; 3]>,
    rest_r: Vec<[f32; 4]>,
    rest_s: Vec<[f32; 3]>,
}

impl Body {
    fn new() -> Body {
        let joints = BONES
            .iter()
            .map(|(name, parent, t)| SkeletonJoint { name: (*name).to_owned(), parent: parent.map(JointIndex::new), inverse_bind: Mat4::IDENTITY, rest: JointTransform::from_parts(*t, [0.0, 0.0, 0.0, 1.0], [1.0; 3]), ancestor: Mat4::IDENTITY })
            .collect();
        Body {
            skeleton: Skeleton::try_from_joints(joints).expect("body"),
            clips: vec![Clip { name: "walk".to_owned(), duration: 1.0, skin: 0, animation: 0, channels: Vec::new() }],
            rest_t: BONES.iter().map(|b| b.2).collect(),
            rest_r: vec![[0.0, 0.0, 0.0, 1.0]; BONES.len()],
            rest_s: vec![[1.0; 3]; BONES.len()],
        }
    }

    fn source(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest_t, rest_r: &self.rest_r, rest_s: &self.rest_s }
    }

    fn animator(&self, ease: f32) -> Animator {
        let def = AnimatorDef::parse(&DOC.replace("EASE", &ease.to_string()), &["walk".to_owned()]).expect("parse");
        let names: Vec<String> = BONES.iter().map(|b| b.0.to_owned()).collect();
        let mut animator = Animator::bind(def, &names, &BTreeMap::new(), AnimationSettings::preset(AnimQuality::High)).expect("bind");
        animator.set_skeleton(self.skeleton.clone());
        // The left foot is down for the first half of the cycle, the right for the second.
        animator.set_curve(0, "foot_l_plant", vec![(0.0, 1.0), (0.45, 1.0), (0.5, 0.0), (0.95, 0.0), (1.0, 1.0)]);
        animator.set_curve(0, "foot_r_plant", vec![(0.0, 0.0), (0.45, 0.0), (0.5, 1.0), (0.95, 1.0), (1.0, 0.0)]);
        animator
    }

    fn frames(&self, pose: &[JointTransform]) -> Vec<(Quat, Vec3)> {
        let mut out = Vec::new();
        world(&self.skeleton, pose, &mut out);
        out
    }
}

fn step(height: f32) -> genos_scene::animator::Ground {
    Arc::new(move |x: f32, _z: f32| Some(if x > 0.0 { height } else { 0.0 }))
}

fn frame(tick: u32) -> AnimFrame {
    AnimFrame { tick, distance_m: 1.0 }
}

#[test]
fn a_leg_stands_on_the_step_only_while_its_plant_curve_is_down() {
    let body = Body::new();
    let flat = body.frames(&body.rest_t.iter().map(|t| JointTransform::from_parts(*t, [0.0, 0.0, 0.0, 1.0], [1.0; 3])).collect::<Vec<_>>())[3].1.y;
    let mut animator = body.animator(0.0);
    animator.set_ground(Some(step(0.1)));
    let mut left = Vec::new();
    for tick in 0..60 {
        let pose = animator.tick(&body.source(), frame(tick)).to_vec();
        left.push((animator.plants()[0], body.frames(&pose)[3].1.y - flat));
    }
    let (plant, rise) = left[14];
    assert!(plant > 0.99 && (rise - 0.1).abs() < 0.01, "a quarter through the cycle the left foot is down, on the 10 cm step: plant {plant}, rise {rise}");
    let (plant, rise) = left[44];
    assert!(plant < 0.01 && rise.abs() < 0.01, "three quarters through it is lifted and keeps the clip's height: plant {plant}, rise {rise}");
}

#[test]
fn the_feet_ease_by_the_real_frame_time_and_hold_without_one() {
    let body = Body::new();
    let mut animator = body.animator(0.1);
    animator.set_ground(Some(step(0.1)));
    let ankle = |animator: &mut Animator, tick: u32| {
        let pose = animator.tick(&body.source(), frame(tick)).to_vec();
        body.frames(&pose)[3].1.y
    };
    let first = ankle(&mut animator, 0);
    animator.set_ground(Some(step(0.2)));
    let held = ankle(&mut animator, 1);
    assert!((held - first).abs() < 1e-4, "no frame time, no easing: {first} -> {held}");
    animator.set_frame_dt(0.05);
    let eased = ankle(&mut animator, 2);
    let want = 0.1 * (1.0 - (-0.5_f32).exp());
    assert!((eased - first - want).abs() < 0.005, "one 50 ms frame of a 0.1 s ease moves {want} m of the 0.1 m: moved {}", eased - first);
    let again = ankle(&mut animator, 3);
    assert!((again - eased).abs() < 1e-4, "the frame time is spent once, not on every tick of the frame");
}

#[test]
fn a_planted_foot_turns_to_the_slope() {
    let body = Body::new();
    let mut animator = body.animator(0.0);
    let slope = 20f32.to_radians();
    animator.set_ground(Some(Arc::new(move |_x: f32, z: f32| Some(z * slope.tan()))));
    let pose = animator.tick(&body.source(), frame(10)).to_vec();
    let foot = body.frames(&pose)[3].0;
    let up = foot.rotate(Vec3::new(0.0, 1.0, 0.0));
    let normal = Vec3::new(0.0, slope.cos(), -slope.sin());
    let off = (up.x * normal.x + up.y * normal.y + up.z * normal.z).clamp(-1.0, 1.0).acos().to_degrees();
    assert!(off < 1.0, "the planted left foot's up is the slope's normal within {off} degrees");
}

#[test]
fn the_head_looks_where_the_aim_points_each_bone_within_its_limit() {
    let body = Body::new();
    let yaw_of = |q: Quat| {
        let f = q.rotate(Vec3::new(0.0, 0.0, 1.0));
        f.x.atan2(f.z).to_degrees()
    };
    let mut animator = body.animator(0.0);
    animator.set("aim_yaw", 60.0).expect("yaw");
    let pose = animator.tick(&body.source(), frame(0)).to_vec();
    let frames = body.frames(&pose);
    assert!((yaw_of(frames[9].0) - 60.0).abs() < 1.0, "the head faces the aim: {}", yaw_of(frames[9].0));
    assert!((yaw_of(frames[8].0) - 24.0).abs() < 1.0, "the neck takes 40 % of it: {}", yaw_of(frames[8].0));
    animator.set("aim_yaw", 120.0).expect("yaw");
    let pose = animator.tick(&body.source(), frame(1)).to_vec();
    let frames = body.frames(&pose);
    assert!((yaw_of(frames[8].0) - 30.0).abs() < 1.0, "the neck stops at its 30 degree limit: {}", yaw_of(frames[8].0));
    assert!((yaw_of(frames[9].0) - 80.0).abs() < 1.0, "the head turns its 50 more and no further: {}", yaw_of(frames[9].0));
    animator.set("aim_yaw", 0.0).expect("yaw");
    animator.set("aim_pitch", 30.0).expect("pitch");
    let pose = animator.tick(&body.source(), frame(2)).to_vec();
    let up = body.frames(&pose)[9].0.rotate(Vec3::new(0.0, 0.0, 1.0));
    assert!((up.y.asin().to_degrees() - 30.0).abs() < 1.0, "pitch up raises the head's forward: {}", up.y.asin().to_degrees());
    animator.set("look", 0.0).expect("look off");
    let pose = animator.tick(&body.source(), frame(3)).to_vec();
    assert!(yaw_of(body.frames(&pose)[9].0).abs() < 1e-3 && body.frames(&pose)[9].0.rotate(Vec3::new(0.0, 0.0, 1.0)).y.abs() < 1e-3, "look 0 leaves the head as the clip has it");
}
