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

/// A seamless one-second loop about Z on every joint: `base`, `base + 10`, `base`.
fn cycle(name: &str, base: f32) -> Clip {
    let mut clip = swing(name, base, base + 10.0);
    for channel in &mut clip.channels {
        channel.times = vec![0.0, 0.5, 1.0];
        let first: Vec<f32> = channel.values[..4].to_vec();
        channel.values.extend(first);
    }
    clip
}

/// Eight walk clips, one per direction: each turns the pelvis to its own angle, so a pose names its blend.
fn directional_source() -> (Source, Vec<String>) {
    let mut source = Source::new();
    let mut names = Vec::new();
    source.clips.clear();
    for (i, dir) in ["f", "fl", "l", "bl", "b", "br", "r", "fr"].iter().enumerate() {
        let base = f32::from(u8::try_from(i).unwrap_or(0)) * 45.0;
        source.clips.push(cycle(&format!("walk_{dir}"), base));
        names.push(format!("walk_{dir}"));
    }
    source.clips.push(swing("idle", 0.0, 0.0));
    names.push("idle".to_owned());
    (source, names)
}

fn directional() -> Animator {
    let (_, clips) = directional_source();
    let samples: Vec<String> = ["f", "fl", "l", "bl", "b", "br", "r", "fr"].iter().enumerate().map(|(i, d)| format!(r#"[{}, 1.4, "walk_{d}"]"#, i * 45)).collect();
    let doc = format!(
        r#"{{"format":"genos-anim","version":1,"params":[{{"name":"speed","default":1.4}},{{"name":"move_angle"}}],
           "base":{{"directional":{{"angle":"move_angle","speed":"speed","samples":[[0, 0, "idle"],{}]}}}},"layers":[]}}"#,
        samples.join(",")
    );
    let def = AnimatorDef::parse(&doc, &clips).expect("parse");
    Animator::bind(def, &names(), &groups(), AnimationSettings::preset(AnimQuality::High)).expect("bind")
}

#[test]
fn a_full_turn_of_the_movement_angle_blends_neighbours_in_step_without_a_jump() {
    let (source, _) = directional_source();
    let mut animator = directional();
    animator.set("move_angle", 22.5).expect("angle");
    let _ = animator.tick(&source.get(), frame(0));
    let (_, active) = animator.locomotion();
    let weights: Vec<(u16, f32)> = active.iter().copied().filter(|(_, w)| *w > 0.0).collect();
    assert_eq!(weights.len(), 2, "between forward and forward-left only those two play: {active:?}");
    assert!(weights.iter().all(|(_, w)| (w - 0.5).abs() < 1e-4), "half way they weigh half each: {active:?}");
    let mut previous = animator.pose().to_vec();
    let mut worst = 0.0_f32;
    for tick in 1..=720 {
        // A full turn and a half over 12 seconds, through the -180/180 seam.
        animator.set("move_angle", f32::from(u16::try_from(tick).unwrap_or(0)) * 0.75 - 180.0).expect("angle");
        let pose = animator.tick(&source.get(), frame(tick)).to_vec();
        if tick > 1 {
            worst = worst.max(angle(pose[0], previous[0]));
        }
        previous = pose;
    }
    assert!(worst < 2.0, "the pelvis turns at most {worst} degrees in one tick across the whole turn");
    animator.set("speed", 0.7).expect("speed");
    let _ = animator.tick(&source.get(), frame(721));
    let (phase, active) = animator.locomotion();
    let total: f32 = active.iter().map(|(_, w)| w).sum();
    assert!((total - 1.0).abs() < 1e-4 && (0.0..1.0).contains(&phase), "half way to walking speed, idle and the walk share the weight on one phase: {active:?} {phase}");
}

