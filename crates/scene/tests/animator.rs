//! Layers over a base graph (animation plan, stage 1): a masked upper-body
//! layer leaves the bones outside its mask alone, a layer at weight 0 changes
//! nothing, and a layer blends in without a jump.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;

use genos_load::{Channel, ChannelPath, Clip, Interpolation};
use genos_scene::animator::{Animator, AnimatorDef};
use genos_scene::{AnimFrame, AnimQuality, AnimationSettings, JointTransform, PoseSource};

fn names() -> Vec<String> {
    ["pelvis", "spine", "chest"].map(str::to_owned).to_vec()
}

/// A turn about Z on every joint, from `from` to `to` degrees over one second.
fn swing(name: &str, from: f32, to: f32) -> Clip {
    let quat = |deg: f32| {
        let (s, c) = (deg.to_radians() * 0.5).sin_cos();
        [0.0, 0.0, s, c]
    };
    let channels = (0..3_u16)
        .map(|joint| {
            let mut values = quat(from).to_vec();
            values.extend(quat(to));
            Channel { joint, path: ChannelPath::Rotation, interpolation: Interpolation::Linear, times: vec![0.0, 1.0], values }
        })
        .collect();
    Clip { name: name.to_owned(), duration: 1.0, skin: 0, animation: 0, channels }
}

fn groups() -> BTreeMap<String, BTreeMap<String, f32>> {
    BTreeMap::from([("upper_body".to_owned(), BTreeMap::from([("spine".to_owned(), 0.3), ("chest".to_owned(), 1.0)]))])
}

const DOC: &str = r#"{"format":"genos-anim","version":1,
  "params":[{"name":"speed","default":1},{"name":"firing"}],
  "base":{"states":[{"name":"walk","clip":"walk"}]},
  "layers":[{"name":"upper","mask":"upper_body","mode":"override","weight":"firing","blend_in":BLEND,"blend_out":0.25,"restart":true,
             "graph":{"states":[{"name":"fire","clip":"fire"}]}}]}"#;

fn animator(blend_in: &str) -> Animator {
    let clips = ["walk", "fire"].map(str::to_owned);
    let def = AnimatorDef::parse(&DOC.replace("BLEND", blend_in), &clips).expect("parse");
    Animator::bind(def, &names(), &groups(), AnimationSettings::preset(AnimQuality::High)).expect("bind")
}

struct Source {
    clips: Vec<Clip>,
    rest_t: Vec<[f32; 3]>,
    rest_r: Vec<[f32; 4]>,
    rest_s: Vec<[f32; 3]>,
}

impl Source {
    fn new() -> Source {
        Source {
            clips: vec![swing("walk", 0.0, 30.0), swing("fire", 60.0, 90.0)],
            rest_t: vec![[0.0, 1.0, 0.0], [0.0, 0.2, 0.0], [0.0, 0.3, 0.0]],
            rest_r: vec![[0.0, 0.0, 0.0, 1.0]; 3],
            rest_s: vec![[1.0; 3]; 3],
        }
    }

    fn get(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest_t, rest_r: &self.rest_r, rest_s: &self.rest_s }
    }
}

fn frame(tick: u32) -> AnimFrame {
    AnimFrame { tick, distance_m: 1.0 }
}

fn angle(a: JointTransform, b: JointTransform) -> f32 {
    let dot = (a.rotation.x * b.rotation.x + a.rotation.y * b.rotation.y + a.rotation.z * b.rotation.z + a.rotation.w * b.rotation.w).abs().min(1.0);
    2.0 * dot.acos().to_degrees()
}

#[test]
fn bones_outside_the_mask_keep_the_base_pose_and_weight_zero_changes_nothing() {
    let source = Source::new();
    let mut base_only = animator("0");
    let mut layered = animator("0");
    layered.set("firing", 1.0).expect("firing");
    for tick in 0..90 {
        let base = base_only.tick(&source.get(), frame(tick)).to_vec();
        let pose = layered.tick(&source.get(), frame(tick)).to_vec();
        assert_eq!(pose[0], base[0], "tick {tick}: the pelvis is outside the mask and keeps the base pose bit for bit");
        if tick > 10 {
            assert!(angle(pose[2], base[2]) > 1.0, "tick {tick}: the chest plays the layer");
        }
    }
    assert_eq!(layered.layer_weights(), vec![("upper".to_owned(), 1.0, 1.0)]);
    let mut idle = animator("0");
    let mut base_only = animator("0");
    for tick in 0..30 {
        assert_eq!(idle.tick(&source.get(), frame(tick)), base_only.tick(&source.get(), frame(tick)), "a layer at weight 0 changes nothing");
    }
}

#[test]
fn a_layer_blends_in_and_out_over_its_times_without_a_jump() {
    let source = Source::new();
    let mut layered = animator("0.2");
    let mut previous = layered.tick(&source.get(), frame(0)).to_vec();
    layered.set("firing", 1.0).expect("firing");
    let mut worst = 0.0_f32;
    for tick in 1..60 {
        let pose = layered.tick(&source.get(), frame(tick)).to_vec();
        worst = worst.max(angle(pose[2], previous[2]));
        previous = pose;
        if tick == 6 {
            let (_, weight, _) = layered.layer_weights()[0].clone();
            assert!((weight - 0.5).abs() < 0.02, "half way through a 0.2 s blend-in the weight is 0.5: {weight}");
        }
    }
    assert!(worst < 6.0, "the chest turns at most {worst} degrees in one tick while the layer blends in");
    layered.set("firing", 0.0).expect("off");
    for tick in 60..80 {
        let _ = layered.tick(&source.get(), frame(tick));
    }
    assert_eq!(layered.layer_weights()[0].1, 0.0, "the layer is out after its 0.25 s blend-out");
}

#[test]
fn an_unknown_parameter_clip_or_bone_group_is_refused_by_name() {
    let clips = ["walk", "fire"].map(str::to_owned);
    let bad_param = DOC.replace("BLEND", "0").replace(r#""weight":"firing""#, r#""weight":"shooting""#);
    assert!(AnimatorDef::parse(&bad_param, &clips).expect_err("param").contains("unknown parameter shooting"));
    let bad_clip = DOC.replace("BLEND", "0").replace(r#""clip":"fire""#, r#""clip":"shoot""#);
    assert!(AnimatorDef::parse(&bad_clip, &clips).expect_err("clip").contains("unknown clip shoot"));
    let def = AnimatorDef::parse(&DOC.replace("BLEND", "0"), &clips).expect("parse");
    let refused = Animator::bind(def, &names(), &BTreeMap::new(), AnimationSettings::preset(AnimQuality::High)).expect_err("group");
    assert!(refused.contains("no bone group upper_body"), "{refused}");
    let mut fine = animator("0");
    assert!(fine.set("nope", 1.0).expect_err("name").contains("the parameters are speed, firing"));
}
