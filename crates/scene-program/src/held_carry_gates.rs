//! The carry the editor shows (soldier A6): the dressed soldier
//! (`assets/source/soldier/dressed_cage.gmesh`) with each weapon of its
//! `weapon` slot, on the editor's own path (the viewer document, the worn
//! weapon, the default animator parameters, the off-hand IK on), standing,
//! walking, running and crouch-walking. It prints one `GATE` line per check
//! and writes the posed ticks to `genos-debug/soldier/a6/editor_carry.clips`
//! (one clip per weapon and state, a key a tick) for the review renders.
//!
//! A two-handed weapon (the M4) is carried in the diagonal low ready across
//! the body:
//! - both wrists within 1 cm of the held weapon's resolved `grip_r` and
//!   `foregrip_l` (a fitted foregrip's wins);
//! - the muzzle 30 to 50 degrees under the horizontal and turned across the
//!   body to the left (15 to 80 degrees off the facing);
//! - the butt (the weapon's rearmost point) on the right side, between the
//!   right hip and the right chest (0.95 to 1.42 m), at most 8 cm in front of
//!   the carrier's front plate (the front pouches stand 4.5 cm out of it) and
//!   not more than 1.5 cm inside it;
//! - the right index finger indexed: straight, along the receiver, its tip above the
//!   trigger's pivot;
//! - no arm bone inside the carrier's kit boxes (`super::gates::KIT`);
//! - A8 (the user: "the carry pose just shoves the shoulder bones forward
//!   instead of twisting the body; the gun should be against the vest, not
//!   floating"): both clavicles at most 15 degrees forward and 10 up, the
//!   chest turned 10 to 25 degrees to the right of the root, the neck in its
//!   range and its skin stretch reported (`STRETCH` lines)
//!   (`super::body_rom`), and the stock and the receiver on the worn
//!   armour: at least one point within 0.5 cm, within 1 cm over `CONTACT_LENGTH` along the
//!   bore, pressed in at most 3 mm.
//!
//! A one-handed weapon (the pistol) rides in the right hand at the side on
//! the shared idle, walk and run: the right wrist within 1 cm of `grip_r`,
//! the muzzle at least 55 degrees down, the index finger indexed, the right
//! arm out of the kit (the left arm is the shared cycle's).
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::collections::BTreeMap;

use genos_scene::attach::Frame;
use genos_mcp::json::{array, float, object, string, Value};
use genos_scene::{AnimFrame, Quat, Vec3};
use genos_weapons::Role;

use super::body_rom::{clavicle, clavicles_line, limits_line, neck, note_limits, stretch_line, worse_pair, Neck, Probe, ALONG, PRESS_MAX, TOUCH};
use super::gates::{interp, ARMHOLE, KIT, SKIN_FORE, SKIN_UPPER, SLEEVE_FORE, SLEEVE_UPPER};
use super::held_weapon_gates::{soldier_as, Bound};
use crate::held_weapon::HeldWeapon;

const HAND_MISS: f32 = 0.01;
const PITCH: (f32, f32) = (30.0, 50.0);
const YAW: (f32, f32) = (15.0, 80.0);
const BUTT_Y: (f32, f32) = (0.95, 1.42);
/// The butt's distance in front of the carrier's front plate (m): at most this far out, at most `BUTT_IN` inside.
const BUTT_OUT: f32 = 0.08;
const BUTT_IN: f32 = -0.015;
const PISTOL_DOWN: f32 = 55.0;
/// The index finger: its two joints within this bend (degrees), along the receiver within `FINGER_ALONG`.
const FINGER_BEND: f32 = 25.0;
const FINGER_ALONG: f32 = 35.0;
/// The chest's turn to the right of the root in the two-handed carry (degrees).
const CHEST_RIGHT: (f32, f32) = (10.0, 25.0);
/// The stock and the receiver touch the vest over at least this length along the bore (m).
const CONTACT_LENGTH: f64 = 0.08;
/// The ticks of a state the skin and the vest contact are measured at.
const PROBE_TICKS: [u32; 2] = [0, 30];

