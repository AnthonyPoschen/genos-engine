//! Gates for a production humanoid animator on the test mannequin (soldier
//! v2 A2; `tools/character/soldier_a1/scene_tests.sh --anim
//! assets/anims/humanoid.anim` puts it in place of the test animator). The
//! test runs only when the mannequin's animator has a `carry` layer; with the
//! test animator it returns at once. It prints one line per gate.
//!
//! - Foot slide in blended states (between direction samples, between gaits,
//!   half crouched): each sole point on the floor stays within 1.5 cm in the
//!   ground's frame through each contact.
//! - Pose jump: through each parameter sweep, no joint's model-space turn
//!   differs by more than 2 degrees from the same tick with the parameters of
//!   the tick before (the jump the change itself makes in one tick).
//! - The turn in place: with the body turned by the yaw the animator gives,
//!   the pelvis's turn speed changes at most 2 degrees a tick from one tick
//!   to the next, also on the tick the body takes the turn.
//!
//! A second test bakes the animator's output, one key a tick, into
//! `genos-debug/soldier/a2/baked/humanoid_baked.clips` (under the repository
//! root) for the renders: carrying the rifle while walking and running, and
//! walking while the rifle comes up to the aim.
//! - The carry, without the off-hand IK: the left wrist within 1 cm of the
//!   rifle's `foregrip_l` while walking, running and crouch-walking (the
//!   rifle is on the `weapon` bone under the right hand, so the right hand
//!   holds it by construction).
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::collections::BTreeMap;
use std::sync::Arc;

use genos_scene::animator::Animator;
use genos_scene::{AnimFrame, JointTransform, PoseSource, Quat, Skeleton, Vec3};

use super::{anim_params, lock, view_pose, ANIMATOR_CLIP, SHARED};

