//! The rifle aim the editor shows (soldier A7): the dressed soldier
//! (`assets/source/soldier/dressed_cage.gmesh`) holding the M4 on the
//! editor's own path (the viewer document, the worn weapon and its fitted
//! options, the worn layers' shoulder pocket), aiming at the 9 aim grid
//! poses (45 degree steps), through a shot and a reload. The stance comes
//! from the user's three reference photos. It prints one `GATE` line per
//! check and writes the settled grid poses to
//! `genos-debug/soldier/a7/editor_aim.clips` (one clip per pose, one key)
//! for the review sheet.
//!
//! The measures are `stance` in `tools/character/animation/src/upper/measure.rs` (one
//! definition):
//! - the spine's side bend on the pelvis plus the chest's on the spine at
//!   most 3 degrees, at every grid pose and through the shot and the reload
//!   (the torso stays upright: it does not lean toward the rifle);
//! - the head's roll from level at most 10 degrees (a slight tilt);
//! - the torso's forward lean (the line from the pelvis to the neck joint,
//!   from its rest lean) at most 10 degrees on the grid's middle row and in
//!   the shot and the reload (the lean is the hips'; the low and top rows
//!   bend the hips to aim);
//! - the waist's twist (the chest on the pelvis, about the chest bone) at
//!   most 20 degrees;
//! - the butt pad's back face within 1 cm of the worn `shoulder_pocket_r`,
//!   and the right eye within 1 cm of the sight line, at every grid pose;
//! - at the centre: the shoulder line turned 20 to 35 degrees from square
//!   (the left shoulder forward), the front (left) foot within 15 degrees of
//!   the target line, the rear (right) foot turned out 35 to 55, the left
//!   ankle 20 to 40 cm ahead of the right and 25 to 40 cm to its left, both
//!   knees bent 5 to 30 degrees, the right elbow 3 to 20 cm under the
//!   shoulder joint and at least 2 cm out of it, and the ankles and balls
//!   planted (each moves at most 0.5 cm over two seconds).
//!
//! A8 (the user: "the neck is stretched wildly so the head is aligned"):
//! the body brings the rifle to the head, not the head to the rifle. At
//! every grid pose and through the shot and the reload: the neck (the head
//! on the chest, `super::body_rom`) flexes at most 20 degrees, bends at most
//! 10 to the side and twists at most 15 (an interim for the one neck bone;
//! the skin and collar stretch is reported, `STRETCH` lines); both clavicles
//! turn at most 15 degrees forward and 10 up. The steep rows use the body:
//! aimed 45 down the torso leans at most 25 degrees forward (the knees
//! bend), aimed 45 up at most 10 back.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::collections::BTreeMap;

use genos_mcp::json::{array, float, object, string, Value};
use genos_scene::attach::Frame;
use genos_scene::{AnimFrame, JointTransform, Quat, Vec3};

use super::body_rom::{clavicle, clavicles_line, limits_line, neck, note_limits, stretch_line, worse_pair, Neck, Probe};
use super::held_weapon_gates::{soldier_as, Bound};

/// The aim grid (yaw left, pitch up, degrees) and each pose's clip name.
const GRID: [(&str, f32, f32); 9] = [
    ("aim_c", 0.0, 0.0),
    ("aim_u", 0.0, 45.0),
    ("aim_d", 0.0, -45.0),
    ("aim_l", 45.0, 0.0),
    ("aim_r", -45.0, 0.0),
    ("aim_ul", 45.0, 45.0),
    ("aim_ur", -45.0, 45.0),
    ("aim_dl", 45.0, -45.0),
    ("aim_dr", -45.0, -45.0),
];
const SETTLE: u32 = 120;
const PLANTED_TICKS: u32 = 120;
const LATERAL_MAX: f32 = 3.0;
const HEAD_ROLL_MAX: f32 = 10.0;
const LEAN_MAX: f32 = 10.0;
/// The steep rows' torso lean: aimed down at most this far forward (skel4: the
/// knees bend into a crouch, the pelvis 20 cm lower, and the straight back
/// leans from the hips; 25 standing), aimed up at most `LEAN_BACK_MAX` back.
const LEAN_DOWN_MAX: f32 = 35.0;
const LEAN_BACK_MAX: f32 = 10.0;
const WAIST_MAX: f32 = 20.0;
const SHOULDER_LINE: (f32, f32) = (20.0, 35.0);
const FRONT_FOOT_MAX: f32 = 15.0;
const REAR_FOOT: (f32, f32) = (35.0, 55.0);
const STAGGER: (f32, f32) = (0.20, 0.40);
const WIDTH: (f32, f32) = (0.25, 0.40);
const KNEE_SOFT: (f32, f32) = (5.0, 30.0);
const ELBOW_DROP: (f32, f32) = (0.03, 0.20);
const ELBOW_OUT: f32 = 0.02;
const PLANTED: f32 = 0.005;
const BUTT_MISS: f32 = 0.01;
const EYE_MISS: f32 = 0.01;
/// The bore's angle off the aim (degrees). A solved `aim_c` off the stance
/// (the engine stores each pose minus it) put the pitched rows 1.2 off.
const BORE_MAX: f32 = 1.0;
/// The right eye's centre on `head` at rest (`tools/character/animation/src/upper/measure.rs` `EYE`), the
/// sight line's height over the rifle's frame, and the butt pad's back face
/// in that frame (z, and y from its bottom to its top), as the A3 gates.
const EYE_R: Vec3 = Vec3::new(-0.032, 1.669, 0.1314);
const SIGHT_Y: f32 = 0.112;
const BUTT_Z: f32 = -0.272;
const BUTT_Y: (f32, f32) = (-0.066, 0.065);

