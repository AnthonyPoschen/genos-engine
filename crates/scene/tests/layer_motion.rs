//! How an upper-body layer moves (soldier v2 A3): a smooth layer eases in
//! and out with no velocity step, an anchored layer holds its bone's turn in
//! the root's frame whatever the base does below it, a one-shot state hands
//! over to the next state when its time is up (a re-grip, then the carry),
//! and an off-hand IK gives way to a reload layer.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;

use genos_load::{Channel, ChannelPath, Clip, Interpolation};
use genos_scene::animator::{Animator, AnimatorDef};
use genos_scene::ik::world;
use genos_scene::{AnimFrame, AnimQuality, AnimationSettings, JointIndex, JointTransform, Mat4, PoseSource, Quat, Skeleton, SkeletonJoint, Vec3};

const BONES: [(&str, Option<u16>, [f32; 3]); 6] = [
    ("pelvis", None, [0.0, 1.0, 0.0]),
    ("spine", Some(0), [0.0, 0.2, 0.0]),
    ("chest", Some(1), [0.0, 0.2, 0.0]),
    ("upper_arm_l", Some(2), [0.2, 0.1, 0.0]),
    ("forearm_l", Some(3), [0.0, -0.3, 0.0]),
    ("hand_l", Some(4), [0.0, -0.25, 0.0]),
];

fn quat(axis: [f32; 3], deg: f32) -> [f32; 4] {
    let (s, c) = (deg.to_radians() * 0.5).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// A clip that turns `joint` about `axis` from `from` to `to` degrees over `seconds`.
fn turn(name: &str, joint: u16, axis: [f32; 3], from: f32, to: f32, seconds: f32) -> Clip {
    let mut values = quat(axis, from).to_vec();
    values.extend(quat(axis, to));
    let channels = vec![Channel { joint, path: ChannelPath::Rotation, interpolation: Interpolation::Linear, times: vec![0.0, seconds], values }];
    Clip { name: name.to_owned(), duration: seconds, skin: 0, animation: 0, channels }
}

struct Body {
    skeleton: Skeleton,
    clips: Vec<Clip>,
    rest_t: Vec<[f32; 3]>,
    rest_r: Vec<[f32; 4]>,
    rest_s: Vec<[f32; 3]>,
}

const CLIPS: [&str; 5] = ["walk", "aim", "regrip", "carry", "reload"];

impl Body {
    fn new() -> Body {
        let joints = BONES
            .iter()
            .map(|(name, parent, t)| SkeletonJoint { name: (*name).to_owned(), parent: parent.map(JointIndex::new), inverse_bind: Mat4::IDENTITY, rest: JointTransform::from_parts(*t, [0.0, 0.0, 0.0, 1.0], [1.0; 3]), ancestor: Mat4::IDENTITY })
            .collect();
        Body {
            skeleton: Skeleton::try_from_joints(joints).expect("body"),
            clips: vec![
                // The walk yaws the pelvis 0 to 40 degrees: a diagonal's hips.
                turn("walk", 0, [0.0, 1.0, 0.0], 0.0, 40.0, 1.0),
                // The aim pitches the chest 20 degrees.
                turn("aim", 2, [1.0, 0.0, 0.0], 20.0, 20.0, 1.0),
                turn("regrip", 3, [0.0, 0.0, 1.0], 0.0, 60.0, 0.5),
                turn("carry", 3, [0.0, 0.0, 1.0], 60.0, 60.0, 1.0),
                turn("reload", 3, [0.0, 0.0, 1.0], 0.0, 0.0, 1.0),
            ],
            rest_t: BONES.iter().map(|b| b.2).collect(),
            rest_r: vec![[0.0, 0.0, 0.0, 1.0]; BONES.len()],
            rest_s: vec![[1.0; 3]; BONES.len()],
        }
    }

    fn source(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest_t, rest_r: &self.rest_r, rest_s: &self.rest_s }
    }

    fn animator(&self, doc: &str) -> Animator {
        let def = AnimatorDef::parse(doc, &CLIPS.map(str::to_owned)).expect("parse");
        let names: Vec<String> = BONES.iter().map(|b| b.0.to_owned()).collect();
        let groups = BTreeMap::from([("upper_body".to_owned(), BTreeMap::from([("spine".to_owned(), 0.3), ("chest".to_owned(), 0.7), ("upper_arm_l".to_owned(), 1.0), ("forearm_l".to_owned(), 1.0), ("hand_l".to_owned(), 1.0)]))]);
        let mut animator = Animator::bind(def, &names, &groups, AnimationSettings::preset(AnimQuality::High)).expect("bind");
        animator.set_skeleton(self.skeleton.clone());
        animator
    }

    fn frames(&self, pose: &[JointTransform]) -> Vec<(Quat, Vec3)> {
        let mut out = Vec::new();
        world(&self.skeleton, pose, &mut out);
        out
    }
}