#[test]
fn quick_side_steps_of_their_own_length_blend_through_a_full_turn_without_a_jump() {
    let (mut source, _) = directional_source();
    // walk_l and walk_r (clips 2 and 6) take 0.55 s, the others 1 s: one normalized phase keeps them in step.
    for index in [2, 6] {
        let clip = &mut source.clips[index];
        clip.duration = 0.55;
        for channel in &mut clip.channels {
            channel.times.iter_mut().for_each(|t| *t *= 0.55);
        }
    }
    let mut animator = directional();
    animator.set("move_angle", -180.0).expect("angle");
    let mut previous = animator.tick(&source.get(), frame(0)).to_vec();
    let mut worst = 0.0_f32;
    let mut phase_step = 0.0_f32;
    let mut last_phase = animator.locomotion().0;
    for tick in 1..=720 {
        animator.set("move_angle", f32::from(u16::try_from(tick).unwrap_or(0)) * 0.75 - 180.0).expect("angle");
        let pose = animator.tick(&source.get(), frame(tick)).to_vec();
        worst = worst.max(angle(pose[0], previous[0]));
        let phase = animator.locomotion().0;
        phase_step = phase_step.max((phase - last_phase).rem_euclid(1.0));
        last_phase = phase;
        previous = pose;
    }
    assert!(worst < 2.0, "the pelvis turns at most {worst} degrees in one tick through f, l, b and r and the seam");
    assert!(phase_step < 1.0 / (60.0 * 0.55) + 1e-3, "the phase never steps more than a 0.55 s clip's tick ({phase_step})");
}

/// The clips with weight now, by name, in name order.
fn playing(animator: &Animator, clips: &[String]) -> Vec<(String, f32)> {
    let (_, active) = animator.locomotion();
    let mut out: Vec<(String, f32)> = Vec::new();
    for (clip, weight) in active.iter().filter(|(_, w)| *w > 1e-4) {
        let name = clips[usize::from(*clip)].clone();
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 += weight,
            None => out.push((name, *weight)),
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn each_direction_blends_at_its_own_speed_and_a_slow_side_step_never_mixes_left_with_right() {
    let (source, clips) = directional_source();
    // A side-step is slower than a forward walk: forward 1.4, diagonals 1.2, sideways 0.9, back 1.1.
    let speeds = [1.4, 1.2, 0.9, 1.1, 1.1, 1.1, 0.9, 1.2];
    let samples: Vec<String> = ["f", "fl", "l", "bl", "b", "br", "r", "fr"].iter().zip(speeds).enumerate().map(|(i, (d, s))| format!(r#"[{}, {s}, "walk_{d}"]"#, i * 45)).collect();
    let doc = format!(
        r#"{{"format":"genos-anim","version":1,"params":[{{"name":"speed","default":1.4}},{{"name":"move_angle"}}],
           "base":{{"directional":{{"angle":"move_angle","speed":"speed","samples":[[0, 0, "idle"],{}]}}}},"layers":[]}}"#,
        samples.join(",")
    );
    let def = AnimatorDef::parse(&doc, &clips).expect("parse");
    let mut animator = Animator::bind(def, &names(), &groups(), AnimationSettings::preset(AnimQuality::High)).expect("bind");
    let mut at = |angle: f32, speed: f32, tick: u32| -> Vec<(String, f32)> {
        animator.set("move_angle", angle).expect("angle");
        animator.set("speed", speed).expect("speed");
        let _ = animator.tick(&source.get(), frame(tick));
        playing(&animator, &clips)
    };
    let close = |got: &[(String, f32)], want: &[(&str, f32)]| got.len() == want.len() && got.iter().zip(want).all(|((n, w), (m, v))| n == m && (w - v).abs() < 1e-3);
    let side = at(90.0, 0.9, 0);
    assert!(close(&side, &[("walk_l", 1.0)]), "sideways at the side-step's own speed plays the side-step alone: {side:?}");
    let between = at(67.5, 1.05, 1);
    assert!(close(&between, &[("walk_fl", 0.5), ("walk_l", 0.5)]), "half way between the diagonal (1.2) and the side (0.9), at their mean speed, the two share: {between:?}");
    let forward = at(0.0, 0.7, 2);
    assert!(close(&forward, &[("idle", 0.5), ("walk_f", 0.5)]), "forward at half the forward walk's speed is half idle: {forward:?}");
    let slow_side = at(-90.0, 0.45, 3);
    assert!(close(&slow_side, &[("idle", 0.5), ("walk_r", 0.5)]), "right at half the side-step's speed is half idle: {slow_side:?}");
}
