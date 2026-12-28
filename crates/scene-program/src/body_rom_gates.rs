//! The body's range of motion and contact on the dressed soldier (soldier
//! A8), shared by the aim and the carry gates. One definition each, the
//! same as `tools/character/animation/src/upper/measure.rs` (`neck_rom`, `clavicles`);
//! the ranges are the shared skeleton's joint limits and share rules
//! (`assets/rigs/humanoid.skeleton`), not constants here:
//!
//! - the neck: the head's turn on the chest from rest, split into a twist
//!   about the rest neck (C7, `neck_1`'s joint, to C1, the head's) and a swing,
//!   the swing's forward part (flexion, + forward) and its side part;
//! - each clavicle: the shoulder joint's turn about the clavicle's root in
//!   the chest's frame, forward (protraction) and up (elevation);
//! - the neck's skin: each edge of the drawn faces whose vertices the
//!   `neck` bone moves (weight at least `NECK_WEIGHT`), its posed length
//!   over its worn rest length, the skin and the garments (the collar)
//!   apart;
//! - the rifle on the vest: the signed distance of the held weapon's stock
//!   and receiver to the worn armour's drawn faces (below 0: inside), and
//!   the length along the bore that lies within `TOUCH` of them.
//!
//! The A7 aim bent the neck up to 45 degrees to the side to keep the head
//! level over a canted stock, and the A6 carry turned the left clavicle 55
//! degrees forward to bend the left elbow: every older gate passed both.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::collections::{BTreeMap, BTreeSet};

use genos_meshkernel::{Key, Mesh, Track};
use genos_scene::{JointTransform, Quat, Vec3};

use super::held_weapon_gates::Bound;

/// The neck skin's and the collar's longest posed edge over its rest length (soldier skeleton round 2: a gate).
pub(super) const NECK_STRETCH_MAX: f64 = 1.15;
/// A vertex is on the neck when `neck_1` and `neck_2` have at least this weight together.
const NECK_WEIGHT: f64 = 0.1;
/// A joint is past its limit beyond this (degrees).
const LIMIT_SLACK: f32 = 0.05;

/// The shared skeleton: its joint limits and share rules are the gates' ranges.
pub(super) fn skeleton() -> &'static genos_assets::anim::Skeleton {
    static SKELETON: std::sync::OnceLock<genos_assets::anim::Skeleton> = std::sync::OnceLock::new();
    SKELETON.get_or_init(|| {
        let path = genos_scene_lib::repo_root().join("assets/rigs/humanoid.skeleton");
        let text = std::fs::read_to_string(&path).expect("the shared skeleton");
        genos_assets::anim::Skeleton::from_json(&genos_mcp::json::parse(&text).expect("skeleton json")).expect("the shared skeleton parses")
    })
}

/// The turn a share rule's chain can take on each axis (flex, side, twist: least and most degrees) with every bone inside its limit.
pub(super) fn chain_range(rule: &str) -> [[f32; 2]; 3] {
    let sk = skeleton();
    let r = sk.share(rule).expect("the share rule");
    let mut out = [[-180.0_f32, 180.0]; 3];
    for (i, bone) in r.bones.iter().enumerate() {
        let Some(limit) = sk.bone(bone).and_then(|b| b.limit) else { continue };
        for (k, (parts, range)) in [(&r.flex, limit.flex), (&r.side, limit.side), (&r.twist, limit.twist)].into_iter().enumerate() {
            let p = parts[i];
            if p > 0.0 {
                out[k] = [out[k][0].max(range[0] / p), out[k][1].min(range[1] / p)];
            }
        }
    }
    out
}

/// The clavicle's protraction and elevation ends (its limit's side and flex ends).
fn clavicle_max() -> (f32, f32) {
    let limit = skeleton().bone("clavicle_l").and_then(|b| b.limit).expect("a clavicle limit");
    ((-limit.side[0]).min(limit.side[1]), limit.flex[1])
}

/// The worst excess of each joint the animator was asked past its limit (degrees), kept across ticks.
pub(super) fn note_limits(animator: &genos_scene::animator::Animator, names: &[String], worst: &mut BTreeMap<String, f32>) {
    for p in animator.past_limits(names) {
        let w = worst.entry(p.bone).or_insert(0.0);
        *w = w.max(p.asked);
    }
}

