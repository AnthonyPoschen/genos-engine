//! Gates for the held weapon's hand actions on the dressed soldier (weapons
//! phase 3). One test, so the soldier document is not shared between
//! threads. It prints one `GATE` line per check.
//!
//! - Reuse: the same human clip keeps the left wrist on its grip within 1 cm
//!   while the reach holds it (weight 1): `rack_handle` on the M4 (top
//!   handle) and on the side-handle fixture
//!   (`assets/test/meshes/test_side_rifle.json`, the handle 10 cm forward on
//!   the left), `rack_slide` and `slide_release` on the pistol, and every
//!   other action on the M4. The grip is measured on the DRAWN part (the role
//!   bone's frame after the socket's rest frame and the clip's wrist offset),
//!   not on the IK's target.
//! - Reload rules: a magazine with rounds left and a round chambered plays
//!   the tactical change (no rack); a locked bolt plays the empty change, and
//!   after it the bolt is forward on a loaded chamber; an empty chamber with
//!   the bolt forward plays a magazine change then a rack.
//! - Smoothness: no character joint's turn speed changes by more than 2
//!   degrees a tick from one tick to the next through an action and its
//!   blends (the hand's IK ramps in and out; a pop is a speed step).
//! - Travel: every part's value, not held inside its travel, stays inside it.
//!
//! Calibration (each must fail): the side rifle racked with the action
//! hand's IK off (the clip's own arm goes to the M4's handle); the M4's
//! `handle` grip mapped to the bolt catch button; the reach ramps cut to
//! one tick.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::collections::BTreeMap;

use genos_scene::animator::Animator;
use genos_scene::{AnimFrame, PoseSource, Quat, Skeleton, Vec3};
use genos_weapons::hands::{HandClip, HandKind};
use genos_weapons::motion;
use genos_weapons::state::{Bolt, Chamber};
use genos_weapons::Mechanism;

use super::{anim_params, lock, view_pose, ANIMATOR_CLIP, SHARED};
use crate::held_weapon::{frame_of, HeldWeapon, REACH};

const SOLDIER: &str = "assets/source/soldier/dressed_cage.gmesh";
const TICK: f64 = 1.0 / 60.0;
const HAND_MISS: f32 = 0.01;
const JUMP: f32 = 2.0;

struct Bound {
    animator: Animator,
    clips: Vec<genos_load::Clip>,
    rest: super::Rest,
    skeleton: Skeleton,
    mesh: genos_meshkernel::Mesh,
}

impl Bound {
    fn source(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest.0, rest_r: &self.rest.1, rest_s: &self.rest.2 }
    }

    fn slot(&self, name: &str) -> usize {
        self.skeleton.joints().iter().position(|j| j.name == name).expect(name)
    }
}

