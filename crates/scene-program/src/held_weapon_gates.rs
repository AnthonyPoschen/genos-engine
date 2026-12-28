//! Gates for the held weapon's hand actions on the dressed soldier (weapons
//! phases 3 and 4). One test, so the soldier document is not shared between
//! threads. It prints one `GATE` line per check.
//!
//! - Carry: without the IK, the left wrist within 1 cm of the held M4's
//!   resolved `foregrip_l` (its fitted vertical grip's, not the handguard's)
//!   while idle, walking, running and crouch-walking.
//! - Reuse: the same human clip keeps the left wrist on its grip within 1 cm
//!   while the reach holds it (weight 1): `rack_handle` on the M4 (top
//!   handle) and on the side-handle fixture
//!   (`assets/test/meshes/test_side_rifle.json`, the handle 10 cm forward on
//!   the left, its grab socket turned 90 degrees), `rack_slide` and
//!   `slide_release` on the pistol, and every other action on the M4. The
//!   grip is measured on the DRAWN part (the role bone's frame after the
//!   socket's rest frame and the clip's wrist offset), not on the IK's target.
//! - Hand turn: while the reach holds a grip, the hand's turn is within 15
//!   degrees of the drawn grip socket's turn after the clip's hand turn in
//!   that socket's frame (the side-handle rifle's hand turns with its socket;
//!   the pistol's overhand rack).
//! - Reload rules: a magazine with rounds left and a round chambered plays
//!   the tactical change (no rack); a locked bolt plays the empty change, and
//!   after it the bolt is forward on a loaded chamber; an empty chamber with
//!   the bolt forward plays a magazine change then a rack.
//! - Magazines: the empty change lets the old magazine fall from the hand
//!   (it reaches the ground); the tactical change keeps one magazine in the
//!   hand from the well to the pouch and back; with no magazine in, the
//!   magazine sits in the pouch, never at its full travel under the weapon;
//!   no magazine moves more than 10 cm in a tick (no pop).
//! - Live round: a rack on a loaded chamber throws a round from the port; a
//!   rack on an empty chamber throws none.
//! - Replication: a remote client that sets the server's state each tick
//!   draws the owner's arm and parts (every joint within 0.1 mm and 0.05
//!   degrees) through a rack, after a predicted shot the server refused.
//! - Smoothness: no character joint's turn speed changes by more than 2
//!   degrees a tick from one tick to the next through an action and its
//!   blends (the hand's IK ramps in and out; a pop is a speed step).
//! - Travel: every part's value, not held inside its travel, stays inside it.
//!
//! Calibration (each must fail): the side rifle racked with the action
//! hand's IK off; the M4's `handle` grip mapped to the bolt catch button; the
//! reach ramps cut to one tick; the carrier's travel cut; the side rifle with
//! the hand's turn off; the empty change with no `drop` marker; no pouch;
//! the ejection socket missing; a remote that drops the hand action.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::collections::BTreeMap;

use genos_scene::animator::Animator;
use genos_scene::{AnimFrame, PoseSource, Quat, Skeleton, Vec3};
use genos_weapons::hands::{self, HandClip, HandKind};
use genos_weapons::state::{Bolt, Chamber, Event, WeaponState};
use genos_weapons::{casing, motion, net, Mechanism, Role};

use super::{anim_params, lock, view_pose, ANIMATOR_CLIP, SHARED};
use crate::held_weapon::{frame_of, HeldWeapon, GRIP_TARGET, REACH};

const SOLDIER: &str = "assets/source/soldier/dressed_cage.gmesh";
const TICK: f64 = 1.0 / 60.0;
const HAND_MISS: f32 = 0.01;
const JUMP: f32 = 2.0;
const TURN: f32 = 15.0;
const MAG_STEP: f32 = 0.10;

pub(super) struct Bound {
    pub(super) animator: Animator,
    pub(super) clips: Vec<genos_load::Clip>,
    pub(super) rest: super::Rest,
    pub(super) skeleton: Skeleton,
    pub(super) mesh: genos_meshkernel::Mesh,
}

impl Bound {
    pub(super) fn source(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest.0, rest_r: &self.rest.1, rest_s: &self.rest.2 }
    }

    pub(super) fn slot(&self, name: &str) -> usize {
        self.skeleton.joints().iter().position(|j| j.name == name).expect(name)
    }

    fn slots(&self) -> BTreeMap<String, usize> {
        self.skeleton.joints().iter().enumerate().map(|(i, j)| (j.name.clone(), i)).collect()
    }

    fn animator(&self) -> Animator {
        let mut animator = self.animator.clone();
        for (k, v) in [("aiming", 1.0), ("hold", 1.0), ("grip", 1.0)] {
            animator.set(k, v).expect(k);
        }
        animator
    }
}

/// The dressed soldier holding `option`, its animator and its held weapon. `None` without the LFS bytes.
pub(super) fn soldier(option: &str) -> Option<(Bound, HeldWeapon)> {
    soldier_as("held-weapon-gates-soldier", option)
}