/// One state: label, move angle, speed, crouch.
const STATES: [(&str, f32, f32, f32); 4] = [("idle", 0.0, 0.0, 0.0), ("walk", 0.0, 1.4, 0.0), ("run", 0.0, 3.8, 0.0), ("crouch walk", 0.0, 1.0, 1.0)];
const SETTLE: u32 = 120;
const RECORD: u32 = 60;

/// The worst of each measure over a state's recorded ticks.
#[derive(Default)]
struct Worst {
    wrist_r: f32,
    wrist_l: f32,
    pitch: (f32, f32),
    yaw: (f32, f32),
    butt_y: (f32, f32),
    butt_x: f32,
    butt_front: (f32, f32),
    finger_bend: f32,
    finger_along: f32,
    finger_over: f32,
    arm: (f32, String),
    /// The settled weights of the two-handed `carry` and the one-handed `side_carry` layers.
    layers: (f32, f32),
    neck: Neck,
    clavicles: [(f32, f32); 2],
    /// Each joint's worst excess past its skeleton limit, as the clips asked (degrees).
    past: BTreeMap<String, f32>,
    /// The chest's turn to the right of the root (degrees), least and most.
    chest_right: (f32, f32),
    stretch: (f64, f64),
    /// The rifle on the vest: the least signed gap (m), the least touching length (m).
    vest: (f64, f64),
}

fn deg(a: Vec3, b: Vec3) -> f32 {
    (a.dot(b) / (a.length() * b.length()).max(1e-9)).clamp(-1.0, 1.0).acos().to_degrees()
}

fn v3(p: [f64; 3]) -> Vec3 {
    let f = genos_math::f32_from_f64;
    Vec3::new(f(p[0]), f(p[1]), f(p[2]))
}

fn conj(q: Quat) -> Quat {
    Quat::new(-q.x, -q.y, -q.z, q.w)
}

/// The least margin of the arms on `sides` over the carrier's kit boxes (m; below 0 an arm is in the kit), and where.
fn arm_clear(b: &Bound, frames: &[(Quat, Vec3)], rest_chest: Vec3, sides: &[&str]) -> (f32, String) {
    let (turn, head) = frames[b.slot("chest")];
    let to_rest = |p: Vec3| conj(turn).rotate(p - head) + rest_chest;
    let mut worst = (f32::INFINITY, String::new());
    for side in sides {
        for (bone, end, sleeve, skin, from) in [(format!("upper_arm_{side}"), format!("forearm_{side}"), &SLEEVE_UPPER[..], &SKIN_UPPER[..], ARMHOLE), (format!("forearm_{side}"), format!("hand_{side}"), &SLEEVE_FORE[..], &SKIN_FORE[..], 0.0)] {
            let (start, stop) = (to_rest(frames[b.slot(&bone)].1), to_rest(frames[b.slot(&end)].1));
            for (name, lo, hi, by_sleeve, need) in KIT {
                for step in 0..=40_u8 {
                    let share = from + (1.0 - from) * f32::from(step) / 40.0;
                    let at = start + (stop - start) * share;
                    let outside = |axis: usize, value: f32| (lo[axis] - value).max(value - hi[axis]).max(0.0);
                    let gap = Vec3::new(outside(0, at.x), outside(1, at.y), outside(2, at.z)).length();
                    let clear = gap - interp(if by_sleeve { sleeve } else { skin }, share) - need;
                    if clear < worst.0 {
                        worst = (clear, format!("{bone} to {name}"));
                    }
                }
            }
        }
    }
    worst
}