fn angle(a: Quat, b: Quat) -> f32 {
    let dot = (a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w).abs().min(1.0);
    2.0 * dot.acos().to_degrees()
}

fn frame(tick: u32) -> AnimFrame {
    AnimFrame { tick, distance_m: 1.0 }
}

fn doc(layer: &str, ik: &str) -> String {
    format!(
        r#"{{"format":"genos-anim","version":1,
  "params":[{{"name":"aiming"}},{{"name":"hold","default":1}},{{"name":"reloading"}}],
  "base":{{"states":[{{"name":"walk","clip":"walk"}}]}},
  "layers":[{layer}],
  "ik":[{ik}]}}"#
    )
}

const AIM: &str = r#"{"name":"aim","mask":"upper_body","mode":"override","weight":"aiming","blend_in":0.25,"blend_out":0.25,"ease":"smooth","anchor":"chest","graph":{"states":[{"name":"aim","clip":"aim"}]}}"#;

#[test]
fn a_smooth_layer_starts_and_stops_at_rest_and_reaches_full_weight_in_its_blend_time() {
    let body = Body::new();
    let mut animator = body.animator(&doc(AIM, ""));
    animator.set("aiming", 1.0).expect("aiming");
    let weights: Vec<f32> = (0..20).map(|tick| {
        let _ = animator.tick(&body.source(), frame(tick));
        animator.layer_weights()[0].1
    }).collect();
    // A linear 0.25 s blend moves 1/15 a tick from the first tick; the smooth one starts near rest.
    assert!(weights[0] < 0.02, "first tick {weights:?}");
    assert!((weights[14] - 1.0).abs() < 1e-4, "full at 0.25 s: {weights:?}");
    let speeds: Vec<f32> = weights.windows(2).map(|w| w[1] - w[0]).collect();
    let kick = speeds.windows(2).map(|s| (s[1] - s[0]).abs()).fold(0.0_f32, f32::max);
    let top = speeds.iter().copied().fold(0.0_f32, f32::max);
    assert!(kick < 0.35 * top, "the weight's speed changes by at most {kick} a tick against a top speed of {top}");
}

#[test]
fn an_anchored_layer_holds_the_chest_in_the_root_frame_while_the_base_turns_the_pelvis() {
    let body = Body::new();
    let unanchored = AIM.replace(r#","anchor":"chest""#, "");
    for (text, anchored) in [(doc(AIM, ""), true), (doc(&unanchored, ""), false)] {
        let mut animator = body.animator(&text);
        animator.set("aiming", 1.0).expect("aiming");
        let want = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 20.0_f32.to_radians());
        let mut worst = 0.0_f32;
        for tick in 0..55 {
            let frames = body.frames(animator.tick(&body.source(), frame(tick)));
            if tick >= 20 {
                worst = worst.max(angle(frames[2].0, want));
            }
        }
        if anchored {
            assert!(worst < 0.05, "the anchored chest is {worst} degrees off the aim clip's turn while the pelvis yaws up to 36 degrees");
        } else {
            assert!(worst > 10.0, "without the anchor the chest turns with the pelvis: {worst}");
        }
    }
}