/// Every joint inside its skeleton limit, and the line for a gate.
pub(super) fn limits_line(worst: &BTreeMap<String, f32>) -> (bool, String) {
    let past: Vec<String> = worst.iter().filter(|(_, e)| **e > LIMIT_SLACK).map(|(b, e)| format!("{b} {e:.1}")).collect();
    (past.is_empty(), if past.is_empty() { "every joint inside its skeleton limit".into() } else { format!("joints past their skeleton limits (deg): {}", past.join(", ")) })
}
/// The rifle touches the vest where it is within this of it (m).
pub(super) const TOUCH: f64 = 0.005;
/// The stock and the receiver lie along the vest where they are within this of it (m): a straight rifle on curved pouches.
pub(super) const ALONG: f64 = 0.01;
/// The rifle may press into the vest at most this far (m).
pub(super) const PRESS_MAX: f64 = 0.003;
/// The stock and the receiver: the weapon's points this far along its bore (m, its own frame).
const STOCK_TO_RECEIVER: (f64, f64) = (-0.32, 0.12);
/// Inside or outside is read from the nearest face only this close to it (m).
const SIDE_REACH: f64 = 0.03;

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

/// The neck's turn (degrees): forward flexion (+ forward), side bend (+ the head's top to the right), twist about the neck (+ to the left).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Neck {
    pub(super) flexion: f32,
    pub(super) side: f32,
    pub(super) twist: f32,
}

impl Neck {
    pub(super) fn worst(self, other: Neck) -> Neck {
        let pick = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
        Neck { flexion: pick(self.flexion, other.flexion), side: pick(self.side, other.side), twist: pick(self.twist, other.twist) }
    }

    /// Inside the `head_turn` chain's range (the skeleton's limits over its share rule).
    pub(super) fn ok(self) -> bool {
        let [f, s, t] = chain_range("head_turn");
        let inside = |v: f32, r: [f32; 2]| v >= r[0] - LIMIT_SLACK && v <= r[1] + LIMIT_SLACK;
        inside(self.flexion, f) && inside(self.side, s) && inside(self.twist, t)
    }

    pub(super) fn line(self) -> String {
        let [f, s, t] = chain_range("head_turn");
        format!(
            "neck flexion {:+.1} ({:.0} to {:.0}), side bend {:+.1} ({:.0} to {:.0}), twist {:+.1} deg ({:.0} to {:.0})",
            self.flexion, f[0], f[1], self.side, s[0], s[1], self.twist, t[0], t[1]
        )
    }
}

/// The head's turn on the chest from rest, split into swing and twist about
/// the rest neck; the worse of it and the neck bone's own turn on the chest
/// (an S-curve, the neck bent one way and the head back the other, stretches
/// the skin while the head's sum looks small: A7 bent the neck bone 45 to the side).
pub(super) fn neck(b: &Bound, frames: &[(Quat, Vec3)], rest: &[(Quat, Vec3)]) -> Neck {
    turn_on_chest(b, frames, rest, "head").worst(turn_on_chest(b, frames, rest, "neck_2"))
}

#[expect(clippy::many_single_char_names, reason = "quaternion and frame algebra reads best in its usual letters")]
fn turn_on_chest(b: &Bound, frames: &[(Quat, Vec3)], rest: &[(Quat, Vec3)], bone: &str) -> Neck {
    let (c, h) = (b.slot("chest"), b.slot(bone));
    let rel = qmul(conj(frames[c].0), frames[h].0);
    let rel0 = qmul(conj(rest[c].0), rest[h].0);
    // The turn in the chest's rest frame (the world axes at rest).
    let mut d = qmul(rest[c].0, qmul(qmul(rel, conj(rel0)), conj(rest[c].0)));
    if d.w < 0.0 {
        d = Quat::new(-d.x, -d.y, -d.z, -d.w);
    }
    let axis = (rest[b.slot("head")].1 - rest[b.slot("neck_1")].1).normalize();
    let along = d.x * axis.x + d.y * axis.y + d.z * axis.z;
    let twist = 2.0 * along.atan2(d.w);
    let t = Quat::new(axis.x * along, axis.y * along, axis.z * along, d.w);
    let n = (t.x * t.x + t.y * t.y + t.z * t.z + t.w * t.w).sqrt().max(1e-9);
    let t = Quat::new(t.x / n, t.y / n, t.z / n, t.w / n);
    let s = qmul(d, conj(t));
    let v = Vec3::new(s.x, s.y, s.z);
    let sin = v.length();
    let angle = 2.0 * sin.atan2(s.w);
    let rv = if sin < 1e-7 { Vec3::new(0.0, 0.0, 0.0) } else { v * (angle / sin) };
    Neck { flexion: rv.x.to_degrees(), side: rv.z.to_degrees(), twist: twist.to_degrees() }
}