type Params = Vec<(&'static str, f32)>;
/// A sweep: its name, the parameters it starts from, the parameters by tick, and its ticks.
type Sweep = (&'static str, Params, Box<dyn Fn(u32) -> Params>, u32);
/// A baked clip: its name, ticks, forward speed, and the parameters by tick.
type Plan = (&'static str, u32, f32, Box<dyn Fn(u32) -> Params>);

struct Bound {
    animator: Animator,
    clips: Vec<genos_load::Clip>,
    rest: super::Rest,
    skeleton: Skeleton,
}

impl Bound {
    fn source(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest.0, rest_r: &self.rest.1, rest_s: &self.rest.2 }
    }

    fn slot(&self, name: &str) -> usize {
        self.skeleton.joints().iter().position(|j| j.name == name).expect(name)
    }

    fn frames(&self, pose: &[JointTransform]) -> Vec<(Quat, Vec3)> {
        let mut out = Vec::new();
        genos_scene::ik::world(&self.skeleton, pose, &mut out);
        out
    }
}

fn angle(a: Quat, b: Quat) -> f32 {
    let dot = (a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w).abs().min(1.0);
    2.0 * dot.acos().to_degrees()
}

fn set(animator: &mut Animator, params: &[(&str, f32)]) {
    for (k, v) in params {
        animator.set(k, *v).expect(k);
    }
}

/// The viewer's animator for the mannequin, on flat ground.
fn bound() -> Option<Bound> {
    let name = "gates-mannequin";
    crate::held::tests::mannequin(name)?;
    anim_params(name, &BTreeMap::new()).expect("params");
    let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("build the animator");
    let cache = lock(&SHARED);
    let shared = cache.get(name)?;
    let Some(Ok((animator, _))) = &shared.animator else { return None };
    let mut animator = animator.clone();
    animator.set_ground(Some(Arc::new(|_, _| Some(0.0))));
    Some(Bound { animator, clips: shared.all.clone(), rest: shared.rest.clone(), skeleton: shared.rig.skeleton.clone() })
}

/// The largest slide of a sole point on the floor in one contact, in metres,
/// moving at `speed` toward `angle` (0 forward, + left) for `seconds` after one second.
fn slide(b: &Bound, params: &[(&str, f32)], angle_deg: f32, speed: f32, seconds: f32) -> f32 {
    let mut animator = b.animator.clone();
    set(&mut animator, params);
    let rest = b.frames(&b.rest.0.iter().zip(&b.rest.1).zip(&b.rest.2).map(|((t, r), s)| JointTransform::from_parts(*t, *r, *s)).collect::<Vec<_>>());
    let points: Vec<(usize, Vec3)> = ["l", "r"]
        .iter()
        .flat_map(|s| {
            let (foot, toes) = (b.slot(&format!("foot_{s}")), b.slot(&format!("toes_{s}")));
            let ankle = rest[foot].1;
            [(foot, ankle + Vec3::new(0.0, -0.08, -0.06)), (toes, rest[toes].1), (toes, ankle + Vec3::new(0.0, -0.08, 0.195))]
        })
        .collect();
    let velocity = Vec3::new(angle_deg.to_radians().sin(), 0.0, angle_deg.to_radians().cos()) * speed;
    let mut tracks: Vec<Vec<Vec3>> = vec![Vec::new(); points.len()];
    let ticks = 60 + (seconds * 60.0).round().clamp(0.0, 6000.0).to_string().parse::<u32>().unwrap_or(0);
    for tick in 0..ticks {
        animator.set_frame_dt(1.0 / 60.0);
        let pose = animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
        if tick < 60 {
            continue;
        }
        let frames = b.frames(&pose);
        let t = (tick - 60).to_string().parse::<f32>().unwrap_or(0.0) / 60.0;
        for ((slot, p), track) in points.iter().zip(tracks.iter_mut()) {
            let (q, h) = frames[*slot];
            let rest_head = rest[*slot].1;
            track.push(h + q.rotate(*p - rest_head) + velocity * t);
        }
    }
    let mut worst = 0.0_f32;
    // The mean drift of the points on the floor across the ground (m/s): the speed the blend's feet miss by.
    let (mut drift, mut on) = (Vec3::ZERO, 0.0_f32);
    for track in &tracks {
        let floor = track.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let mut start: Option<Vec3> = None;
        let mut last: Option<Vec3> = None;
        for p in track {
            if p.y < floor + 0.005 {
                let s = *start.get_or_insert(*p);
                worst = worst.max(((p.x - s.x).powi(2) + (p.z - s.z).powi(2)).sqrt());
                if let Some(l) = last {
                    drift += (*p - l) * 60.0;
                    on += 1.0;
                }
                last = Some(*p);
            } else {
                start = None;
                last = None;
            }
        }
    }
    let drift = drift * (1.0 / on.max(1.0));
    println!("  drift on the floor ({angle_deg} deg, {speed} m/s, {params:?}): x {:.3} z {:.3} m/s", drift.x, drift.z);
    worst
}

/// The largest one-tick jump a sweep's parameter changes make: each tick, the
/// pose against the same tick ticked with the parameters of the tick before.
fn jump(b: &Bound, start: &[(&str, f32)], sweep: &dyn Fn(u32) -> Vec<(&'static str, f32)>, ticks: u32) -> (f32, String) {
    let mut animator = b.animator.clone();
    set(&mut animator, start);
    let mut previous: Vec<(&str, f32)> = sweep(0);
    let (mut worst, mut at) = (0.0_f32, String::new());
    for tick in 0..ticks {
        let now = sweep(tick);
        let mut held = animator.clone();
        set(&mut held, &previous);
        held.set_frame_dt(1.0 / 60.0);
        let before = b.frames(held.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }));
        set(&mut animator, &now);
        animator.set_frame_dt(1.0 / 60.0);
        let after = b.frames(animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }));
        let _ = animator.take_turn();
        for (j, (x, y)) in before.iter().zip(&after).enumerate() {
            let a = angle(x.0, y.0);
            if a > worst {
                worst = a;
                at = format!("tick {tick} {} {now:?}", b.skeleton.joints()[j].name);
            }
        }
        previous = now;
    }
    (worst, at)
}

fn ramp(tick: u32, ticks: u32, from: f32, to: f32) -> f32 {
    let t = tick.min(ticks).to_string().parse::<f32>().unwrap_or(0.0) / ticks.max(1).to_string().parse::<f32>().unwrap_or(1.0);
    from + (to - from) * t
}