/// [`soldier`] as the viewer document `name` (one name per test thread).
pub(super) fn soldier_as(name: &str, option: &str) -> Option<(Bound, HeldWeapon)> {
    let root = genos_scene_lib::repo_root();
    if std::fs::read(root.join(SOLDIER)).map_or(true, |b| b.starts_with(b"version https://git-lfs")) {
        return None;
    }
    // Its own name: the slot-hide tests open the same file as `dressed_cage` on another thread.
    let name = name.to_owned();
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
    /// The worst hand turn off the drawn grip's turn while the reach is full (degrees), and where.
    turn: f32,
    turn_at: String,
    /// The worst change of a joint's turn speed in one tick (degrees a tick), and where.
    jump: f32,
    jump_at: String,
    /// The worst part value outside its travel (m or degrees).
    travel: f64,
    ticks_full: u32,
    kinds: Vec<&'static str>,
    /// The worst step of a magazine in one tick (m), and where.
    mag_step: f32,
    mag_step_at: String,
    /// The dropped magazine's lowest height (m), when one fell.
    drop_low: Option<f32>,
    /// The worst distance between the two magazines while none falls (m).
    apart: f32,
    /// The least distance (m) of the magazine from where it hangs at full
    /// travel, while it is out of the weapon and out of the hand.
    hang: Option<f32>,
    /// A live round: its first point's distance from the port, and how far it went in 0.3 s (m).
    round: Option<(f32, f32)>,
    /// The right hand's windows (`reach_right`, the clip's own keys): the
    /// worst wrist miss from the drawn grip while a window is full, the
    /// ticks measured, and the miss on the tick nearest the `pull` marker.
    right_miss: f32,
    right_ticks: u32,
    right_pull: Option<(f32, f64)>,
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

fn angle_deg(a: Quat, b: Quat) -> f32 {
    rotvec_deg(mul(a, conj(b))).length()
}

fn v3(p: [f64; 3]) -> Vec3 {
    let f = genos_math::f32_from_f64;
    Vec3::new(f(p[0]), f(p[1]), f(p[2]))
}

/// How a run plays: the hand's IK, the hand's turn, and the socket each grip is measured on.
#[derive(Clone, Copy)]
struct Opts<'a> {
    ik: bool,
    turn: bool,
    truth: &'a [(&'a str, &'a str)],
}

const ON: Opts<'static> = Opts { ik: true, turn: true, truth: &[] };