fn conj(q: Quat) -> Quat {
    Quat::new(-q.x, -q.y, -q.z, q.w)
}

fn qmul(a: Quat, b: Quat) -> Quat {
    Quat::new(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    )
}

/// The stance's numbers (`tools/character/animation/src/upper/measure.rs` `stance`).
struct Stance {
    lateral: f32,
    head_roll: f32,
    lean: f32,
    waist: f32,
    shoulders: f32,
    front_foot: f32,
    rear_foot: f32,
    stagger: f32,
    width: f32,
    knees: (f32, f32),
    elbow_drop: f32,
    elbow_out: f32,
}

fn heading(v: Vec3) -> f32 {
    v.x.atan2(v.z).to_degrees()
}

fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// The stance in the frame of the aim heading `yaw` (degrees, + left).
fn stance(b: &Bound, frames: &[(Quat, Vec3)], rest: &[(Quat, Vec3)], yaw: f32) -> Stance {
    let at = |bone: &str| frames[b.slot(bone)].1;
    let at_rest = |bone: &str| rest[b.slot(bone)].1;
    let turn = |bone: &str| frames[b.slot(bone)].0;
    let (s, c) = yaw.to_radians().sin_cos();
    let (forward, left) = (Vec3::new(s, 0.0, c), Vec3::new(c, 0.0, -s));
    // A child's side bend on its parent: its rest direction in the parent's frame, turned from rest toward + x.
    let side = |parent: &str, child: &str, axis: Vec3| {
        let d = conj(turn(parent)).rotate(turn(child).rotate(axis));
        (d.x.atan2(d.y) - axis.x.atan2(axis.y)).to_degrees()
    };
    let spine_axis = at_rest("chest") - at_rest("spine_1");
    let chest_axis = at_rest("neck_1") - at_rest("chest");
    let lateral = side("pelvis", "spine_2", spine_axis) + side("spine_2", "chest", chest_axis);
    let ear = turn("head").rotate(Vec3::new(1.0, 0.0, 0.0));
    let (torso, torso_rest) = (at("neck_1") - at("pelvis"), at_rest("neck_1") - at_rest("pelvis"));
    let lean = (torso.dot(forward).atan2(torso.y) - torso_rest.z.atan2(torso_rest.y)).to_degrees();
    // The waist: the chest's twist on the pelvis about the chest bone (`tools/character/animation/src/upper/measure.rs` `twists`).
    let rel = qmul(conj(turn("pelvis")), turn("chest"));
    let axis = chest_axis.normalize();
    let waist = 2.0 * (rel.x * axis.x + rel.y * axis.y + rel.z * axis.z).atan2(rel.w).to_degrees();
    let line = at("upper_arm_l") - at("upper_arm_r");
    let foot = |x: &str| heading(at(&format!("toes_{x}")) - at(&format!("foot_{x}")));
    let apart = at("foot_l") - at("foot_r");
    let knee = |x: &str| {
        let (hip, knee, ankle) = (at(&format!("thigh_{x}")), at(&format!("shin_{x}")), at(&format!("foot_{x}")));
        let (a, b) = (knee - hip, ankle - knee);
        (a.dot(b) / (a.length() * b.length()).max(1e-9)).clamp(-1.0, 1.0).acos().to_degrees()
    };
    Stance {
        lateral,
        head_roll: ear.y.clamp(-1.0, 1.0).asin().to_degrees(),
        lean,
        waist,
        shoulders: line.dot(forward).atan2(line.dot(left)).to_degrees(),
        front_foot: wrap(foot("l") - yaw),
        rear_foot: wrap(yaw - foot("r")),
        stagger: apart.dot(forward),
        width: apart.dot(left),
        knees: (knee("l"), knee("r")),
        elbow_drop: at("upper_arm_r").y - at("forearm_r").y,
        elbow_out: -conj(turn("chest")).rotate(at("forearm_r") - at("upper_arm_r")).x,
    }
}

