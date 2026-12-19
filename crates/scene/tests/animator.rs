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

/// The directional source plus a crouch set (`crouch_*`, each 20 degrees past
/// its walk), a crouch idle, an aim idle and two one-second turns.
fn stance_source() -> (Source, Vec<String>) {
    let (mut source, mut names) = directional_source();
    for (i, dir) in ["f", "fl", "l", "bl", "b", "br", "r", "fr"].iter().enumerate() {
        let base = f32::from(u8::try_from(i).unwrap_or(0)) * 45.0 + 20.0;
        let mut clip = cycle(&format!("crouch_{dir}"), base);
        clip.duration = 1.2;
        for channel in &mut clip.channels {
            channel.times.iter_mut().for_each(|t| *t *= 1.2);
        }
        source.clips.push(clip);
        names.push(format!("crouch_{dir}"));
    }
    for (name, from, to) in [("crouch_idle", -20.0, -20.0), ("aim_idle", -40.0, -40.0), ("turn_l", 0.0, 60.0), ("turn_r", 0.0, -60.0)] {
        let mut clip = swing(name, from, to);
        // A turn holds still for its first quarter second, as a real one starts slowly.
        for channel in &mut clip.channels {
            channel.times = vec![0.0, 0.25, 1.0];
            let first: Vec<f32> = channel.values[..4].to_vec();
            channel.values.splice(4..4, first);
        }
        source.clips.push(clip);
        names.push(name.to_owned());
    }
    (source, names)
}