/// Play `start` on `weapon` from a settled aim and measure until it has ended.
fn act(b: &Bound, weapon: &mut HeldWeapon, start: &dyn Fn(&mut HeldWeapon) -> Result<String, String>, o: Opts<'_>) -> Trace {
    let mut animator = b.animator();
    let hand = b.slot("hand_l");
    let hand_r = b.slot("hand_r");
    let mut frames = Vec::new();
    let mut trace = Trace::default();
    let mut last: Option<Vec<Quat>> = None;
    let mut speed: Option<Vec<Vec3>> = None;
    let mut mags: Option<(Vec3, Vec3, bool)> = None;
    let mut started = false;
    let mut idle = 0;
    let mut tick = 0_u32;
    let mag_point = v3(weapon.mag_point());
    let rig_mag = weapon.mech.rig(Role::Magazine).cloned();
    while tick < 60 * 12 {
        if tick == 40 {
            start(weapon).expect("start the action");
            started = true;
        }
        weapon.pre_tick(&mut animator, TICK);
        if !o.ik {
            animator.set(REACH, 0.0).expect("reach");
        }
        if !o.turn {
            animator.set_socket_turn(GRIP_TARGET, None);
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
        let parts = weapon.part_frames(&frames);
        // The wrist on the drawn grip, and the hand's turn, while the reach is full.
        if let (Some(grip), true) = (weapon.reaching.grip.clone(), weapon.reaching.hold >= 0.999) {
            let socket_name = o.truth.iter().find(|(g, _)| *g == grip).map_or_else(|| weapon.mech.hands.socket(&grip).expect("grip socket").to_owned(), |(_, s)| (*s).to_owned());
            let (bone, rest) = weapon.socket(&socket_name).expect("socket");
            // The hand holds the spare magazine (the main one may lie on the ground).
            let spare = rig_mag.as_ref().filter(|r| Some(r.bone.as_str()) == bone).and_then(|_| weapon.spare_frame(&frames));
            let drawn = spare.or_else(|| parts.iter().find(|(b2, _)| Some(b2.as_str()) == bone).map(|(_, f)| *f)).or_else(|| weapon.world(&frames)).expect("frame");
            let clip = weapon.action().map(|(_, c, _)| c.to_owned()).unwrap_or_default();
            let reach = weapon.clips().get(&clip).and_then(|c| c.reach.iter().find(|r| r.grip == grip)).cloned();
            let socket = drawn.then(frame_of(rest));
            let want = socket.point(v3(reach.as_ref().map_or([0.0; 3], |r| r.wrist)));
            let miss = (frames[hand].1 - want).length();
            trace.ticks_full += 1;
            let when = format!("{clip} {grip} t {:.3}", weapon.action().map_or(0.0, |a| a.2));
            if miss > trace.miss {
                trace.miss = miss;
                trace.at.clone_from(&when);
            }
            if let Some(q) = reach.and_then(|r| r.hand) {
                let f = genos_math::f32_from_f64;
                let want = mul(socket.rotation, Quat::new(f(q[0]), f(q[1]), f(q[2]), f(q[3])));
                let off = angle_deg(frames[hand].0, want);
                if off > trace.turn {
                    trace.turn = off;
                    trace.turn_at = when;
                }
            }
        }
        // The right hand on its grip while a `reach_right` window is full.
        if let Some((name, t_clip)) = weapon.action().map(|(_, c, t)| (c.to_owned(), t)) {
            let clip = weapon.clips().get(&name).cloned();
            for r in clip.iter().flat_map(|c| c.reach_right.iter()).filter(|r| (r.on..=r.off).contains(&t_clip)) {
                let socket_name = weapon.mech.hands.socket(&r.grip).expect("grip socket").to_owned();
                let (bone, rest) = weapon.socket(&socket_name).expect("socket");
                let drawn = parts.iter().find(|(b2, _)| Some(b2.as_str()) == bone).map(|(_, f)| *f).or_else(|| weapon.world(&frames)).expect("frame");
                let miss = (frames[hand_r].1 - drawn.then(frame_of(rest)).point(v3(r.wrist))).length();
                trace.right_miss = trace.right_miss.max(miss);
                trace.right_ticks += 1;
                if let Some(pull) = clip.as_ref().and_then(|c| c.marker("pull")) {
                    let gap = (t_clip - pull).abs();
                    if trace.right_pull.is_none_or(|(_, g)| gap < g) {
                        trace.right_pull = Some((miss, gap));
                    }
                }
            }
        }
        // The magazines: steps, the drop, the pouch.
        if let (Some(rig), Some(world)) = (rig_mag.as_ref(), weapon.world(&frames)) {
            let main = parts.iter().find(|(b2, _)| *b2 == rig.bone).map(|(_, f)| f.point(mag_point));
            let spare = weapon.spare_frame(&frames).map(|f| f.point(mag_point));
            if let (Some(main), Some(spare)) = (main, spare) {
                let falling = weapon.dropping();
                if let (Some((m0, s0, fell)), true) = (mags, started) {
                    // The spare leaves the hand for the pouch on the tick the old one falls; the old one comes back seated when its time on the ground ends.
                    let step_main = if fell && !falling { 0.0 } else { (main - m0).length() };
                    let step_spare = if falling && !fell { 0.0 } else { (spare - s0).length() };
                    let step = step_main.max(step_spare);
                    if step > trace.mag_step {
                        trace.mag_step = step;
                        trace.mag_step_at = format!("tick {} {}", tick, if step_main >= step_spare { "main" } else { "spare" });
                    }
                }
                mags = Some((main, spare, falling));
                if falling {
                    trace.drop_low = Some(trace.drop_low.map_or(main.y, |l: f32| l.min(main.y)));
                } else {
                    trace.apart = trace.apart.max((main - spare).length());
                }
                let carried = weapon.action().is_some_and(|(_, c, t)| weapon.clips().get(c).is_some_and(|c| c.carries(t)));
                if weapon.state.mag.is_none() && !carried && !falling {
                    let value = weapon.values().iter().find(|(r, _)| *r == Role::Magazine).map_or(rig.rest, |(_, v)| *v);
                    let hanging = world.then(frame_of(motion::rig_transform(rig, value))).point(mag_point);
                    let d = (main - hanging).length();
                    trace.hang = Some(trace.hang.map_or(d, |h: f32| h.min(d)));
                }
            }
        }
        // A live round from the port.
        if let (Some((_, c)), Some(world)) = (weapon.round, weapon.world(&frames)) {
            if let (Some(at), Some((bone, rest))) = (casing::at(&c, 0.0, weapon.now), weapon.socket(&weapon.mech.ejection.socket.clone())) {
                let age = weapon.now - c.spawn;
                let port_f = bone.and_then(|bn| parts.iter().find(|(b2, _)| b2 == bn).map(|(_, f)| *f)).unwrap_or(world).then(frame_of(rest));
                let first = trace.round.map_or_else(|| (v3(c.pos) - port_f.translation).length(), |r| r.0);
                let far = if age >= 0.3 { (v3(at.pos) - v3(c.pos)).length() } else { trace.round.map_or(0.0, |r| r.1) };
                trace.round = Some((first, far.max(trace.round.map_or(0.0, |r| r.1))));
            }
        }
        // Each joint's turn speed and its change.
        let turns: Vec<Quat> = frames.iter().map(|(q, _)| *q).collect();
        if let Some(prev) = &last {
            let now: Vec<Vec3> = turns.iter().zip(prev).map(|(q, p)| rotvec_deg(mul(*q, conj(*p)))).collect();
            if let (Some(before), true) = (&speed, started) {
                for (j, (a, c)) in now.iter().zip(before).enumerate() {
                    let d = (*a - *c).length();
                    if std::env::var("HELD_GATE_JOINT").is_ok_and(|n| n == b.skeleton.joints()[j].name) {
                        println!("TRACE tick {} t {:.3} speed {:.2} change {d:.2} reach {:.3}", tick.saturating_sub(40), weapon.action().map_or(-1.0, |x| x.2), a.length(), weapon.reaching.weight);
                    }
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

/// The carry alone (no IK): the worst left-wrist distance (m) from the held
/// weapon's resolved `foregrip_l` (a fitted foregrip's wins) per state.
fn carry(b: &Bound) -> Vec<(&'static str, f32)> {
    let (bone, offset) = b.animator.socket("foregrip_l").expect("the held weapon's foregrip_l socket");
    let hand = b.slot("hand_l");
    let mut out = Vec::new();
    for (label, a, v, c) in [("idle", 0.0, 0.0, 0.0), ("walk f", 0.0, 1.4, 0.0), ("walk l", 90.0, 0.8, 0.0), ("walk b", 180.0, 1.4, 0.0), ("run f", 0.0, 3.8, 0.0), ("run fl", 45.0, 3.0, 0.0), ("sprint", 0.0, 6.0, 0.0), ("crouch walk", 0.0, 1.0, 1.0)] {
        let mut animator = b.animator.clone();
        animator.def.ik.clear();
        for (k, x) in [("move_angle", a), ("speed", v), ("crouch", c)] {
            animator.set(k, x).expect(k);
        }
        let (mut most, mut frames) = (0.0_f32, Vec::new());
        for tick in 0..180 {
            let pose = animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
            if tick < 60 {
                continue;
            }
            genos_scene::ik::world(&b.skeleton, &pose, &mut frames);
            let (q, t) = frames[bone];
            most = most.max((t + q.rotate(offset) - frames[hand].1).length());
        }
        out.push((label, most));
    }
    out
}

/// The worst left-wrist distance (m) from the held weapon's `foregrip_l`
/// with the animator's IK on, per carry state and per aim (pitch, yaw).
fn hands_on(b: &Bound) -> Vec<(String, f32)> {
    let (bone, offset) = b.animator.socket("foregrip_l").expect("the held weapon's foregrip_l socket");
    let hand = b.slot("hand_l");
    let mut out = Vec::new();
    let carry = [("idle", 0.0, 0.0, 0.0), ("walk f", 0.0, 1.4, 0.0), ("run f", 0.0, 3.8, 0.0), ("sprint", 0.0, 6.0, 0.0), ("crouch walk", 0.0, 1.0, 1.0)];
    let aims = [("aim c", 0.0, 0.0), ("aim ul", 40.0, 40.0), ("aim ur", 40.0, -40.0), ("aim dl", -40.0, 40.0), ("aim dr", -40.0, -40.0)];
    let states = carry.iter().map(|(l, a, v, c)| ((*l).to_owned(), vec![("move_angle", *a), ("speed", *v), ("crouch", *c)]))
        .chain(aims.iter().map(|(l, p, y)| ((*l).to_owned(), vec![("aiming", 1.0), ("aim_pitch", *p), ("aim_yaw", *y)])));
    for (label, params) in states {
        let mut animator = b.animator.clone();
        for (k, x) in params {
            animator.set(k, x).expect(k);
        }
        let (mut most, mut frames) = (0.0_f32, Vec::new());
        for tick in 0..180 {
            let pose = animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
            if tick < 60 {
                continue;
            }
            genos_scene::ik::world(&b.skeleton, &pose, &mut frames);
            let (q, t) = frames[bone];
            most = most.max((t + q.rotate(offset) - frames[hand].1).length());
        }
        out.push((label, most));
    }
    out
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
    HeldWeapon::new(mech, &doc, b.slot(&bone), local, Some(b.slot("hand_l")), like.clips().clone()).with_slots(b.slots())
}

fn with_clips(w: &HeldWeapon, edit: &dyn Fn(&mut HandClip)) -> BTreeMap<String, HandClip> {
    let mut clips = w.clips().clone();
    for c in clips.values_mut() {
        edit(c);
    }
    clips
}

/// `w` with its clips edited.
fn reclip(w: &HeldWeapon, doc_path: &str, edit: &dyn Fn(&mut HandClip)) -> HeldWeapon {
    let doc = genos_meshkernel::Mesh::load_text(&std::fs::read_to_string(genos_scene_lib::repo_root().join(doc_path)).expect("mesh")).expect("load");
    let mut out = HeldWeapon::new(w.mech.clone(), &doc, w.joint, w.local, w.hand, with_clips(w, edit)).with_slots(w.slots.clone());
    out.state = w.state;
    out
}

/// Every joint's frame of one tick: position (m) and turn.
type Pose = Vec<(Quat, Vec3)>;
/// Each role bone's frame of one tick.
type Parts = Vec<(String, genos_scene::attach::Frame)>;
/// One presented tick: the owner's and the remote's joints and parts.
type Presented = (u32, Pose, Pose, Parts, Parts);

/// The owner (who predicts) and a remote client over a transport of `LAG`
/// weapon ticks each way; the server steps a tick when the owner's input
/// for it has arrived. The owner fires at tick 100 (the server turned the
/// selector to safe at tick 95: the shot is refused there) and racks at
/// tick 400. The remote presents the server's ticks in order, `2 LAG`
/// ticks late. Returns per presented tick the owner's and the remote's
/// joints and parts, and whether the owner's prediction was corrected.
/// `strip` drops the hand action from what the remote gets (calibration).
fn replicate(b: &Bound, like: &HeldWeapon, strip: bool, join: Option<u32>) -> (Vec<Presented>, bool) {
    const LAG: u32 = 8;
    let mech = like.mech.clone();
    let set = like.hand_set().clone();
    let per = mech.tick_hz / 60;
    let safe = mech.detents.iter().position(|d| d.safe).and_then(|i| u8::try_from(i).ok()).unwrap_or(0);
    let start = WeaponState::loaded(&mech);
    let inputs = [(100, Event::Fire), (400, Event::Hand(HandKind::Rack, false))];
    let mut server = start;
    let mut server_tick = 0_u32;
    let mut server_seen: Vec<(u32, [u8; net::STATE_BYTES])> = vec![(0, net::encode(&start))];
    let mut predictor = net::Predictor::new(start, 0);
    let (mut owner, mut remote) = (like.clone(), like.clone());
    owner.state = start;
    remote.state = start;
    let (mut anim_o, mut anim_r) = (b.animator(), b.animator());
    let (mut frames_o, mut frames_r) = (Vec::new(), Vec::new());
    let mut owner_poses: Vec<(u32, Pose, Parts)> = Vec::new();
    let mut out = Vec::new();
    let mut corrected = false;
    let delay = 2 * LAG / per;
    for k in 1..=60 * 4_u32 {
        let t = k * per;
        // The owner: its inputs at once, then its prediction, then its pose.
        for (at, e) in inputs.iter().filter(|(at, _)| *at > t - per && *at <= t) {
            predictor.input(&mech, *at, *e);
        }
        predictor.advance(&mech, &set, t);
        // The server steps every tick whose inputs have arrived.
        while server_tick + LAG < t {
            server_tick += 1;
            let mut arrived: Vec<(u32, Event)> = inputs.iter().filter(|(at, _)| *at == server_tick).copied().collect();
            if server_tick == 95 {
                arrived.push((95, Event::Selector(safe)));
            }
            hands::run(&mut server, &mech, &set, server_tick - 1, server_tick, &arrived);
            server_seen.push((server_tick, net::encode(&server)));
        }
        // The server's state of `t - 2 LAG` reaches the owner.
        if let Some((st, bytes)) = server_seen.iter().find(|(st, _)| *st + 2 * LAG == t) {
            if predictor.reconcile(&mech, &set, net::decode(bytes).expect("decode"), *st) {
                corrected = true;
            }
        }
        owner.receive(predictor.predicted);
        owner.pre_tick(&mut anim_o, TICK);
        anim_o.set_frame_dt(1.0 / 60.0);
        let pose = anim_o.tick(&b.source(), AnimFrame { tick: k, distance_m: 1.0 }).to_vec();
        genos_scene::ik::world(&b.skeleton, &pose, &mut frames_o);
        owner.post_tick(&frames_o);
        owner_poses.push((t, frames_o.clone(), owner.part_frames(&frames_o)));
        // The remote presents server tick `(k - delay) per`, on its own clock.
        let Some(rk) = k.checked_sub(delay).filter(|rk| *rk >= 1) else { continue };
        let rt = rk * per;
        let Some((_, bytes)) = server_seen.iter().find(|(st, _)| *st == rt) else { continue };
        let mut s = net::decode(bytes).expect("decode");
        if strip {
            s.hand = None;
        }
        if join.is_some_and(|j| rt < j) {
            continue;
        }
        if join.is_some() && remote.now == 0.0 {
            remote.now = f64::from(rt - per) / f64::from(mech.tick_hz);
        }
        remote.receive(s);
        remote.pre_tick(&mut anim_r, TICK);
        anim_r.set_frame_dt(1.0 / 60.0);
        let pose = anim_r.tick(&b.source(), AnimFrame { tick: rk, distance_m: 1.0 }).to_vec();
        genos_scene::ik::world(&b.skeleton, &pose, &mut frames_r);
        remote.post_tick(&frames_r);
        if let Some((_, op, oparts)) = owner_poses.iter().find(|(ot, _, _)| *ot == rt) {
            out.push((rt, op.clone(), frames_r.clone(), oparts.clone(), remote.part_frames(&frames_r)));
        }
    }
    (out, corrected)
}

/// The worst joint distance (m) and turn (degrees) between two poses, and the worst part distance.
fn pose_gap(owner: &Pose, remote: &Pose, owner_parts: &Parts, remote_parts: &Parts) -> (f32, f32, f32) {
    let (mut dist, mut turn) = (0.0_f32, 0.0_f32);
    for ((qa, ta), (qb, tb)) in owner.iter().zip(remote) {
        dist = dist.max((*ta - *tb).length());
        turn = turn.max(angle_deg(*qa, *qb));
    }
    let parts = owner_parts.iter().zip(remote_parts).map(|((_, fa), (_, fb))| (fa.translation - fb.translation).length().max(angle_deg(fa.rotation, fb.rotation) * 1e-3)).fold(0.0_f32, f32::max);
    (dist, turn, parts)
}

#[test]
fn the_held_weapons_hand_actions_keep_the_hand_on_the_moving_grip_and_follow_the_reload_rules() {
    let Some((rifle_b, m4)) = soldier("m4_rifle") else { return };
    let m4 = m4.with_slots(rifle_b.slots());
    let mut fails = Vec::new();
    for (label, most) in carry(&rifle_b) {
        gate(&mut fails, most <= HAND_MISS, format!("m4 carry {label}: left wrist {:.2} cm from the held foregrip_l (no IK; at most 1)", most * 100.0));
    }
    let line = |t: &Trace| format!("wrist {:.2} cm from the grip over {} full-reach ticks (at most 1; worst {}), hand turn {:.1} deg off the grip (at most {TURN}; {}), joint speed change {:.2} deg/tick (at most 2; {}), travel over by {:.4}", t.miss * 100.0, t.ticks_full, t.at, t.turn, t.turn_at, t.jump, t.jump_at, t.travel);
    let ok = |t: &Trace| t.miss <= HAND_MISS && t.turn <= TURN && t.jump <= JUMP && t.travel <= 1e-9 && t.ticks_full > 0;
    // Reuse: rack_handle on the M4 and on the side handle.
    let rack = |w: &mut HeldWeapon| w.start(HandKind::Rack);
    let t = act(&rifle_b, &mut m4.clone(), &rack, ON);
    gate(&mut fails, ok(&t), format!("m4 rack_handle: {}", line(&t)));
    let side = side_rifle(&rifle_b, &m4);
    let t = act(&rifle_b, &mut side.clone(), &rack, ON);
    gate(&mut fails, ok(&t), format!("side rifle rack_handle: {}", line(&t)));
    let off = act(&rifle_b, &mut side.clone(), &rack, Opts { ik: false, ..ON });
    calib(&mut fails, off.miss > HAND_MISS, &format!("side rifle rack_handle without the hand's IK: wrist {:.2} cm from the handle", off.miss * 100.0));
    let unturned = act(&rifle_b, &mut side.clone(), &rack, Opts { turn: false, ..ON });
    calib(&mut fails, unturned.turn > TURN, &format!("side rifle rack_handle without the hand's turn: hand {:.1} deg off the grip ({})", unturned.turn, unturned.turn_at));
    let mut wrong = m4.clone();
    wrong.mech.hands.grips.retain(|(g, _)| g != "handle");
    wrong.mech.hands.grips.push(("handle".into(), "bolt_catch_button".into()));
    // The miss is measured on the real handle socket.
    let t2 = act(&rifle_b, &mut wrong, &rack, Opts { truth: &[("handle", "charging_handle_grab")], ..ON });
    calib(&mut fails, t2.miss > HAND_MISS || t2.ticks_full == 0, &format!("m4 handle grip on the bolt catch button: wrist {:.2} cm from the measured grip", t2.miss * 100.0));
    let mut cut = reclip(&side, &side.mech.mesh_path, &|c: &mut HandClip| {
        for r in &mut c.reach {
            r.start = r.on - 1.0 / 60.0;
            r.end = r.off + 1.0 / 60.0;
        }
    });
    let t3 = act(&rifle_b, &mut cut, &rack, ON);
    calib(&mut fails, t3.jump > JUMP, &format!("side rifle rack_handle with one-tick reach ramps: joint speed change {:.2} deg/tick ({})", t3.jump, t3.jump_at));
    let mut short = side.clone();
    if let Some(rig) = short.mech.roles.iter_mut().find(|r| r.role == Role::BoltCarrier) {
        rig.travel = [0.0, 0.05];
    }
    let t4 = act(&rifle_b, &mut short, &rack, ON);
    calib(&mut fails, t4.travel > 1e-9, &format!("side rifle rack_handle with the carrier's travel cut to 5 cm: {:.4} m over", t4.travel));
    // The live round a rack clears.
    let t = act(&rifle_b, &mut m4.clone(), &rack, ON);
    let thrown = t.round.is_some_and(|(port, far)| port <= 0.01 && far >= 0.2);
    let mut empty_chamber = m4.clone();
    empty_chamber.state.chamber = Chamber::Empty;
    let t_e = act(&rifle_b, &mut empty_chamber, &rack, ON);
    gate(&mut fails, thrown && t_e.round.is_none(), format!("m4 rack on a loaded chamber throws a live round: from {:.2} cm of the port, {:.2} m in 0.3 s; on an empty chamber: {}", t.round.map_or(-1.0, |r| r.0 * 100.0), t.round.map_or(0.0, |r| r.1), if t_e.round.is_none() { "none" } else { "one (wrong)" }));
    let mut no_port = m4.clone();
    no_port.mech.ejection.socket = "no_such_socket".into();
    let t5 = act(&rifle_b, &mut no_port, &rack, ON);
    calib(&mut fails, !t5.round.is_some_and(|(port, far)| port <= 0.01 && far >= 0.2), &format!("m4 rack with the ejection socket missing: round from {:.2} cm of the port", t5.round.map_or(-1.0, |r| r.0 * 100.0)));
    // Every other rifle action on the M4.
    let mut empty = m4.clone();
    empty.state.mag = Some(0);
    empty.state.chamber = Chamber::Empty;
    empty.state.bolt = Bolt::LockedBack;
    let t = act(&rifle_b, &mut empty.clone(), &|w: &mut HeldWeapon| w.start(HandKind::Release), ON);
    gate(&mut fails, ok(&t), format!("m4 bolt_catch_press: {}", line(&t)));
    // Reload rules and the magazines.
    let mags = |t: &Trace| format!("magazine step {:.1} cm/tick (at most {:.0}; {}), dropped one down to {} m, the two apart {:.1} cm, out of the hand {} cm from hanging", t.mag_step * 100.0, MAG_STEP * 100.0, t.mag_step_at, t.drop_low.map_or("-".into(), |l| format!("{l:.3}")), t.apart * 100.0, t.hang.map_or("-".into(), |h| format!("{:.1}", h * 100.0)));
    let mut partial = m4.clone();
    partial.state.mag = Some(10);
    let mut w = partial.clone();
    let t = act(&rifle_b, &mut w, &|w: &mut HeldWeapon| w.reload(), ON);
    let cap = w.mech.capacity;
    gate(&mut fails, ok(&t) && t.kinds == ["mag_tactical"] && w.state.mag == Some(cap) && w.state.chamber == Chamber::Loaded && w.state.bolt == Bolt::Forward && t.drop_low.is_none() && t.apart < 0.001 && t.mag_step <= MAG_STEP,
        format!("m4 reload, 10 left and a round chambered: plays {:?} (tactical, the magazine stowed), after mag {:?}/{cap}, chamber {:?}, bolt {:?}; {}; {}", t.kinds, w.state.mag, w.state.chamber, w.state.bolt, mags(&t), line(&t)));
    let mut w = empty.clone();
    let t = act(&rifle_b, &mut w, &|w: &mut HeldWeapon| w.reload(), ON);
    let carrier = motion::role_values(&w.mech, &w.state, w.now, &[]).into_iter().find(|(r, _)| *r == w.mech.cycles).map_or(-1.0, |(_, v)| v);
    gate(&mut fails, ok(&t) && t.kinds == ["mag_empty"] && w.state.mag == Some(cap - 1) && w.state.chamber == Chamber::Loaded && w.state.bolt == Bolt::Forward && carrier.abs() < 1e-9 && t.drop_low.is_some_and(|l| l < 0.1) && t.mag_step <= MAG_STEP,
        format!("m4 reload, bolt locked: plays {:?} (empty, the old magazine dropped, ends with the bolt catch), after mag {:?}, chamber {:?}, bolt {:?}, carrier at {carrier:.4} m; {}; {}", t.kinds, w.state.mag, w.state.chamber, w.state.bolt, mags(&t), line(&t)));
    let mut kept = reclip(&empty, "assets/meshes/m4_rifle.json", &|c: &mut HandClip| c.markers.retain(|(n, _)| n != "drop"));
    let t6 = act(&rifle_b, &mut kept, &|w: &mut HeldWeapon| w.reload(), ON);
    calib(&mut fails, !t6.drop_low.is_some_and(|l| l < 0.1), &format!("m4 empty reload with no drop marker: dropped magazine down to {}", t6.drop_low.map_or("never".into(), |l| format!("{l:.3} m"))));
    let mut w = m4.clone();
    w.state.mag = None;
    w.state.chamber = Chamber::Empty;
    let t = act(&rifle_b, &mut w, &|w: &mut HeldWeapon| w.reload(), ON);
    gate(&mut fails, ok(&t) && t.kinds == ["mag_tactical", "rack"] && w.state.chamber == Chamber::Loaded && w.state.mag == Some(cap - 1) && t.hang.is_some_and(|h| h > 0.05) && t.mag_step <= MAG_STEP,
        format!("m4 reload, no magazine and an empty chamber: plays {:?}, after mag {:?}, chamber {:?}; {}; {}", t.kinds, w.state.mag, w.state.chamber, mags(&t), line(&t)));
    let mut bare = m4.clone();
    bare.state.mag = None;
    bare.state.chamber = Chamber::Empty;
    let mut no_pouch = reclip(&bare, "assets/meshes/m4_rifle.json", &|c: &mut HandClip| c.stow = None);
    let t7 = act(&rifle_b, &mut no_pouch, &|w: &mut HeldWeapon| w.reload(), ON);
    calib(&mut fails, !t7.hang.is_some_and(|h| h > 0.05), &format!("m4 reload with no magazine and no pouch: the magazine {} cm from hanging", t7.hang.map_or("-".into(), |h| format!("{:.1}", h * 100.0))));
    // Replication: the remote's arm and parts against the owner's.
    let (ticks, corrected) = replicate(&rifle_b, &m4, false, None);
    let rack_ticks: Vec<_> = ticks.iter().filter(|(t, ..)| (400..400 + 360).contains(t)).collect();
    let (mut gap_d, mut gap_r, mut gap_p) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut samples = Vec::new();
    for (t, op, rp, opa, rpa) in &rack_ticks {
        let (dist, turn, parts) = pose_gap(op, rp, opa, rpa);
        gap_d = gap_d.max(dist);
        gap_r = gap_r.max(turn);
        gap_p = gap_p.max(parts);
        if (t - 400) % 96 == 0 {
            let hand = rifle_b.slot("hand_l");
            samples.push(format!("t {t}: owner hand [{:.4} {:.4} {:.4}] remote [{:.4} {:.4} {:.4}]", op[hand].1.x, op[hand].1.y, op[hand].1.z, rp[hand].1.x, rp[hand].1.y, rp[hand].1.z));
        }
    }
    let fire_gap = ticks.iter().filter(|(t, ..)| (100..140).contains(t)).map(|(_, op, rp, opa, rpa)| pose_gap(op, rp, opa, rpa).0).fold(0.0_f32, f32::max);
    gate(&mut fails, corrected && rack_ticks.len() > 60 && gap_d <= 1e-4 && gap_r <= 0.05 && gap_p <= 1e-4,
        format!("replication: a remote draws the owner's rack over {} ticks after a predicted shot the server refused (corrected: {corrected}; during the mispredicted shot the arms differ by {:.2} cm): joints within {:.5} mm and {:.4} deg, parts within {:.5} mm; {}", rack_ticks.len(), fire_gap * 100.0, gap_d * 1000.0, gap_r, gap_p * 1000.0, samples.join("; ")));
    let (stripped, _) = replicate(&rifle_b, &m4, true, None);
    let gap = stripped.iter().filter(|(t, ..)| (400..760).contains(t)).map(|(_, op, rp, opa, rpa)| pose_gap(op, rp, opa, rpa).0).fold(0.0_f32, f32::max);
    calib(&mut fails, gap > 0.01, &format!("replication with the hand action dropped from the bytes: arms differ by {:.2} cm", gap * 100.0));
    let (late, _) = replicate(&rifle_b, &m4, false, Some(520));
    let late_gap = late.iter().filter(|(t, ..)| (520 + 96..760).contains(t)).map(|(_, op, rp, opa, rpa)| pose_gap(op, rp, opa, rpa).0).fold(0.0_f32, f32::max);
    println!("NOTE a remote that joins 0.5 s into the rack plays the clip from there; after its 0.4 s blend in, the arms differ by {:.2} cm", late_gap * 100.0);
    // The pistol.
    let Some((pistol_b, pistol)) = soldier("pistol") else { return };
    let pistol = pistol.with_slots(pistol_b.slots());
    let t = act(&pistol_b, &mut pistol.clone(), &|w: &mut HeldWeapon| w.start(HandKind::Rack), ON);
    gate(&mut fails, ok(&t), format!("pistol rack_slide (overhand): {}", line(&t)));
    let mut locked = pistol.clone();
    locked.state.mag = Some(0);
    locked.state.chamber = Chamber::Empty;
    locked.state.bolt = Bolt::LockedBack;
    let t = act(&pistol_b, &mut locked.clone(), &|w: &mut HeldWeapon| w.start(HandKind::Release), ON);
    gate(&mut fails, ok(&t), format!("pistol slide_release: {}", line(&t)));
    let mut w = locked.clone();
    let t = act(&pistol_b, &mut w, &|w: &mut HeldWeapon| w.reload(), ON);
    gate(&mut fails, ok(&t) && t.kinds == ["mag_empty"] && w.state.bolt == Bolt::Forward && w.state.chamber == Chamber::Loaded && t.drop_low.is_some_and(|l| l < 0.1) && t.mag_step <= MAG_STEP,
        format!("pistol reload, slide locked: plays {:?}, after chamber {:?}, bolt {:?}; {}; {}", t.kinds, w.state.chamber, w.state.bolt, mags(&t), line(&t)));
    assert!(fails.is_empty(), "held weapon gates fail: {fails:?}");
}


/// The AK on the soldier (`weapon` slot option `ak_rifle`): both hands on
/// its grips in the carry and the aim (with the IK), in the magazine
/// changes (the rock-in magazine) and in the right-hand charge
/// (`charge_handle_r`, the AK's `rack`), and the right wrist on the charging
/// handle at the pull.
#[test]
fn the_ak_on_the_soldier_keeps_the_hands_on_its_grips() {
    let Some((b, ak)) = soldier_as("held-weapon-gates-ak", "ak_rifle") else { return };
    let ak = ak.with_slots(b.slots());
    let mut fails = Vec::new();
    for (label, most) in hands_on(&b) {
        gate(&mut fails, most <= HAND_MISS, format!("ak {label}: left wrist {:.2} cm from the AK's foregrip_l with the IK (at most 1)", most * 100.0));
    }
    let line = |t: &Trace| format!("left wrist {:.2} cm from the grip over {} full-reach ticks (at most 1; worst {}), joint speed change {:.2} deg/tick (at most 2; {}), travel over by {:.4}", t.miss * 100.0, t.ticks_full, t.at, t.jump, t.jump_at, t.travel);
    let rack = |w: &mut HeldWeapon| w.start(HandKind::Rack);
    let t = act(&b, &mut ak.clone(), &rack, ON);
    let at_pull = t.right_pull.map_or(f32::INFINITY, |(m, _)| m);
    gate(&mut fails, ak.mech.hands.clip(HandKind::Rack) == Some("charge_handle_r") && t.right_ticks > 0 && at_pull <= HAND_MISS && t.right_miss <= HAND_MISS && t.jump <= JUMP && t.travel <= 1e-9,
        format!("ak charge_handle_r: right wrist {:.2} cm from the charging handle at the pull (at most 1), worst {:.2} cm over {} full ticks; joint speed change {:.2} deg/tick ({}); travel over by {:.4}", at_pull * 100.0, t.right_miss * 100.0, t.right_ticks, t.jump, t.jump_at, t.travel));
    let mut partial = ak.clone();
    partial.state.mag = Some(10);
    let mut w = partial.clone();
    let t = act(&b, &mut w, &|w: &mut HeldWeapon| w.reload(), ON);
    gate(&mut fails, t.jump <= JUMP && t.miss <= HAND_MISS && t.ticks_full > 0 && t.kinds == ["mag_tactical"] && w.state.mag == Some(w.mech.capacity) && t.mag_step <= MAG_STEP,
        format!("ak reload, 10 left: plays {:?}, after mag {:?}; magazine step {:.1} cm/tick; {}", t.kinds, w.state.mag, t.mag_step * 100.0, line(&t)));
    let mut w = ak.clone();
    w.state.mag = None;
    w.state.chamber = Chamber::Empty;
    let t = act(&b, &mut w, &|w: &mut HeldWeapon| w.reload(), ON);
    gate(&mut fails, t.jump <= JUMP && t.miss <= HAND_MISS && t.kinds == ["mag_tactical", "rack"] && w.state.chamber == Chamber::Loaded && t.right_pull.is_some_and(|(m, _)| m <= HAND_MISS),
        format!("ak reload, no magazine and an empty chamber: plays {:?} (the magazine, then the right-hand charge), after chamber {:?}; right wrist {} cm from the handle at the pull; {}", t.kinds, w.state.chamber, t.right_pull.map_or("-".into(), |(m, _)| format!("{:.2}", m * 100.0)), line(&t)));
    assert!(fails.is_empty(), "AK gates fail: {fails:?}");
}

#[test]
fn spent_rifle_case_has_an_open_neck_and_parked_effects_fit_inside_the_case_length() {
    let mech = Mechanism::parse(include_str!("../../../assets/test/weapons/test_side_rifle.weapon")).expect("rifle");
    let mut snapshot = genos_scene::MeshSnapshot::default();
    let mut faces = Vec::new();
    crate::held_weapon::dress_weapon(&mut snapshot, &mech, &genos_meshkernel::Mesh::default(), "hand", "rifle", 0, genos_scene::attach::Frame::IDENTITY, &mut Vec::new(), &mut faces);
    let mouth = genos_math::f32_from_f64(mech.park[2] + mech.ejection.length * 0.5);
    let joint = |name: &str| snapshot.bones.iter().position(|b| b.name.ends_with(name)).expect("joint");
    let points = |bone| snapshot.positions.iter().zip(&snapshot.skin_influences).filter_map(move |(p, (j, _))| (usize::from(j[0]) == bone).then_some(*p));
    let case = joint("casing_0");
    assert!(points(case).all(|p| p[2] <= mouth + 1e-6));
    assert!(points(case).any(|p| p[2] >= mouth - 1e-6 && p[0].hypot(p[1]) < 0.004), "the rifle neck narrows");
    for face in &snapshot.faces {
        let vertices = face.iter().map(|i| usize::try_from(*i).expect("index"));
        if vertices.clone().all(|i| usize::from(snapshot.skin_influences[i].0[0]) == case && snapshot.positions[i][2] >= mouth - 0.001) {
            let clears_bore = (0..2).any(|axis| {
                [-1.0, 1.0].into_iter().any(|sign| vertices.clone().all(|i| sign * snapshot.positions[i][axis] >= -1e-6))
            });
            assert!(clears_bore, "a cap blocks the mouth");
        }
    }
    let base = genos_math::f32_from_f64(mech.park[2] - mech.ejection.length * 0.5);
    assert!(snapshot.positions.iter().all(|p| (base - 1e-6..=mouth + 1e-6).contains(&p[2])), "an idle effect protrudes from the grip");
}