/// A clavicle's turn (degrees): forward (protraction) and up (elevation), in the chest's frame.
pub(super) fn clavicle(b: &Bound, frames: &[(Quat, Vec3)], rest: &[(Quat, Vec3)], side: &str) -> (f32, f32) {
    let c = b.slot("chest");
    let (cl, ua) = (b.slot(&format!("clavicle_{side}")), b.slot(&format!("upper_arm_{side}")));
    let d = conj(frames[c].0).rotate(frames[ua].1 - frames[cl].1);
    let d0 = conj(rest[c].0).rotate(rest[ua].1 - rest[cl].1);
    let out = if side == "r" { -1.0 } else { 1.0 };
    let turn = |a: fn(Vec3) -> f32| (a(d).atan2(out * d.x) - a(d0).atan2(out * d0.x)).to_degrees();
    (turn(|v| v.z), turn(|v| v.y))
}

/// Both clavicles within their range, and the line for a gate.
pub(super) fn clavicles_line(worst: [(f32, f32); 2]) -> (bool, String) {
    let (fwd, up) = clavicle_max();
    let ok = worst.iter().all(|(f, u)| f.abs() <= fwd && *u <= up);
    (ok, format!("clavicles forward l {:+.1} r {:+.1} (at most {fwd}), up l {:+.1} r {:+.1} deg (at most {up})", worst[0].0, worst[1].0, worst[0].1, worst[1].1))
}

/// The larger-magnitude of each part.
pub(super) fn worse_pair(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (if b.0.abs() > a.0.abs() { b.0 } else { a.0 }, a.1.max(b.1))
}

/// The dressed soldier's mesh posed by the animator's pose, with the neck's edges and the vest's triangles.
pub(super) struct Probe {
    mesh: Mesh,
    names: Vec<String>,
    rest_t: Vec<[f32; 3]>,
    /// Each neck edge, its rest length, and whether it is skin (not a garment).
    neck: Vec<([u64; 2], f64, bool)>,
    vest: Vec<[u64; 3]>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// The closest point on the triangle `t` to `p` (Ericson, Real-Time Collision Detection 5.1.5).
#[expect(clippy::many_single_char_names, reason = "the triangle algorithm keeps Ericson's names")]
fn closest(p: [f64; 3], t: [[f64; 3]; 3]) -> [f64; 3] {
    let [a, b, c] = t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [a[0] + ab[0] * v, a[1] + ab[1] * v, a[2] + ab[2] * v];
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [a[0] + ac[0] * w, a[1] + ac[1] * w, a[2] + ac[2] * w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [b[0] + (c[0] - b[0]) * w, b[1] + (c[1] - b[1]) * w, b[2] + (c[2] - b[2]) * w];
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w, a[2] + ab[2] * v + ac[2] * w]
}

/// The rifle on the vest: the least signed gap (m, below 0 inside), and the length along the bore within `TOUCH`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Contact {
    pub(super) gap: f64,
    pub(super) length: f64,
    /// The least gap in each 4 cm along the bore from the butt (cm), for review.
    pub(super) bins: [f64; 11],
}