/// The dressed soldier holding `option`, its animator and its held weapon. `None` without the LFS bytes.
fn soldier(option: &str) -> Option<(Bound, HeldWeapon)> {
    let root = genos_scene_lib::repo_root();
    if std::fs::read(root.join(SOLDIER)).map_or(true, |b| b.starts_with(b"version https://git-lfs")) {
        return None;
    }
    // Its own name: the slot-hide tests open the same file as `dressed_cage` on another thread.
    let name = "held-weapon-gates-soldier".to_owned();
    let run = |tool: &str, args: String| crate::mesh_documents::run(None, tool, &genos_mcp::json::parse(&args).expect("json")).expect("a document tool");
    if crate::mesh_snapshot::view_revision(&name).is_none() {
        run("mesh_doc_open", format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        let path = root.join(SOLDIER).display().to_string();
        run("mesh_doc_command", format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{path}"}}}}"#)).expect("load the soldier");
    }
    crate::held::view_wear(&name, "weapon", option).expect("wear");
    anim_params(&name, &BTreeMap::new()).expect("params");
    let _ = view_pose(&name, ANIMATOR_CLIP, 0.0).expect("build the animator");
    let weapon = crate::held_weapon::snapshot(&name).expect("a held weapon with a mechanism");
    // The native store first, then the shared rigs: the order view_pose takes them in (the other order deadlocks a parallel test).
    let mesh = lock(&crate::mesh_documents::tools::NATIVE).as_ref()?.value(&name).ok()?.clone();
    let cache = lock(&SHARED);
    let shared = cache.get(&name)?;
    let Some(Ok((animator, _))) = &shared.animator else { return None };
    Some((Bound { animator: animator.clone(), clips: shared.all.clone(), rest: shared.rest.clone(), skeleton: shared.rig.skeleton.clone(), mesh }, weapon))
}

/// What one run of an action measured.
#[derive(Default)]
struct Trace {
    /// The worst wrist miss from the drawn grip while the reach is full, and where.
    miss: f32,
    at: String,
    /// The worst change of a joint's turn speed in one tick (degrees a tick), and where.
    jump: f32,
    jump_at: String,
    /// The worst part value outside its travel (m or degrees).
    travel: f64,
    ticks_full: u32,
    kinds: Vec<&'static str>,
}

fn rotvec_deg(q: Quat) -> Vec3 {
    let q = if q.w < 0.0 { Quat::new(-q.x, -q.y, -q.z, -q.w) } else { q };
    let s = (q.x * q.x + q.y * q.y + q.z * q.z).sqrt();
    if s < 1e-7 {
        return Vec3::new(q.x, q.y, q.z) * (2.0_f32.to_degrees());
    }
    let angle = 2.0 * s.atan2(q.w);
    Vec3::new(q.x, q.y, q.z) * (angle.to_degrees() / s)
}

fn mul(a: Quat, b: Quat) -> Quat {
    Quat::new(a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y, a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x, a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w, a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z)
}

fn conj(q: Quat) -> Quat {
    Quat::new(-q.x, -q.y, -q.z, q.w)
}

/// Play `start` on `weapon` from a settled aim and measure until it has
/// ended. `ik` false turns the action hand's IK off. `truth` names the
/// socket each grip is measured on, when it is not the weapon's own mapping.
fn act(b: &Bound, weapon: &mut HeldWeapon, start: &dyn Fn(&mut HeldWeapon, &mut Animator) -> Result<String, String>, ik: bool, truth: &[(&str, &str)]) -> Trace {
    let mut animator = b.animator.clone();
    for (k, v) in [("aiming", 1.0), ("hold", 1.0), ("grip", 1.0)] {
        animator.set(k, v).expect(k);
    }
    let hand = b.slot("hand_l");
    let mut frames = Vec::new();
    let mut trace = Trace::default();
    let mut last: Option<Vec<Quat>> = None;
    let mut speed: Option<Vec<Vec3>> = None;
    let mut started = false;
    let mut idle = 0;
    let mut tick = 0_u32;
    while tick < 60 * 12 {
        if tick == 40 {
            start(weapon, &mut animator).expect("start the action");
            started = true;
        }
        weapon.pre_tick(&mut animator, TICK);
        if !ik {
            animator.set(REACH, 0.0).expect("reach");
        }
        animator.set_frame_dt(1.0 / 60.0);
        let pose = animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
        genos_scene::ik::world(&b.skeleton, &pose, &mut frames);
        weapon.post_tick(&frames);
        if let Some((kind, _, _)) = weapon.action() {
            if trace.kinds.last() != Some(&kind.name()) {
                trace.kinds.push(kind.name());
            }
        }
        // The wrist on the drawn grip while the reach is full.
        if let (Some(grip), true) = (weapon.reaching.grip.clone(), weapon.reaching.hold >= 0.999) {
            let socket_name = truth.iter().find(|(g, _)| *g == grip).map_or_else(|| weapon.mech.hands.socket(&grip).expect("grip socket").to_owned(), |(_, s)| (*s).to_owned());
            let (bone, rest) = weapon.socket(&socket_name).expect("socket");
            let drawn = weapon.part_frames(&frames).into_iter().find(|(b2, _)| Some(b2.as_str()) == bone).map(|(_, f)| f).or_else(|| weapon.world(&frames)).expect("frame");
            let clip = weapon.action().map(|(_, c, _)| c.to_owned()).unwrap_or_default();
            let wrist_off = weapon.clips().get(&clip).and_then(|c| c.reach.iter().find(|r| r.grip == grip)).map_or([0.0; 3], |r| r.wrist);
            let want = drawn.then(frame_of(rest)).point(Vec3::new(genos_math::f32_from_f64(wrist_off[0]), genos_math::f32_from_f64(wrist_off[1]), genos_math::f32_from_f64(wrist_off[2])));
            let miss = (frames[hand].1 - want).length();
            trace.ticks_full += 1;
            if miss > trace.miss {
                trace.miss = miss;
                trace.at = format!("{clip} {grip} t {:.3}", weapon.action().map_or(0.0, |a| a.2));
            }
        }
        // Each joint's turn speed and its change.
        let turns: Vec<Quat> = frames.iter().map(|(q, _)| *q).collect();
        if let Some(prev) = &last {
            let now: Vec<Vec3> = turns.iter().zip(prev).map(|(q, p)| rotvec_deg(mul(*q, conj(*p)))).collect();
            if let (Some(before), true) = (&speed, started) {
                for (j, (a, c)) in now.iter().zip(before).enumerate() {
                    let d = (*a - *c).length();
                    if d > trace.jump {
                        trace.jump = d;
                        trace.jump_at = format!("{} tick {}", b.skeleton.joints()[j].name, tick - 40);
                    }
                }
            }
            speed = Some(now);
        }
        last = Some(turns);
        for (role, v) in weapon.values_unclamped() {
            if let Some(rig) = weapon.mech.rig(role) {
                trace.travel = trace.travel.max(rig.travel[0] - v).max(v - rig.travel[1]);
            }
        }
        if started && weapon.action().is_none() && !animator.busy(crate::held_weapon::ACTION_LAYER) {
            idle += 1;
            if idle > 20 {
                break;
            }
        }
        tick += 1;
    }
    trace
}

fn gate(fails: &mut Vec<String>, ok: bool, line: String) {
    println!("GATE {} {line}", if ok { "PASS" } else { "FAIL" });
    if !ok {
        fails.push(line);
    }
}

fn calib(fails: &mut Vec<String>, caught: bool, line: &str) {
    println!("CALIBRATION {} {line}", if caught { "CAUGHT" } else { "MISSED" });
    if !caught {
        fails.push(format!("calibration missed: {line}"));
    }
}

/// The side-handle fixture held as the soldier holds a rifle, with the soldier's human clips.
fn side_rifle(b: &Bound, like: &HeldWeapon) -> HeldWeapon {
    let root = genos_scene_lib::repo_root();
    let mech = Mechanism::parse(&std::fs::read_to_string(root.join("assets/test/weapons/test_side_rifle.weapon")).expect("the fixture")).expect("parse");
    let doc = genos_meshkernel::Mesh::load_text(&std::fs::read_to_string(root.join(&mech.mesh_path)).expect("the fixture mesh")).expect("load");
    let (bone, local) = crate::held::hold_on(&b.mesh, "weapon", &doc).expect("held");
    HeldWeapon::new(mech, &doc, b.slot(&bone), local, Some(b.slot("hand_l")), like.clips().clone())
}

fn with_clips(w: &HeldWeapon, edit: &dyn Fn(&mut HandClip)) -> BTreeMap<String, HandClip> {
    let mut clips = w.clips().clone();
    for c in clips.values_mut() {
        edit(c);
    }
    clips
}

#[test]
fn the_held_weapons_hand_actions_keep_the_hand_on_the_moving_grip_and_follow_the_reload_rules() {
    let Some((rifle_b, m4)) = soldier("m4_rifle") else { return };
    let mut fails = Vec::new();
    let line = |t: &Trace| format!("wrist {:.2} cm from the grip over {} full-reach ticks (at most 1; worst {}), joint speed change {:.2} deg/tick (at most 2; {}), travel over by {:.4}", t.miss * 100.0, t.ticks_full, t.at, t.jump, t.jump_at, t.travel);
    let ok = |t: &Trace| t.miss <= HAND_MISS && t.jump <= JUMP && t.travel <= 1e-9 && t.ticks_full > 0;
    // Reuse: rack_handle on the M4 and on the side handle.
    let rack = |w: &mut HeldWeapon, a: &mut Animator| w.start(HandKind::Rack, a);
    let t = act(&rifle_b, &mut m4.clone(), &rack, true, &[]);
    gate(&mut fails, ok(&t), format!("m4 rack_handle: {}", line(&t)));
    let side = side_rifle(&rifle_b, &m4);
    let t = act(&rifle_b, &mut side.clone(), &rack, true, &[]);
    gate(&mut fails, ok(&t), format!("side rifle rack_handle: {}", line(&t)));
    let off = act(&rifle_b, &mut side.clone(), &rack, false, &[]);
    calib(&mut fails, off.miss > HAND_MISS, &format!("side rifle rack_handle without the hand's IK: wrist {:.2} cm from the handle", off.miss * 100.0));
    let mut wrong = m4.clone();
    wrong.mech.hands.grips.retain(|(g, _)| g != "handle");
    wrong.mech.hands.grips.push(("handle".into(), "bolt_catch_button".into()));
    // The miss is measured on the real handle socket.
    let t2 = act(&rifle_b, &mut wrong, &rack, true, &[("handle", "charging_handle_grab")]);
    calib(&mut fails, t2.miss > HAND_MISS || t2.ticks_full == 0, &format!("m4 handle grip on the bolt catch button: wrist {:.2} cm from the measured grip", t2.miss * 100.0));
    let abrupt = with_clips(&m4, &|c: &mut HandClip| {
        for r in &mut c.reach {
            r.start = r.on - 1.0 / 60.0;
            r.end = r.off + 1.0 / 60.0;
        }
    });
    let doc = genos_meshkernel::Mesh::load_text(&std::fs::read_to_string(genos_scene_lib::repo_root().join(&side.mech.mesh_path)).expect("mesh")).expect("load");
    let mut cut = HeldWeapon::new(side.mech.clone(), &doc, side.joint, side.local, side.hand, abrupt);
    let t3 = act(&rifle_b, &mut cut, &rack, true, &[]);
    calib(&mut fails, t3.jump > JUMP, &format!("side rifle rack_handle with one-tick reach ramps: joint speed change {:.2} deg/tick ({})", t3.jump, t3.jump_at));
    let mut short = side.clone();
    if let Some(rig) = short.mech.roles.iter_mut().find(|r| r.role == genos_weapons::Role::BoltCarrier) {
        rig.travel = [0.0, 0.05];
    }
    let t4 = act(&rifle_b, &mut short, &rack, true, &[]);
    calib(&mut fails, t4.travel > 1e-9, &format!("side rifle rack_handle with the carrier's travel cut to 5 cm: {:.4} m over", t4.travel));
    // Every other rifle action on the M4.
    let mut empty = m4.clone();
    empty.state.mag = Some(0);
    empty.state.chamber = Chamber::Empty;
    empty.state.bolt = Bolt::LockedBack;
    let t = act(&rifle_b, &mut empty.clone(), &|w: &mut HeldWeapon, a: &mut Animator| w.start(HandKind::Release, a), true, &[]);
    gate(&mut fails, ok(&t), format!("m4 bolt_catch_press: {}", line(&t)));
    // Reload rules.
    let mut partial = m4.clone();
    partial.state.mag = Some(10);
    let mut w = partial.clone();
    let t = act(&rifle_b, &mut w, &|w: &mut HeldWeapon, a: &mut Animator| w.reload(a), true, &[]);
    let cap = w.mech.capacity;
    gate(&mut fails, ok(&t) && t.kinds == ["mag_tactical"] && w.state.mag == Some(cap) && w.state.chamber == Chamber::Loaded && w.state.bolt == Bolt::Forward,
        format!("m4 reload, 10 left and a round chambered: plays {:?} (tactical), after mag {:?}/{cap}, chamber {:?}, bolt {:?}; {}", t.kinds, w.state.mag, w.state.chamber, w.state.bolt, line(&t)));
    let mut w = empty.clone();
    let t = act(&rifle_b, &mut w, &|w: &mut HeldWeapon, a: &mut Animator| w.reload(a), true, &[]);
    let carrier = motion::role_values(&w.mech, &w.state, w.now, &[]).into_iter().find(|(r, _)| *r == w.mech.cycles).map_or(-1.0, |(_, v)| v);
    gate(&mut fails, ok(&t) && t.kinds == ["mag_empty"] && w.state.mag == Some(cap - 1) && w.state.chamber == Chamber::Loaded && w.state.bolt == Bolt::Forward && carrier.abs() < 1e-9,
        format!("m4 reload, bolt locked: plays {:?} (empty, ends with the bolt catch), after mag {:?}, chamber {:?}, bolt {:?}, carrier at {carrier:.4} m; {}", t.kinds, w.state.mag, w.state.chamber, w.state.bolt, line(&t)));
    let mut w = m4.clone();
    w.state.mag = None;
    w.state.chamber = Chamber::Empty;
    let t = act(&rifle_b, &mut w, &|w: &mut HeldWeapon, a: &mut Animator| w.reload(a), true, &[]);
    gate(&mut fails, ok(&t) && t.kinds == ["mag_tactical", "rack"] && w.state.chamber == Chamber::Loaded && w.state.mag == Some(cap - 1),
        format!("m4 reload, no magazine and an empty chamber: plays {:?}, after mag {:?}, chamber {:?}; {}", t.kinds, w.state.mag, w.state.chamber, line(&t)));
    // The pistol.
    let Some((pistol_b, pistol)) = soldier("pistol") else { return };
    let t = act(&pistol_b, &mut pistol.clone(), &|w: &mut HeldWeapon, a: &mut Animator| w.start(HandKind::Rack, a), true, &[]);
    gate(&mut fails, ok(&t), format!("pistol rack_slide: {}", line(&t)));
    let mut locked = pistol.clone();
    locked.state.mag = Some(0);
    locked.state.chamber = Chamber::Empty;
    locked.state.bolt = Bolt::LockedBack;
    let t = act(&pistol_b, &mut locked.clone(), &|w: &mut HeldWeapon, a: &mut Animator| w.start(HandKind::Release, a), true, &[]);
    gate(&mut fails, ok(&t), format!("pistol slide_release: {}", line(&t)));
    let mut w = locked.clone();
    let t = act(&pistol_b, &mut w, &|w: &mut HeldWeapon, a: &mut Animator| w.reload(a), true, &[]);
    gate(&mut fails, ok(&t) && t.kinds == ["mag_empty"] && w.state.bolt == Bolt::Forward && w.state.chamber == Chamber::Loaded,
        format!("pistol reload, slide locked: plays {:?}, after chamber {:?}, bolt {:?}; {}", t.kinds, w.state.chamber, w.state.bolt, line(&t)));
    assert!(fails.is_empty(), "held weapon gates fail: {fails:?}");
}