/// The weapon's rearmost point (the butt of a stock) and its `grip_r`, in its own frame.
fn weapon_points(b: &Bound, option: &str) -> (Vec3, Vec3) {
    let root = genos_scene_lib::repo_root();
    let held = crate::held::held_meshes(&b.mesh, &root).0.into_iter().find(|h| h.option == option).expect("the held weapon's mesh");
    let p = held.mesh.model.vertices.values().copied().fold([0.0, 0.0, f64::INFINITY], |best, v| if v[2] < best[2] { v } else { best });
    let grip = held.mesh.links.sockets.iter().find(|s| s.name == "grip_r").map_or([0.0; 3], |s| s.position);
    (v3(p), v3(grip))
}

/// The worst per state and the recorded poses (one clip each).
type Measured = (Vec<(&'static str, Worst)>, Vec<Value>);

/// Measure `option` held in every state; returns the worst per state and the recorded poses (one clip each).
fn measure(name: &str, option: &str, two: bool) -> Option<Measured> {
    let (bound, weapon) = soldier_as(name, option)?;
    let weapon: HeldWeapon = weapon;
    let hand_r = bound.slot("hand_r");
    let hand_l = bound.slot("hand_l");
    let fingers = [bound.slot("index_1_r"), bound.slot("index_2_r"), bound.slot("index_3_r")];
    let trigger = weapon.mech.rig(Role::Trigger).map(|r| v3(r.pivot));
    let (butt, grip_r) = weapon_points(&bound, option);
    let gun_points: Vec<[f64; 3]> = {
        let root = genos_scene_lib::repo_root();
        let held = crate::held::held_meshes(&bound.mesh, &root).0.into_iter().find(|h| h.option == option).expect("the held weapon's mesh");
        held.mesh.model.vertices.values().copied().collect()
    };
    let mut probe = Probe::new(&bound);
    let names: Vec<String> = bound.skeleton.joints().iter().map(|j| j.name.clone()).collect();
    let rest_frames = {
        let rest: Vec<genos_scene::JointTransform> = bound.rest.0.iter().zip(&bound.rest.1).zip(&bound.rest.2).map(|((at, turn), size)| genos_scene::JointTransform::from_parts(*at, *turn, *size)).collect();
        let mut made = Vec::new();
        genos_scene::ik::world(&bound.skeleton, &rest, &mut made);
        made
    };
    let rest_chest = rest_frames[bound.slot("chest")].1;
    // The hand's grip: the character's holder socket (where its rest hand holds `grip_r`), in the hand's rest frame.
    let holder = bound.mesh.links.sockets.iter().find(|s| s.name == crate::held::HOLD_SOCKET).map_or([0.0; 3], |s| s.position);
    let in_hand = conj(rest_frames[hand_r].0).rotate(v3(holder) - rest_frames[hand_r].1);
    let plate_front = KIT.iter().find(|k| k.0 == "plate_front").map_or(0.24, |k| k.2[2]);
    let mut out = Vec::new();
    let mut clips = Vec::new();
    for (label, angle, speed, crouch) in STATES {
        let mut animator = bound.animator.clone();
        for (k, x) in [("move_angle", angle), ("speed", speed), ("crouch", crouch)] {
            animator.set(k, x).expect(k);
        }
        let mut worst = Worst { pitch: (f32::INFINITY, f32::NEG_INFINITY), yaw: (f32::INFINITY, f32::NEG_INFINITY), butt_y: (f32::INFINITY, f32::NEG_INFINITY), butt_front: (f32::INFINITY, f32::NEG_INFINITY), butt_x: f32::NEG_INFINITY, finger_over: f32::INFINITY, arm: (f32::INFINITY, String::new()), clavicles: [(0.0, f32::NEG_INFINITY); 2], chest_right: (f32::INFINITY, f32::NEG_INFINITY), vest: (f64::INFINITY, f64::INFINITY), ..Worst::default() };
        let mut frames = Vec::new();
        let mut keys: Vec<Vec<Value>> = vec![Vec::new(); names.len()];
        for tick in 0..SETTLE + RECORD {
            animator.set_frame_dt(1.0 / 60.0);
            let pose = animator.tick(&bound.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
            note_limits(&animator, &names, &mut worst.past);
            let Some(at) = tick.checked_sub(SETTLE) else { continue };
            genos_scene::ik::world(&bound.skeleton, &pose, &mut frames);
            let gun: Frame = weapon.world(&frames).expect("the weapon's frame");
            let root = frames[bound.slot("root")].0;
            // The muzzle in the root's frame: pitch under the horizontal, yaw to the left (+X).
            let muzzle = conj(root).rotate(gun.rotation.rotate(Vec3::new(0.0, 0.0, 1.0)));
            let pitch = (-muzzle.y).clamp(-1.0, 1.0).asin().to_degrees();
            let yaw = muzzle.x.atan2(muzzle.z).to_degrees();
            worst.pitch = (worst.pitch.0.min(pitch), worst.pitch.1.max(pitch));
            worst.yaw = (worst.yaw.0.min(yaw), worst.yaw.1.max(yaw));
            let (hq, ht) = frames[hand_r];
            worst.wrist_r = worst.wrist_r.max((gun.point(grip_r) - (ht + hq.rotate(in_hand))).length());
            if let Some((bone, offset)) = bound.animator.socket("foregrip_l").filter(|_| two) {
                let (turn, head) = frames[bone];
                worst.wrist_l = worst.wrist_l.max((head + turn.rotate(offset) - frames[hand_l].1).length());
            }
            let rear = conj(root).rotate(gun.point(butt) - frames[bound.slot("root")].1);
            let chest = frames[bound.slot("chest")];
            let in_chest = conj(chest.0).rotate(gun.point(butt) - chest.1) + rest_chest;
            worst.butt_y = (worst.butt_y.0.min(gun.point(butt).y), worst.butt_y.1.max(gun.point(butt).y));
            worst.butt_x = worst.butt_x.max(rear.x);
            worst.butt_front = (worst.butt_front.0.min(in_chest.z - plate_front), worst.butt_front.1.max(in_chest.z - plate_front));
            // The index finger: straight, along the receiver, above the trigger's pivot.
            let [knuckle, middle, end] = fingers.map(|i| frames[i].1);
            let tip = end + (end - middle);
            worst.finger_bend = worst.finger_bend.max(deg(middle - knuckle, end - middle)).max(deg(end - middle, tip - end));
            worst.finger_along = worst.finger_along.max(deg(tip - knuckle, gun.rotation.rotate(Vec3::new(0.0, 0.0, 1.0))));
            if let Some(pivot) = trigger {
                let local = gun.inverse().point(tip);
                worst.finger_over = worst.finger_over.min(local.y - pivot.y);
            }
            let clear = arm_clear(&bound, &frames, rest_chest, if two { &["l", "r"] } else { &["r"] });
            if at == 0 {
                // The arm joints in the chest's rest frame (the kit boxes' frame), for comparing with upper.py.
                let joints: Vec<String> = ["upper_arm_r", "forearm_r", "hand_r", "upper_arm_l", "forearm_l", "hand_l"]
                    .iter()
                    .map(|n| {
                        let at_rest = conj(chest.0).rotate(frames[bound.slot(n)].1 - chest.1) + rest_chest;
                        format!("{n} [{:.3}, {:.3}, {:.3}]", at_rest.x, at_rest.y, at_rest.z)
                    })
                    .collect();
                println!("INFO {option} {label} arms in the chest's rest frame: {}", joints.join(", "));
            }
            if clear.0 < worst.arm.0 {
                worst.arm = clear;
            }
            worst.neck = worst.neck.worst(neck(&bound, &frames, &rest_frames));
            worst.clavicles = [worse_pair(worst.clavicles[0], clavicle(&bound, &frames, &rest_frames, "l")), worse_pair(worst.clavicles[1], clavicle(&bound, &frames, &rest_frames, "r"))];
            let c = bound.slot("chest");
            let ahead = conj(root).rotate(frames[c].0.rotate(conj(rest_frames[c].0).rotate(Vec3::new(0.0, 0.0, 1.0))));
            let right = -ahead.x.atan2(ahead.z).to_degrees();
            worst.chest_right = (worst.chest_right.0.min(right), worst.chest_right.1.max(right));
            if PROBE_TICKS.contains(&at) {
                let posed = probe.posed(&pose);
                let now = probe.neck_stretch(&posed);
                worst.stretch = (worst.stretch.0.max(now.0), worst.stretch.1.max(now.1));
                if two {
                    let f = |v: f32| f64::from(v);
                    let contact = probe.contact(&posed, &gun_points, |p| {
                        let w = gun.point(v3(p));
                        [f(w.x), f(w.y), f(w.z)]
                    });
                    worst.vest = (worst.vest.0.min(contact.gap), worst.vest.1.min(contact.length));
                    if at == 0 {
                        let bins: Vec<String> = contact.bins.iter().map(|g| format!("{g:+.1}")).collect();
                        println!("INFO {option} {label} rifle to vest (cm, each 4 cm from the butt): {}", bins.join(" "));
                    }
                }
            }
            for (j, joint) in pose.iter().enumerate() {
                let rest = bound.rest.0[j];
                let turn_deg = super::gates::euler(joint.rotation);
                let offset = [joint.translation.x - rest[0], joint.translation.y - rest[1], joint.translation.z - rest[2]];
                let mut key = vec![("time".to_owned(), float(f64::from(at) / 60.0)), ("rotation".to_owned(), array(turn_deg.iter().map(|v| float(*v)).collect()))];
                if offset.iter().any(|v| v.abs() > 1e-6) {
                    key.push(("offset".to_owned(), array(offset.iter().map(|v| float(f64::from(*v))).collect())));
                }
                keys[j].push(Value::Object(key.into_iter().collect()));
            }
        }
        {
            let tracks = names.iter().zip(keys).map(|(n, k)| object([("bone", string(n.as_str())), ("keys", array(k))])).collect();
            clips.push(object([("name", string(format!("{option}_{}", label.replace(' ', "_")))), ("duration", float(f64::from(RECORD) / 60.0)), ("tracks", array(tracks))]));
        }
        let weight = |layer: &str| animator.layer_weights().into_iter().find(|(named, _, _)| named == layer).map_or(0.0, |(_, value, _)| value);
        worst.layers = (weight("carry"), weight("side_carry"));
        out.push((label, worst));
    }
    Some((out, clips))
}

fn gate(fails: &mut Vec<String>, ok: bool, line: String) {
    println!("GATE {} {line}", if ok { "PASS" } else { "FAIL" });
    if !ok {
        fails.push(line);
    }
}

#[test]
fn the_held_weapon_is_carried_two_handed_low_or_one_handed_at_the_side() {
    let mut fails = Vec::new();
    let mut clips = Vec::new();
    for (option, two) in [("m4_rifle", true), ("pistol", false)] {
        let Some((states, made)) = measure("held-carry-gates-soldier", option, two) else { return };
        clips.extend(made);
        for (label, w) in states {
            let p = format!("{option} {label}");
            let fingers = w.finger_bend <= FINGER_BEND && w.finger_along <= FINGER_ALONG && w.finger_over > 0.0;
            gate(&mut fails, w.wrist_r <= HAND_MISS, format!("{p}: right hand's grip {:.2} cm from grip_r (at most 1)", w.wrist_r * 100.0));
            gate(&mut fails, fingers, format!("{p}: index finger bend {:.0} deg (at most {FINGER_BEND}), {:.0} deg off the bore (at most {FINGER_ALONG}), {:.1} cm over the trigger pivot (above 0)", w.finger_bend, w.finger_along, w.finger_over * 100.0));
            let want = if two { (1.0, 0.0) } else { (0.0, 1.0) };
            gate(&mut fails, (w.layers.0 - want.0).abs() < 1e-3 && (w.layers.1 - want.1).abs() < 1e-3, format!("{p}: carry layer {:.2}, side_carry layer {:.2} (the weapon's hands.carry wants {:.0} and {:.0})", w.layers.0, w.layers.1, want.0, want.1));
            gate(&mut fails, w.arm.0 >= 0.0, format!("{p}: arm clearance {:+.1} cm ({}; at least 0)", w.arm.0 * 100.0, w.arm.1));
            gate(&mut fails, w.neck.ok(), format!("{p}: worst {}", w.neck.line()));
            let (ok, line) = stretch_line(&format!("{p}, worst"), w.stretch);
            gate(&mut fails, ok, line);
            let (ok, line) = limits_line(&w.past);
            gate(&mut fails, ok, format!("{p}: {line}"));
            if two {
                let (ok, line) = clavicles_line(w.clavicles);
                gate(&mut fails, ok, format!("{p}: worst {line}"));
                gate(&mut fails, w.chest_right.0 >= CHEST_RIGHT.0 && w.chest_right.1 <= CHEST_RIGHT.1, format!("{p}: chest turned {:.1} to {:.1} deg right of the root ({} to {})", w.chest_right.0, w.chest_right.1, CHEST_RIGHT.0, CHEST_RIGHT.1));
                gate(&mut fails, w.vest.0 <= TOUCH && w.vest.0 >= -PRESS_MAX && w.vest.1 >= CONTACT_LENGTH, format!("{p}: rifle on the vest: least gap {:+.2} cm (at most {:.1}, at least {:+.1}), within {:.0} cm of it over {:.1} cm (at least {:.0})", w.vest.0 * 100.0, TOUCH * 100.0, -PRESS_MAX * 100.0, ALONG * 100.0, w.vest.1 * 100.0, CONTACT_LENGTH * 100.0));
                gate(&mut fails, w.wrist_l <= HAND_MISS, format!("{p}: left wrist {:.2} cm from foregrip_l (at most 1)", w.wrist_l * 100.0));
                gate(&mut fails, w.pitch.0 >= PITCH.0 && w.pitch.1 <= PITCH.1, format!("{p}: muzzle {:.1} to {:.1} deg down ({} to {})", w.pitch.0, w.pitch.1, PITCH.0, PITCH.1));
                gate(&mut fails, w.yaw.0 >= YAW.0 && w.yaw.1 <= YAW.1, format!("{p}: muzzle {:.1} to {:.1} deg across to the left ({} to {})", w.yaw.0, w.yaw.1, YAW.0, YAW.1));
                gate(&mut fails, w.butt_y.0 >= BUTT_Y.0 && w.butt_y.1 <= BUTT_Y.1 && w.butt_x < 0.0, format!("{p}: butt {:.2} to {:.2} m high ({} to {}), {:+.2} m to the left at most (right side: below 0)", w.butt_y.0, w.butt_y.1, BUTT_Y.0, BUTT_Y.1, w.butt_x));
                gate(&mut fails, w.butt_front.0 >= BUTT_IN && w.butt_front.1 <= BUTT_OUT, format!("{p}: butt {:+.1} to {:+.1} cm off the carrier's front ({:+.1} to {:+.1})", w.butt_front.0 * 100.0, w.butt_front.1 * 100.0, BUTT_IN * 100.0, BUTT_OUT * 100.0));
            } else {
                gate(&mut fails, w.pitch.0 >= PISTOL_DOWN, format!("{p}: muzzle {:.1} to {:.1} deg down (at least {PISTOL_DOWN})", w.pitch.0, w.pitch.1));
            }
        }
    }
    let doc = object([("format", string("genos-clip-set")), ("version", genos_mcp::json::int(1)), ("clips", array(clips))]);
    let dir = genos_scene_lib::repo_root().join("genos-debug/soldier/a6");
    std::fs::create_dir_all(&dir).expect("the a6 folder");
    std::fs::write(dir.join("editor_carry.clips"), genos_mcp::json::encode(&doc)).expect("write the posed clips");
    assert!(fails.is_empty(), "the held weapon's carry fails: {fails:?}");
}