#[test]
fn a_production_animator_meets_the_a2_gates() {
    let Some(b) = bound() else { return };
    if !b.animator.def.layers.iter().any(|l| l.name == "carry") {
        return;
    }
    let mut fails = Vec::new();
    // Foot slide in blended states: (label, angle, speed, crouch).
    let states: [(&str, f32, f32, f32); 10] = [
        ("walk 22.5", 22.5, 1.25, 0.0),
        ("walk 67.5", 67.5, 0.95, 0.0),
        ("walk 112.5", 112.5, 0.95, 0.0),
        ("walk 157.5", 157.5, 1.25, 0.0),
        ("run 22.5", 22.5, 3.4, 0.0),
        ("run 67.5", 67.5, 2.7, 0.0),
        ("walk-run 0", 0.0, 2.6, 0.0),
        ("crouch 50% 0", 0.0, 1.0, 0.5),
        ("crouch 50% 67.5", 67.5, 0.8, 0.5),
        ("crouch 22.5", 22.5, 0.9, 1.0),
    ];
    for (label, a, v, c) in states {
        let s = slide(&b, &[("move_angle", a), ("speed", v), ("crouch", c), ("aiming", 0.0)], a, v, 3.0);
        println!("GATE slide {label}: {:.2} cm", s * 100.0);
        if s > 0.015 {
            fails.push(format!("slide {label} {:.2} cm", s * 100.0));
        }
    }
    // For reference, not gated: single samples.
    for (label, a, v, c, feet) in [("walk_f", 0.0, 1.4, 0.0, 1.0), ("walk_fl", 45.0, 1.1, 0.0, 1.0), ("walk_l", 90.0, 0.8, 0.0, 1.0)] {
        let s = slide(&b, &[("move_angle", a), ("speed", v), ("crouch", c), ("aiming", 0.0), ("feet", feet)], a, v, 3.0);
        println!("REFERENCE slide {label}: {:.2} cm", s * 100.0);
    }
    // Pose jumps through the parameter sweeps.
    let sweeps: Vec<Sweep> = vec![
        ("move_angle walk", vec![("speed", 1.4)], Box::new(|t| vec![("move_angle", ramp(t, 360, -180.0, 180.0))]), 400),
        ("move_angle run", vec![("speed", 3.8)], Box::new(|t| vec![("move_angle", ramp(t, 360, -180.0, 180.0))]), 400),
        ("move_angle crouch", vec![("speed", 1.0), ("crouch", 1.0)], Box::new(|t| vec![("move_angle", ramp(t, 360, -180.0, 180.0))]), 400),
        ("speed 0-6.5 forward", vec![], Box::new(|t| vec![("speed", if t < 240 { ramp(t, 240, 0.0, 6.5) } else { ramp(t - 240, 240, 6.5, 0.0) })]), 500),
        ("speed 0-3.8 left", vec![("move_angle", 90.0)], Box::new(|t| vec![("speed", if t < 180 { ramp(t, 180, 0.0, 3.8) } else { ramp(t - 180, 180, 3.8, 0.0) })]), 380),
        ("crouch steps still", vec![("speed", 0.0)], Box::new(|t| vec![("crouch", if (60..180).contains(&t) { 1.0 } else { 0.0 })]), 260),
        ("crouch steps walking", vec![("speed", 1.0)], Box::new(|t| vec![("crouch", if (60..180).contains(&t) { 1.0 } else { 0.0 })]), 260),
        ("aiming steps still", vec![("speed", 0.0)], Box::new(|t| vec![("aiming", if (60..180).contains(&t) { 1.0 } else { 0.0 })]), 260),
        ("aiming steps walking", vec![("speed", 1.4)], Box::new(|t| vec![("aiming", if (60..180).contains(&t) { 1.0 } else { 0.0 })]), 260),
        ("aim pitch and yaw", vec![("aiming", 1.0)], Box::new(|t| vec![("aim_pitch", ramp(t, 240, -45.0, 45.0)), ("aim_yaw", ramp(t, 240, 45.0, -45.0))]), 300),
        ("hold steps walking", vec![("speed", 1.4)], Box::new(|t| vec![("hold", if (60..180).contains(&t) { 0.0 } else { 1.0 })]), 260),
        ("turn 90 still", vec![("speed", 0.0)], Box::new(|t| vec![("turn", if t >= 30 { 90.0 } else { 0.0 })]), 200),
    ];
    for (label, start, sweep, ticks) in &sweeps {
        let (worst, at) = jump(&b, start, sweep.as_ref(), *ticks);
        println!("GATE jump {label}: {worst:.2} deg/tick ({at})");
        if worst > 2.0 {
            fails.push(format!("jump {label} {worst:.2} deg at {at}"));
        }
    }
    // The turn in place with the body turned by the yaw the animator gives.
    let mut animator = b.animator.clone();
    set(&mut animator, &[("speed", 0.0), ("turn", 90.0)]);
    let pelvis = b.slot("pelvis");
    let (mut yaw, mut last, mut turned, mut end) = (0.0_f32, None, 0.0_f32, None);
    let mut steps = Vec::new();
    for tick in 0..160 {
        let frames = b.frames(animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }));
        let taken = animator.take_turn();
        if taken != 0.0 {
            yaw += taken;
            turned += taken;
            end = Some(steps.len());
            let error = 90.0 - turned;
            animator.set("turn", error).expect("turn");
        }
        let body = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw.to_radians());
        let now = genos_scene::attach::Frame::new(body, Vec3::ZERO).then(genos_scene::attach::Frame::new(frames[pelvis].0, Vec3::ZERO)).rotation;
        if let Some(prev) = last {
            steps.push(angle(prev, now));
        }
        last = Some(now);
    }
    // The turn's own speed is motion; a jump is a change of that speed from one tick to the next.
    let fastest = steps.iter().copied().fold(0.0_f32, f32::max);
    let kink = steps.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0_f32, f32::max);
    let at_end = end.and_then(|e| Some((steps.get(e)? - steps.get(e.checked_sub(1)?)?).abs())).unwrap_or(f32::NAN);
    println!("GATE turn: gave {turned} deg; pelvis at most {fastest:.2} deg/tick; its speed changes at most {kink:.2} deg/tick a tick, {at_end:.2} as the body takes the turn");
    if (turned - 90.0).abs() > 1e-3 || at_end.is_nan() || at_end > 2.0 || kink > 2.0 {
        fails.push(format!("turn gave {turned}, speed change {kink:.2}, at the end {at_end:.2}"));
    }
    // The carry alone (no off-hand IK) keeps the left wrist on the foregrip.
    let (bone, offset) = b.animator.socket("foregrip_l").expect("the rifle's foregrip_l socket");
    let hand = b.slot("hand_l");
    for (label, a, v, c) in [("idle", 0.0, 0.0, 0.0), ("walk f", 0.0, 1.4, 0.0), ("walk l", 90.0, 0.8, 0.0), ("walk b", 180.0, 1.4, 0.0), ("run f", 0.0, 3.8, 0.0), ("run fl", 45.0, 3.0, 0.0), ("sprint", 0.0, 6.0, 0.0), ("crouch walk", 0.0, 1.0, 1.0)] {
        let mut animator = b.animator.clone();
        animator.def.ik.clear();
        set(&mut animator, &[("move_angle", a), ("speed", v), ("crouch", c)]);
        let mut most = 0.0_f32;
        for tick in 0..180 {
            let frames = b.frames(animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }));
            if tick < 60 {
                continue;
            }
            let (q, t) = frames[bone];
            let grip = t + q.rotate(offset);
            let wrist = frames[hand].1;
            most = most.max((grip - wrist).length());
        }
        println!("GATE carry {label}: left wrist {:.2} cm from foregrip_l (no IK)", most * 100.0);
        if most > 0.01 {
            fails.push(format!("carry {label} {:.2} cm", most * 100.0));
        }
    }
    assert!(fails.is_empty(), "A2 gates fail: {fails:?}");
}