impl Probe {
    pub(super) fn new(b: &Bound) -> Probe {
        let mesh = b.mesh.clone();
        let all = mesh.drawn_faces(false);
        let garments = mesh.drawn_faces(true);
        let rest = mesh.worn_rest(&mesh.shape_weights(&BTreeMap::new())).into_owned();
        let on_neck: BTreeSet<u64> = mesh
            .model
            .weights
            .iter()
            .filter(|(_, w)| w.iter().filter(|i| i.bone == "neck_1" || i.bone == "neck_2").map(|i| i.weight).sum::<f64>() >= NECK_WEIGHT)
            .map(|(v, _)| *v)
            .collect();
        let slot_vertices = |names: &[&str]| -> BTreeSet<u64> {
            names
                .iter()
                .filter_map(|n| mesh.slots.get(*n))
                .flat_map(|s| s.active_parts().iter().flat_map(|p| mesh.part_vertices(p, true).unwrap_or_default()).collect::<Vec<_>>())
                .collect()
        };
        let (skin_v, collar_v) = (slot_vertices(&["body"]), slot_vertices(&["top"]));
        let mut neck = BTreeMap::new();
        for f in &all {
            let Some(c) = mesh.model.faces.get(f) else { continue };
            let skin = c.iter().all(|v| skin_v.contains(v)) && !garments.contains(f);
            if !skin && !c.iter().all(|v| collar_v.contains(v)) {
                continue;
            }
            for (i, a) in c.iter().enumerate() {
                let e = [(*a).min(c[(i + 1) % c.len()]), (*a).max(c[(i + 1) % c.len()])];
                if on_neck.contains(&e[0]) && on_neck.contains(&e[1]) {
                    neck.insert(e, skin);
                }
            }
        }
        let neck: Vec<([u64; 2], f64, bool)> = neck
            .into_iter()
            .filter_map(|(e, skin)| Some((e, len(sub(*rest.get(&e[0])?, *rest.get(&e[1])?)), skin)))
            .filter(|(_, l, _)| *l > 1e-6)
            .collect();
        // The vest: the plate carrier and the pouches on it.
        let kit: Vec<&str> = mesh.slots.keys().map(String::as_str).filter(|n| *n == "armour" || n.starts_with("pouch_")).collect();
        let armour = slot_vertices(&kit);
        let mut vest = Vec::new();
        for f in &all {
            let Some(c) = mesh.model.faces.get(f) else { continue };
            if c.len() >= 3 && c.iter().all(|v| armour.contains(v)) {
                for i in 1..c.len() - 1 {
                    vest.push([c[0], c[i], c[i + 1]]);
                }
            }
        }
        let names = b.skeleton.joints().iter().map(|j| j.name.clone()).collect();
        let rest_t = b.rest.0.clone();
        println!("INFO probe: {} neck vertices, {} neck edges, {} vest triangles", on_neck.len(), neck.len(), vest.len());
        Probe { mesh, names, rest_t, neck, vest }
    }

    /// Every vertex of the dressed soldier at `pose` (the animator's local transforms).
    pub(super) fn posed(&mut self, pose: &[JointTransform]) -> BTreeMap<u64, [f64; 3]> {
        let tracks = self
            .names
            .iter()
            .zip(pose)
            .zip(&self.rest_t)
            .map(|((name, joint), rest)| {
                let t = joint.translation;
                let offset = [f64::from(t.x - rest[0]), f64::from(t.y - rest[1]), f64::from(t.z - rest[2])];
                let offset = if offset.iter().any(|v| v.abs() > 1e-6) { offset } else { [0.0; 3] };
                Track { bone: name.clone(), keys: vec![Key { time: 0.0, rotation: super::gates::euler(joint.rotation), offset }] }
            })
            .collect();
        self.mesh.set_clip("a8_probe", 0.0, tracks).expect("the probe clip");
        self.mesh.sample_clip("a8_probe", 0.0, false).expect("the probe pose").vertices
    }

    /// The worst stretch of the neck's skin and of the garments over it (posed over rest length).
    pub(super) fn neck_stretch(&self, posed: &BTreeMap<u64, [f64; 3]>) -> (f64, f64) {
        let mut worst = (0.0_f64, 0.0_f64);
        for (e, rest, skin) in &self.neck {
            let (Some(a), Some(b)) = (posed.get(&e[0]), posed.get(&e[1])) else { continue };
            let r = len(sub(*a, *b)) / rest;
            if r > 1.15 && std::env::var("A8_NECK_DEBUG").is_ok_and(|v| !v.is_empty()) {
                let parts: Vec<&str> = self.mesh.parts.iter().filter(|(_, p)| p.vertices.contains(&e[0])).map(|(n, _)| n.as_str()).collect();
                let w: Vec<String> = self.mesh.model.weights.get(&e[0]).map(|ws| ws.iter().map(|i| format!("{} {:.2}", i.bone, i.weight)).collect()).unwrap_or_default();
                println!("INFO neck edge {:?} skin {skin} rest {:.4} posed {:.4} at {:?} parts {:?} weights {:?}", e, rest, len(sub(*a, *b)), a, parts, w);
            }
            if *skin {
                worst.0 = worst.0.max(r);
            } else {
                worst.1 = worst.1.max(r);
            }
        }
        worst
    }