fn stance_animator(clips: &[String]) -> Animator {
    let walk: Vec<String> = ["f", "fl", "l", "bl", "b", "br", "r", "fr"].iter().enumerate().map(|(i, d)| format!(r#"[{}, 1.4, "walk_{d}"]"#, i * 45)).collect();
    let crouch: Vec<String> = ["f", "fl", "l", "bl", "b", "br", "r", "fr"].iter().enumerate().map(|(i, d)| format!(r#"[{}, 1.0, "crouch_{d}"]"#, i * 45)).collect();
    let doc = format!(
        r#"{{"format":"genos-anim","version":1,"params":[{{"name":"speed","default":1.0}},{{"name":"move_angle"}},{{"name":"crouch"}},{{"name":"aiming"}},{{"name":"turn","min":-180,"max":180}}],
           "base":{{"directional":{{"angle":"move_angle","speed":"speed","samples":[[0, 0, "idle"],{}],
             "stances":[{{"name":"aim","weight":"aiming","blend_in":0.2,"blend_out":0.2,"samples":[[0, 0, "aim_idle"]]}},
                        {{"name":"crouch","weight":"crouch","blend_in":0.25,"blend_out":0.25,"samples":[[0, 0, "crouch_idle"],{}]}}]}}}},
           "turn":{{"angle":"turn","speed":"speed","threshold":70,"still":0.2,"left":"turn_l","right":"turn_r","yaw":90,"blend_in":0.1}},
           "layers":[]}}"#,
        walk.join(","),
        crouch.join(",")
    );
    let def = AnimatorDef::parse(&doc, clips).expect("parse");
    Animator::bind(def, &names(), &groups(), AnimationSettings::preset(AnimQuality::High)).expect("bind")
}

#[test]
fn a_crouch_set_blends_over_the_walk_by_its_weight_on_one_phase_without_a_jump() {
    let (source, clips) = stance_source();
    let mut animator = stance_animator(&clips);
    let mut previous = animator.tick(&source.get(), frame(0)).to_vec();
    animator.set("crouch", 1.0).expect("crouch");
    let mut worst = 0.0_f32;
    let mut half = Vec::new();
    for tick in 1..=60 {
        let pose = animator.tick(&source.get(), frame(tick)).to_vec();
        worst = worst.max(angle(pose[0], previous[0]));
        previous = pose;
        if tick == 8 {
            half = playing(&animator, &clips);
        }
    }
    let crouched = playing(&animator, &clips);
    assert!(worst < 2.0, "the pelvis turns at most {worst} degrees a tick while the crouch blends in");
    assert!(crouched.len() == 1 && crouched[0].0 == "crouch_f" && (crouched[0].1 - 1.0).abs() < 1e-4, "after the blend-in only the crouch walk plays: {crouched:?}");
    let crouch = half.iter().find(|(n, _)| n == "crouch_f").map_or(0.0, |w| w.1);
    let total: f32 = half.iter().map(|w| w.1).sum();
    assert!((crouch - 8.0 / 15.0).abs() < 1e-3 && (total - 1.0).abs() < 1e-3, "8 ticks into a 0.25 s blend the crouch has 8/15 of the weight, the walk set the rest: {half:?}");
}

#[test]
fn an_aim_stance_with_only_a_still_sample_changes_the_stand_and_walks_with_the_base() {
    let (source, clips) = stance_source();
    let mut animator = stance_animator(&clips);
    animator.set("aiming", 1.0).expect("aiming");
    animator.set("speed", 0.0).expect("speed");
    for tick in 0..30 {
        let _ = animator.tick(&source.get(), frame(tick));
    }
    assert_eq!(playing(&animator, &clips), vec![("aim_idle".to_owned(), 1.0)], "standing and aiming plays the aim stance");
    animator.set("speed", 1.4).expect("speed");
    let _ = animator.tick(&source.get(), frame(30));
    assert_eq!(playing(&animator, &clips), vec![("walk_f".to_owned(), 1.0)], "walking and aiming plays the base walk");
}

#[test]
fn the_phase_moves_so_the_blended_stride_matches_the_speed() {
    let (mut source, clips) = directional_source();
    // walk_l takes 0.55 s at 0.8 m/s, walk_f 1 s at 1.4 m/s.
    let clip = &mut source.clips[2];
    clip.duration = 0.55;
    for channel in &mut clip.channels {
        channel.times.iter_mut().for_each(|t| *t *= 0.55);
    }
    let samples: Vec<String> = ["f", "fl", "l", "bl", "b", "br", "r", "fr"].iter().zip([1.4, 1.1, 0.8, 1.1, 1.4, 1.1, 0.8, 1.1]).enumerate().map(|(i, (d, s))| format!(r#"[{}, {s}, "walk_{d}"]"#, i * 45)).collect();
    let doc = format!(
        r#"{{"format":"genos-anim","version":1,"params":[{{"name":"speed"}},{{"name":"move_angle","min":-180,"max":180}}],
           "base":{{"directional":{{"angle":"move_angle","speed":"speed","samples":[[0, 0, "idle"],{}]}}}},"layers":[]}}"#,
        samples.join(",")
    );
    let def = AnimatorDef::parse(&doc, &clips).expect("parse");
    let mut animator = Animator::bind(def, &names(), &groups(), AnimationSettings::preset(AnimQuality::High)).expect("bind");
    let mut rate = |angle: f32, speed: f32, tick: u32| -> f32 {
        animator.set("move_angle", angle).expect("angle");
        animator.set("speed", speed).expect("speed");
        let before = animator.locomotion().0;
        let _ = animator.tick(&source.get(), frame(tick));
        (animator.locomotion().0 - before).rem_euclid(1.0) * 60.0
    };
    let forward_half = rate(0.0, 0.7, 0);
    assert!((forward_half - 1.0).abs() < 1e-3, "half idle, half walk at 0.7 m/s: the walk's 1.4 m stride at half weight is 0.7 m, one cycle a second ({forward_half})");
    let between = rate(67.5, 0.95, 1);
    // Half each: the diagonal's 1.1 m stride and the side-step's 0.44 m. Slerped joint turns keep a swing's size, so the lengths add.
    let want = 0.95 / (0.5 * 1.1 + 0.5 * 0.44);
    assert!((between - want).abs() < 1e-3, "between the diagonal and the side-step the cycles per second are the speed over the blended stride: {between} against {want}");
    let still = rate(0.0, 0.0, 2);
    assert!(still.abs() < 1e-6, "standing, the phase holds: the stand plays on its own clock ({still})");
}

#[test]
fn a_turn_in_place_plays_once_past_the_threshold_and_gives_the_host_its_yaw() {
    let (source, clips) = stance_source();
    let mut animator = stance_animator(&clips);
    animator.set("speed", 0.0).expect("speed");
    animator.set("turn", 60.0).expect("turn");
    for tick in 0..10 {
        let _ = animator.tick(&source.get(), frame(tick));
    }
    assert!(animator.turning().is_none(), "a 60 degree error is under the 70 degree threshold");
    animator.set("turn", 80.0).expect("turn");
    let mut previous = animator.tick(&source.get(), frame(10)).to_vec();
    assert!(animator.turning().is_some_and(|(c, _)| clips[usize::from(c)] == "turn_l"), "an 80 degree error to the left starts the left turn");
    let mut worst = 0.0_f32;
    let mut yaw = 0.0;
    let mut ended = None;
    for tick in 11..=80 {
        let pose = animator.tick(&source.get(), frame(tick)).to_vec();
        let taken = animator.take_turn();
        if taken != 0.0 {
            yaw += taken;
            ended = Some(tick);
            animator.set("turn", 80.0 - taken).expect("the host lowers the error");
        }
        if ended != Some(tick) {
            worst = worst.max(angle(pose[0], previous[0]));
        }
        previous = pose;
    }
    assert!((yaw - 90.0).abs() < 1e-4, "the turn gives the host 90 degrees once: {yaw}");
    assert!(ended.is_some_and(|t| (69..=71).contains(&t)), "the one-second clip ends about 60 ticks after it starts: {ended:?}");
    assert!(worst < 2.0, "the pelvis turns at most {worst} degrees a tick as the turn blends in and plays");
    assert!(animator.turning().is_none(), "a -10 degree error starts no turn");
    animator.set("turn", -100.0).expect("turn");
    let _ = animator.tick(&source.get(), frame(81));
    assert!(animator.turning().is_some_and(|(c, _)| clips[usize::from(c)] == "turn_r"), "a 100 degree error to the right starts the right turn");
    animator.set("speed", 1.0).expect("speed");
    for tick in 82..100 {
        let _ = animator.tick(&source.get(), frame(tick));
    }
    assert!(animator.turning().is_none() && animator.take_turn() == 0.0, "moving stops a turn, and it gives no yaw");
}

const ACTION_DOC: &str = r#"{"format":"genos-anim","version":1,
  "params":[{"name":"speed","default":1}],
  "base":{"states":[{"name":"walk","clip":"walk"}]},
  "layers":[{"name":"action","mask":"upper_body","mode":"override","weight":1,"one_shot":true,"blend_in":0.25,"blend_out":0.25,"ease":"smooth",
             "graph":{"states":[{"name":"rack","clip":"fire"}]}}]}"#;

#[test]
fn a_one_shot_layer_plays_its_state_once_when_asked_and_blends_out_before_the_clip_ends() {
    let clips = ["walk", "fire"].map(str::to_owned);
    let def = AnimatorDef::parse(ACTION_DOC, &clips).expect("parse");
    let mut a = Animator::bind(def, &names(), &groups(), AnimationSettings::preset(AnimQuality::High)).expect("bind");
    let source = Source::new();
    let weight = |a: &Animator| a.layer_weights()[0].1;
    for tick in 0..30 {
        let _ = a.tick(&source.get(), frame(tick));
    }
    assert!(weight(&a) <= 0.0 && a.playing("action").is_none(), "nothing plays until asked");
    assert!(a.play("action", "nope").is_err() && a.play("walk", "rack").is_err());
    a.play("action", "rack").expect("play");
    assert!(a.busy("action"));
    let _ = a.tick(&source.get(), frame(30));
    let (state, _, time) = a.playing("action").expect("playing");
    assert_eq!((state.as_str(), time), ("rack", 0.0), "the clip starts on the tick of the call's next tick");
    let mut peak = 0.0_f32;
    let mut ended = None;
    for tick in 31..120 {
        let _ = a.tick(&source.get(), frame(tick));
        peak = peak.max(weight(&a));
        if ended.is_none() && a.playing("action").is_none() {
            ended = Some(tick);
        }
    }
    assert!((peak - 1.0).abs() < 1e-6, "full weight in the middle");
    assert_eq!(ended, Some(90), "it ends when the one-second clip does");
    assert!(weight(&a) <= 0.0 && !a.busy("action"), "and stays off");
}

#[test]
fn gait_speed_changes_preserve_phase_and_leave_the_weapon_on_sim_time() {
    let source = Source::new();
    let mut gait = animator("0");
    let mut reference = animator("0");
    let mut weapon = animator("0");
    gait.set("firing", 1.0).expect("firing");
    weapon.set("firing", 1.0).expect("firing");

    // Half a tick remains through the pause and contributes to the next step.
    for (tick, rate, base) in [
        (0, 1.0, 0), (1, 0.5, 0), (2, 0.5, 1), (3, 0.5, 1),
        (4, 0.0, 1), (5, 1.5, 3), (6, 2.0, 5), (7, 1.0, 6),
        (8, 9.0, 10), (9, -1.0, 10), (10, f32::NAN, 11),
    ] {
        gait.set_base_rate(rate);
        let pose = gait.tick(&source.get(), frame(tick));
        assert_eq!(pose[0], reference.tick(&source.get(), frame(base))[0], "pelvis at {tick}");
        assert_eq!(pose[2], weapon.tick(&source.get(), frame(tick))[2], "chest at {tick}");
    }
}

#[test]
fn shared_walk_samples_keep_independent_phase_and_weapon_time() {
    let source = Source::new();
    let shared = genos_scene::SharedPoses::new(source.clips, source.rest_t, source.rest_r, source.rest_s);
    let mut walker = animator("0");
    let mut firing = animator("0");
    firing.set_base_rate(0.5);
    firing.set("firing", 1.).expect("firing");
    let mut reference = firing.clone();
    for tick in 0..=60 {
        walker.tick_shared(&shared, frame(tick));
        let expected = reference.tick(&shared.source(), frame(tick));
        let actual = firing.tick_shared(&shared, frame(tick));
        assert_eq!(actual, expected);
    }
    assert_ne!(walker.pose()[0], firing.pose()[0]);
    assert_ne!(walker.pose()[2], firing.pose()[2]);
    let warmed = shared.resident_samples();
    assert!(warmed > 0);
    let mut duplicate = animator("0");
    for tick in 0..=600 {
        let pose = duplicate.tick_shared(&shared, frame(tick));
        if tick > 0 && tick % 60 == 0 {
            assert_eq!(pose, walker.pose(), "the last key survives each loop");
        }
    }
    assert_eq!(shared.resident_samples(), warmed);
}

#[test]
fn fractional_tick_cycles_retain_every_stride_phase_and_do_not_drift() {
    let mut source = Source::new();
    source.clips[0].duration = 0.56;
    let shared = genos_scene::SharedPoses::new(source.clips, source.rest_t, source.rest_r, source.rest_s);
    let mut actor = animator("0");
    let mut reference = actor.clone();
    for tick in 0..168 {
        assert_eq!(actor.tick_shared(&shared, frame(tick)), reference.tick(&shared.source(), frame(tick)));
    }
    // The first 60 Hz step after five 0.56 second cycles is the same step
    // even after many hours of uninterrupted simulated movement.
    let first = animator("0").tick_shared(&shared, frame(1)).to_vec();
    assert_eq!(actor.tick_shared(&shared, frame(168 * 100_000 + 1)), first);
}