/// Euler degrees `[x, y, z]` of `q`, with the turn Rz . Ry . Rx (the clip key form).
fn euler(turn: Quat) -> [f64; 3] {
    let q = turn;
    let (qx, qy, qz, qw) = (f64::from(q.x), f64::from(q.y), f64::from(q.z), f64::from(q.w));
    let m20 = 2.0 * (qx * qz - qw * qy);
    let (m21, m22) = (2.0 * (qy * qz + qw * qx), 1.0 - 2.0 * (qx * qx + qy * qy));
    let (m10, m00) = (2.0 * (qx * qy + qw * qz), 1.0 - 2.0 * (qy * qy + qz * qz));
    [m21.atan2(m22).to_degrees(), (-m20).clamp(-1.0, 1.0).asin().to_degrees(), m10.atan2(m00).to_degrees()]
}

#[test]
fn a_production_animator_bakes_the_a2_render_clips() {
    use genos_mcp::json::{array, float, object, string, Value};
    let Some(b) = bound() else { return };
    if !b.animator.def.layers.iter().any(|l| l.name == "carry") {
        return;
    }
    // Name, ticks, speed (forward), and the parameters by tick.
    let plans: Vec<Plan> = vec![
        ("carry_walk", 60, 1.4, Box::new(|_| vec![("speed", 1.4)])),
        ("carry_run", 42, 3.8, Box::new(|_| vec![("speed", 3.8)])),
        ("carry_crouch_walk", 72, 1.0, Box::new(|_| vec![("speed", 1.0), ("crouch", 1.0)])),
        ("walk_to_aim", 120, 1.4, Box::new(|t| vec![("speed", 1.4), ("aiming", if t >= 30 { 1.0 } else { 0.0 })])),
        ("idle_to_aim", 90, 0.0, Box::new(|t| vec![("speed", 0.0), ("aiming", if t >= 20 { 1.0 } else { 0.0 })])),
    ];
    let names: Vec<String> = b.skeleton.joints().iter().map(|j| j.name.clone()).collect();
    let mut clips = Vec::new();
    for (name, ticks, speed, plan) in &plans {
        let mut animator = b.animator.clone();
        // Settle for two seconds on the first tick's parameters, then record.
        let mut keys: Vec<Vec<Value>> = vec![Vec::new(); names.len()];
        for tick in 0..(120 + ticks) {
            let recorded = tick.checked_sub(120);
            set(&mut animator, &plan(recorded.unwrap_or(0)));
            animator.set_frame_dt(1.0 / 60.0);
            let pose = animator.tick(&b.source(), AnimFrame { tick, distance_m: 1.0 }).to_vec();
            let Some(at) = recorded else { continue };
            let time = f64::from(at) / 60.0;
            for (j, joint) in pose.iter().enumerate() {
                let rest = b.rest.0[j];
                let offset = [joint.translation.x - rest[0], joint.translation.y - rest[1], joint.translation.z - rest[2]];
                let mut key = vec![("time", float(time)), ("rotation", array(euler(joint.rotation).iter().map(|v| float(*v)).collect()))];
                if offset.iter().any(|v| v.abs() > 1e-6) {
                    key.push(("offset", array(offset.iter().map(|v| float(f64::from(*v))).collect())));
                }
                keys[j].push(Value::Object(key.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()));
            }
        }
        let tracks = names.iter().zip(keys).map(|(n, k)| object([("bone", string(n.as_str())), ("keys", array(k))])).collect();
        clips.push(object([
            ("name", string(*name)),
            ("duration", float(f64::from(*ticks) / 60.0)),
            ("velocity", array(vec![float(0.0), float(0.0), float(f64::from(*speed))])),
            ("tracks", array(tracks)),
        ]));
    }
    let doc = object([("format", string("genos-clip-set")), ("version", genos_mcp::json::int(1)), ("clips", array(clips))]);
    let dir = genos_scene_lib::repo_root().join("genos-debug/soldier/a2/baked");
    std::fs::create_dir_all(&dir).expect("the baked folder");
    std::fs::write(dir.join("humanoid_baked.clips"), genos_mcp::json::encode(&doc)).expect("write the baked clips");
    println!("BAKED {}", dir.join("humanoid_baked.clips").display());
}