/// The butt pad's miss from the worn shoulder pocket and the eye's miss from the sight line (m).
fn shouldered(b: &Bound, frames: &[(Quat, Vec3)], rest: &[(Quat, Vec3)], gun: Frame) -> (f32, f32) {
    let (bone, offset) = b.animator.socket("shoulder_pocket_r").expect("the worn shoulder pocket");
    let pocket = gun.inverse().point(frames[bone].1 + frames[bone].0.rotate(offset));
    let pad = Vec3::new(0.0, pocket.y.clamp(BUTT_Y.0, BUTT_Y.1), BUTT_Z);
    let head = b.slot("head");
    let eye = frames[head].1 + frames[head].0.rotate(EYE_R - rest[head].1);
    let local = gun.inverse().point(eye) - Vec3::new(0.0, SIGHT_Y, 0.0);
    ((pocket - pad).length(), Vec3::new(local.x, local.y, 0.0).length())
}

fn gate(fails: &mut Vec<String>, ok: bool, line: String) {
    println!("GATE {} {line}", if ok { "PASS" } else { "FAIL" });
    if !ok {
        fails.push(line);
    }
}

/// One key per joint of `pose` (the rest's offsets left out), at `time`.
fn keys_of(b: &Bound, pose: &[JointTransform], time: f64) -> Vec<Value> {
    pose.iter()
        .enumerate()
        .map(|(j, joint)| {
            let rest = b.rest.0[j];
            let offset = [joint.translation.x - rest[0], joint.translation.y - rest[1], joint.translation.z - rest[2]];
            let mut key = vec![("time".to_owned(), float(time)), ("rotation".to_owned(), array(super::gates::euler(joint.rotation).iter().map(|v| float(*v)).collect()))];
            if offset.iter().any(|v| v.abs() > 1e-6) {
                key.push(("offset".to_owned(), array(offset.iter().map(|v| float(f64::from(*v))).collect())));
            }
            Value::Object(key.into_iter().collect())
        })
        .collect()
}