#[test]
fn a_one_shot_state_hands_over_when_its_time_is_up_and_plays_again_on_reentry() {
    let body = Body::new();
    let carry = r#"{"name":"carry","mask":"upper_body","mode":"override","weight":"hold","blend_in":0.3,"blend_out":0.3,"ease":"smooth","restart":true,
        "graph":{"states":[{"name":"regrip","clip":"regrip"},{"name":"carry","clip":"carry"}],"transitions":[{"from":"regrip","to":"carry","after":0.5}]}}"#;
    let mut animator = body.animator(&doc(carry, ""));
    let state = |a: &Animator| a.states().into_iter().find(|(layer, _)| layer == "carry").map_or_else(String::new, |(_, s)| s);
    for tick in 0..20 {
        let _ = animator.tick(&body.source(), frame(tick));
    }
    assert_eq!(state(&animator), "regrip", "the re-grip plays first");
    for tick in 20..40 {
        let _ = animator.tick(&body.source(), frame(tick));
    }
    assert_eq!(state(&animator), "carry", "and hands over to the carry after 0.5 s");
    animator.set("hold", 0.0).expect("hold");
    for tick in 40..80 {
        let _ = animator.tick(&body.source(), frame(tick));
    }
    animator.set("hold", 1.0).expect("hold");
    let _ = animator.tick(&body.source(), frame(80));
    assert_eq!(state(&animator), "regrip", "a hold that comes back plays the re-grip again");
    let refused = AnimatorDef::parse(&doc("", r#"{"name":"off_hand","chain":["upper_arm_l","forearm_l","hand_l"],"target":"grip","yield_to":["nothing"]}"#), &CLIPS.map(str::to_owned));
    assert!(refused.is_err_and(|e| e.contains("nothing")), "an IK that yields to an unknown layer is refused by name");
}

#[test]
fn a_look_and_an_anchor_name_what_they_give_way_to() {
    let clips = CLIPS.map(str::to_owned);
    let with_look = |look: &str| {
        let base = doc(AIM, "");
        format!("{},\"look\":{look}}}", base.trim_end().strip_suffix('}').expect("a document"))
    };
    let ok = AnimatorDef::parse(&with_look(r#"{"bones":[{"bone":"neck"}],"yaw":"aiming","pitch":"aiming","weight":"hold","yield_to":["aim"]}"#), &clips);
    assert!(ok.is_ok_and(|d| d.look.is_some_and(|l| l.yield_to == ["aim"])), "a look gives way to the aim layer");
    let refused = AnimatorDef::parse(&with_look(r#"{"bones":[{"bone":"neck"}],"yaw":"aiming","pitch":"aiming","yield_to":["nothing"]}"#), &clips);
    assert!(refused.is_err_and(|e| e.contains("nothing")), "a look that yields to an unknown layer is refused by name");
    let anchored = AIM.replace(r#""anchor":"chest""#, r#""anchor":"chest","anchor_yield":["crouch"]"#);
    let refused = AnimatorDef::parse(&doc(&anchored, ""), &clips);
    assert!(refused.is_err_and(|e| e.contains("crouch")), "an anchor that yields to a stance the animator does not have is refused by name");
}

#[test]
fn an_off_hand_ik_gives_way_to_a_reload_layer() {
    let body = Body::new();
    let reload = r#"{"name":"reload","mask":"upper_body","mode":"override","weight":"reloading","blend_in":0.1,"blend_out":0.1,"graph":{"states":[{"name":"reload","clip":"reload"}]}}"#;
    let ik = r#"{"name":"off_hand","chain":["upper_arm_l","forearm_l","hand_l"],"target":"grip","weight":"hold","yield_to":["reload"]}"#;
    let mut animator = body.animator(&doc(reload, ik));
    // The grip is ahead of the chest, out of the arm's rest line: an offset from the chest's rest head.
    let offset = Vec3::new(0.0, -0.1, 0.35);
    animator.set_socket("grip", 2, offset);
    let hand = |a: &mut Animator, t: u32| body.frames(a.tick(&body.source(), frame(t)))[5].1;
    let target = |a: &Animator| {
        let frames = body.frames(a.pose());
        frames[2].1 + frames[2].0.rotate(offset)
    };
    let at = hand(&mut animator, 0);
    let miss = (at - target(&animator)).length();
    assert!(miss < 0.01, "the IK holds the hand on the grip: {miss} m");
    animator.set("reloading", 1.0).expect("reload");
    let mut last = Vec3::ZERO;
    for tick in 1..20 {
        last = hand(&mut animator, tick);
    }
    let away = (last - target(&animator)).length();
    assert!(away > 0.1, "while the reload plays the hand leaves the grip: {away} m");
}