    /// The weapon's stock and receiver points (its own frame, `points`) placed by `place`, against the posed vest.
    pub(super) fn contact(&self, posed: &BTreeMap<u64, [f64; 3]>, points: &[[f64; 3]], place: impl Fn([f64; 3]) -> [f64; 3]) -> Contact {
        let tris: Vec<[[f64; 3]; 3]> = self.vest.iter().filter_map(|t| Some([*posed.get(&t[0])?, *posed.get(&t[1])?, *posed.get(&t[2])?])).collect();
        let mut gap = f64::INFINITY;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut bins = [f64::INFINITY; 11];
        for p in points.iter().filter(|p| (STOCK_TO_RECEIVER.0..=STOCK_TO_RECEIVER.1).contains(&p[2])) {
            let w = place(*p);
            let mut best = (f64::INFINITY, 0.0);
            for t in &tris {
                let q = closest(w, *t);
                let d = len(sub(w, q));
                if d < best.0 {
                    // The side by the nearest face's winding, near the surface only (far off, an inner face can be the nearest).
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    best = (d, if d < SIDE_REACH && dot(sub(w, q), n) < 0.0 { -d } else { d });
                }
            }
            gap = gap.min(best.1);
            let mut edge = STOCK_TO_RECEIVER.0;
            for bin in &mut bins {
                if p[2] >= edge && p[2] < edge + 0.04 {
                    *bin = bin.min(best.1 * 100.0);
                }
                edge += 0.04;
            }
            if best.1 <= ALONG {
                lo = lo.min(p[2]);
                hi = hi.max(p[2]);
            }
        }
        Contact { gap, length: if hi > lo { hi - lo } else { 0.0 }, bins }
    }
}

/// The neck's skin and collar stretch: a gate at `NECK_STRETCH_MAX` since
/// the neck is split (`neck_1`, `neck_2`). Printed as a `STRETCH` line too.
pub(super) fn stretch_line(label: &str, s: (f64, f64)) -> (bool, String) {
    let ok = s.0 <= NECK_STRETCH_MAX && s.1 <= NECK_STRETCH_MAX;
    println!("STRETCH {label}: neck skin {:.3}, collar {:.3} x rest ({} {NECK_STRETCH_MAX})", s.0, s.1, if ok { "within" } else { "OVER" });
    (ok, format!("{label}: neck skin stretch {:.3}, collar {:.3} x rest (at most {NECK_STRETCH_MAX})", s.0, s.1))
}

#[test]
fn elbow_clamp_stops_at_straight_and_full_flexion_without_consuming_twist() {
    use genos_scene::{limits::Limits, Mat4, Skeleton, SkeletonJoint};

    let sk = skeleton();
    let rig = Skeleton::try_from_joints(vec![SkeletonJoint {
        name: "elbow".to_owned(),
        parent: None,
        inverse_bind: Mat4::IDENTITY,
        rest: JointTransform::IDENTITY,
        ancestor: Mat4::IDENTITY,
    }]).expect("isolated elbow");
    for side in ["l", "r"] {
        let forearm = format!("forearm_{side}");
        let limits = Limits::bind(std::slice::from_ref(&forearm), |name| Some((sk.bone(name)?.limit?, sk.axes(name)?)), &[]);
        let upper = sk.axes(&format!("upper_arm_{side}")).expect("upper arm").twist;
        let lower = sk.axes(&forearm).expect("forearm").twist;
        let hinge = upper.cross(lower).normalize();
        let bend = |v: Vec3| hinge.dot(upper.cross(v)).atan2(upper.dot(v)).to_degrees();
        for local in [-75.0_f32, 82.0, 144.0] {
            for twist in [-120.0_f32, 0.0, 120.0] {
                let roll = Quat::from_axis_angle(lower, twist.to_radians());
                let ask = qmul(Quat::from_axis_angle(hinge, local.to_radians()), roll);
                let mut pose = [JointTransform { rotation: ask, ..JointTransform::IDENTITY }];
                let excess = limits.clamp_joint(&rig, &mut pose, 0);
                let kept = pose[0].rotation;
                let asked = bend(ask.rotate(lower));
                let expected = asked.clamp(0.0, 145.0);
                let actual = bend(kept.rotate(lower));
                eprintln!("{forearm} twist {twist:.1} bend {asked:.2} -> {actual:.2} excess {excess:.2}");
                assert!((actual - expected).abs() < 0.01);
                assert!((excess - (asked - expected).abs()).abs() < 0.01);
                assert!((kept.rotate(hinge) - qmul(Quat::from_axis_angle(hinge, (expected - bend(lower)).to_radians()), roll).rotate(hinge)).length() < 0.001);
            }
        }
    }
}