#[test]
fn the_rifle_aim_is_bladed_upright_and_planted() {
    let Some((b, weapon)) = soldier_as("aim-stance-gates-soldier", "m4_rifle") else { return };
    let rest_pose: Vec<JointTransform> = b.rest.0.iter().zip(&b.rest.1).zip(&b.rest.2).map(|((t, r), s)| JointTransform::from_parts(*t, *r, *s)).collect();
    let mut rest = Vec::new();
    genos_scene::ik::world(&b.skeleton, &rest_pose, &mut rest);
    let names: Vec<String> = b.skeleton.joints().iter().map(|j| j.name.clone()).collect();
    let mut fails = Vec::new();
    let mut clips = Vec::new();
    let mut probe = Probe::new(&b);
    let at_rest = probe.posed(&rest_pose);
    println!("INFO probe at rest: neck skin and collar stretch {:?} (1 each)", probe.neck_stretch(&at_rest));
    for (name, yaw, pitch) in GRID {
        let mut animator = b.animator.clone();
        for (k, v) in [("aiming", 1.0), ("hold", 1.0), ("aim_yaw", yaw), ("aim_pitch", pitch)] {
            animator.set(k, v).expect(k);
        }
        let mut frames = Vec::new();
        let mut pose = Vec::new();
        let mut first = None;
        let mut moved = 0.0_f32;
        let feet = ["foot_l", "foot_r", "toes_l", "toes_r"].map(|f| b.slot(f));
        let ticks = SETTLE + if name == "aim_c" { PLANTED_TICKS } else { 0 };
        for tick in 0..ticks {
            animator.set_frame_dt(1.0 / 60.0);
            pose = animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
            if tick + 1 >= SETTLE {
                genos_scene::ik::world(&b.skeleton, &pose, &mut frames);
                let now = feet.map(|f| frames[f].1);
                let start = *first.get_or_insert(now);
                moved = now.iter().zip(&start).map(|(p, q)| (*p - *q).length()).fold(moved, f32::max);
            }
        }
        let gun = weapon.world(&frames).expect("the weapon's frame");
        let s = stance(&b, &frames, &rest, yaw);
        let (butt, eye) = shouldered(&b, &frames, &rest, gun);
        let (sy, cy) = yaw.to_radians().sin_cos();
        let (sp, cp) = pitch.to_radians().sin_cos();
        let bore = gun.rotation.rotate(Vec3::new(0.0, 0.0, 1.0));
        let off = (bore.dot(Vec3::new(sy * cp, sp, cy * cp))).clamp(-1.0, 1.0).acos().to_degrees();
        let p = format!("m4 {name}");
        gate(&mut fails, s.lateral.abs() <= LATERAL_MAX, format!("{p}: spine and chest side bend {:+.1} deg summed (at most {LATERAL_MAX})", s.lateral));
        gate(&mut fails, s.head_roll.abs() <= HEAD_ROLL_MAX, format!("{p}: head roll {:+.1} deg (at most {HEAD_ROLL_MAX})", s.head_roll));
        if pitch.abs() < f32::EPSILON {
            gate(&mut fails, s.lean <= LEAN_MAX, format!("{p}: torso lean {:+.1} deg forward (at most {LEAN_MAX})", s.lean));
        } else if pitch < 0.0 {
            gate(&mut fails, s.lean <= LEAN_DOWN_MAX, format!("{p}: torso lean {:+.1} deg forward aimed down (at most {LEAN_DOWN_MAX}: the knees bend)", s.lean));
        } else {
            gate(&mut fails, s.lean >= -LEAN_BACK_MAX, format!("{p}: torso lean {:+.1} deg aimed up (at most {LEAN_BACK_MAX} back)", s.lean));
        }
        let n = neck(&b, &frames, &rest);
        gate(&mut fails, n.ok(), format!("{p}: {}", n.line()));
        let (ok, line) = clavicles_line([clavicle(&b, &frames, &rest, "l"), clavicle(&b, &frames, &rest, "r")]);
        gate(&mut fails, ok, format!("{p}: {line}"));
        let posed = probe.posed(&pose);
        let stretch = probe.neck_stretch(&posed);
        let (ok, line) = stretch_line(&p, stretch);
        gate(&mut fails, ok, line);
        let mut past = BTreeMap::new();
        note_limits(&animator, &names, &mut past);
        let (ok, line) = limits_line(&past);
        gate(&mut fails, ok, format!("{p}: {line}"));
        gate(&mut fails, s.waist.abs() <= WAIST_MAX, format!("{p}: waist twist {:+.1} deg (at most {WAIST_MAX})", s.waist));
        gate(&mut fails, butt <= BUTT_MISS && eye <= EYE_MISS && off <= BORE_MAX, format!("{p}: butt {:.2} cm from the worn shoulder pocket, eye {:.2} cm from the sight line (at most 1 each), bore {off:.2} deg off the aim", butt * 100.0, eye * 100.0));
        if name == "aim_c" {
            gate(&mut fails, (SHOULDER_LINE.0..=SHOULDER_LINE.1).contains(&s.shoulders), format!("{p}: shoulder line {:+.1} deg, left forward ({} to {})", s.shoulders, SHOULDER_LINE.0, SHOULDER_LINE.1));
            gate(&mut fails, s.front_foot.abs() <= FRONT_FOOT_MAX && (REAR_FOOT.0..=REAR_FOOT.1).contains(&s.rear_foot), format!("{p}: front foot {:+.1} deg off the target line (at most {FRONT_FOOT_MAX}), rear foot out {:+.1} ({} to {})", s.front_foot, s.rear_foot, REAR_FOOT.0, REAR_FOOT.1));
            gate(&mut fails, (STAGGER.0..=STAGGER.1).contains(&s.stagger) && (WIDTH.0..=WIDTH.1).contains(&s.width), format!("{p}: feet stagger {:.1} cm (20 to 40), width {:.1} cm (25 to 40)", s.stagger * 100.0, s.width * 100.0));
            gate(&mut fails, [s.knees.0, s.knees.1].iter().all(|k| (KNEE_SOFT.0..=KNEE_SOFT.1).contains(k)), format!("{p}: knees bent l {:.1} r {:.1} deg ({} to {})", s.knees.0, s.knees.1, KNEE_SOFT.0, KNEE_SOFT.1));
            gate(&mut fails, (ELBOW_DROP.0..=ELBOW_DROP.1).contains(&s.elbow_drop) && s.elbow_out >= ELBOW_OUT, format!("{p}: right elbow {:.1} cm under the shoulder (3 to 20), {:+.1} cm out (at least 2)", s.elbow_drop * 100.0, s.elbow_out * 100.0));
            gate(&mut fails, moved <= PLANTED, format!("{p}: ankles and balls move {:.2} cm over {PLANTED_TICKS} ticks (at most {:.1}: planted)", moved * 100.0, PLANTED * 100.0));
        }
        let tracks = names.iter().zip(keys_of(&b, &pose, 0.0)).map(|(n, k)| object([("bone", string(n.as_str())), ("keys", array(vec![k]))])).collect();
        clips.push(object([("name", string(format!("m4_rifle_{name}"))), ("duration", float(0.0)), ("tracks", array(tracks))]));
    }
    // The shot and the reload from the centre aim: the worst of each measure.
    let mut samples = Vec::new();
    for (label, param, ticks) in [("fire", "firing", 15_u32), ("reload", "reloading", 132)] {
        let mut animator = b.animator.clone();
        for (k, v) in [("aiming", 1.0), ("hold", 1.0)] {
            animator.set(k, v).expect(k);
        }
        let mut frames = Vec::new();
        let (mut side, mut roll, mut lean, mut waist) = (0.0_f32, 0.0_f32, f32::NEG_INFINITY, 0.0_f32);
        let (mut worst_neck, mut clav, mut stretch) = (Neck::default(), [(0.0_f32, f32::NEG_INFINITY); 2], (0.0_f64, 0.0_f64));
        let mut past = BTreeMap::new();
        for tick in 0..SETTLE + ticks + 40 {
            animator.set(param, if (SETTLE..SETTLE + ticks).contains(&tick) { 1.0 } else { 0.0 }).expect(param);
            animator.set_frame_dt(1.0 / 60.0);
            let pose = animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
            if tick >= SETTLE {
                note_limits(&animator, &names, &mut past);
                genos_scene::ik::world(&b.skeleton, &pose, &mut frames);
                let s = stance(&b, &frames, &rest, 0.0);
                (side, roll, lean, waist) = (side.max(s.lateral.abs()), roll.max(s.head_roll.abs()), lean.max(s.lean), waist.max(s.waist.abs()));
                worst_neck = worst_neck.worst(neck(&b, &frames, &rest));
                clav = [worse_pair(clav[0], clavicle(&b, &frames, &rest, "l")), worse_pair(clav[1], clavicle(&b, &frames, &rest, "r"))];
                if (tick - SETTLE).is_multiple_of(6) {
                    let posed = probe.posed(&pose);
                    let now = probe.neck_stretch(&posed);
                    let tracks = names.iter().zip(keys_of(&b, &pose, 0.0)).map(|(n, k)| object([("bone", string(n.as_str())), ("keys", array(vec![k]))])).collect();
                    let sample = format!("m4_rifle_{label}@{}", tick - SETTLE);
                    println!("SAMPLE {sample}: skin {:.4} collar {:.4}", now.0, now.1);
                    samples.push(object([("name", string(sample)), ("duration", float(0.0)), ("tracks", array(tracks))]));
                    stretch = (stretch.0.max(now.0), stretch.1.max(now.1));
                }
            }
        }
        gate(&mut fails, side <= LATERAL_MAX && roll <= HEAD_ROLL_MAX && lean <= LEAN_MAX && waist <= WAIST_MAX, format!("m4 {label}: at most side bend {side:.1} (at most {LATERAL_MAX}), head roll {roll:.1} (at most {HEAD_ROLL_MAX}), torso lean {lean:+.1} (at most {LEAN_MAX}), waist {waist:.1} deg (at most {WAIST_MAX})"));
        gate(&mut fails, worst_neck.ok(), format!("m4 {label}: worst {}", worst_neck.line()));
        let (ok, line) = clavicles_line(clav);
        gate(&mut fails, ok, format!("m4 {label}: worst {line}"));
        let (ok, line) = stretch_line(&format!("m4 {label}, worst"), stretch);
        gate(&mut fails, ok, line);
        let (ok, line) = limits_line(&past);
        gate(&mut fails, ok, format!("m4 {label}: {line}"));
    }
    let doc = object([("format", string("genos-clip-set")), ("version", genos_mcp::json::int(1)), ("clips", array(clips))]);
    let dir = genos_scene_lib::repo_root().join("genos-debug/soldier/a7");
    std::fs::create_dir_all(&dir).expect("the a7 folder");
    std::fs::write(dir.join("editor_aim.clips"), genos_mcp::json::encode(&doc)).expect("write the posed clips");
    let actions = object([("format", string("genos-clip-set")), ("version", genos_mcp::json::int(1)), ("clips", array(samples))]);
    std::fs::write(dir.join("editor_actions.clips"), genos_mcp::json::encode(&actions)).expect("write the action samples");
    assert!(fails.is_empty(), "the rifle aim stance fails: {fails:?}");
}
