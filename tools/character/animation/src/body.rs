//! Layer blending, weapon frames and two-bone solvers shared by upper-body tools.
use crate::{
    place::{frame, named, v, SOCKET},
    read,
    rig::{
        euler, rot, round4, rounded, rz, smooth, turn, Clip, Frame, Key, Pose, Rig, Track, World,
        SIDES,
    },
    Result,
};
use genos_character::{
    joint_limits::{axes_of, compose, decompose},
    Mat3, Quat, Vec3,
};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};
pub const UPPER: [&str; 16] = [
    "chest",
    "neck",
    "head",
    "clavicle_l",
    "clavicle_r",
    "upper_arm_l",
    "upper_arm_r",
    "upper_arm_twist_l",
    "upper_arm_twist_r",
    "forearm_l",
    "forearm_r",
    "forearm_twist_l",
    "forearm_twist_r",
    "hand_l",
    "hand_r",
    "weapon",
];
pub const POLE_R: Vec3 = Vec3::new(-0.35, -1., -0.25);
pub const POLE_L: Vec3 = Vec3::new(0.4, -1., 0.6);
pub const POUCH: Vec3 = Vec3::new(0.0898, 1.2908, 0.22);
pub const SUPPORT: Vec3 = Vec3::new(79.89, -54.98, -167.24);
pub const PISTOL_SUPPORT: Vec3 = Vec3::new(-0.97, -47.48, -157.42);
pub fn reload_workspace(wear: &str) -> Frame {
    let (e, t) = match wear {
        "carrier" => ([-21.242, 20.835, -64.003], [0.0892, 1.4566, 0.4596]),
        "coat" => ([-21.87, 21.389, -62.286], [0.0798, 1.4542, 0.4403]),
        _ => ([-28.804, 15.866, -59.03], [0.0492, 1.4777, 0.3719]),
    };
    Frame {
        r: rot(e.into()),
        t: t.into(),
    }
}
pub fn look(dir: Vec3, up: Vec3, roll: f64) -> Quat {
    let z = dir.normalize();
    let x = up.cross(z).normalize();
    Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z)) * rz(roll)
}
pub fn yaw(q: Quat) -> f64 {
    let f = q * Vec3::Z;
    f.x.atan2(f.z).to_degrees()
}
pub fn neck(sk: &Rig, angles: Vec3) -> (Quat, Quat) {
    let axes = axes_of(sk.head("head") - sk.head("neck"));
    let rule = &sk.shares["head_turn"];
    let shares = Vec3::new(
        rule.flex[0] + rule.flex[1],
        rule.side[0] + rule.side[1],
        rule.twist[0] + rule.twist[1],
    );
    let n = compose(turn(angles * shares), axes);
    (n, n.inverse() * compose(turn(angles), axes))
}
#[derive(Clone)]
pub struct Weapon {
    pub sockets: BTreeMap<String, Vec3>,
    pub grip: Vec3,
    pub rs: Quat,
    pub pos: Vec3,
}
impl Weapon {
    pub fn load(path: &str) -> Result<Self> {
        let doc: Value = read(path)?;
        let mut sockets = BTreeMap::new();
        for s in doc["sockets"].as_array().ok_or("missing sockets")? {
            sockets.insert(
                s["name"].as_str().ok_or("missing socket name")?.into(),
                v(&s["position"])?,
            );
        }
        let grip = named(&doc["sockets"], "grip_r")?;
        let socket = frame(SOCKET)?;
        let rs =
            socket.r * rot(grip.get("rotation").map(v).transpose()?.unwrap_or_default()).inverse();
        Ok(Self {
            grip: sockets["grip_r"],
            sockets,
            rs,
            pos: socket.t,
        })
    }
    pub fn fit_foregrip(&mut self, path: &str) -> Result<Option<String>> {
        let doc: Value = read(path)?;
        let Ok(slot) = named(&doc["mesh"]["slots"], "foregrip") else {
            return Ok(None);
        };
        let Some(n) = slot["default"].as_str() else {
            return Ok(None);
        };
        let Ok(option) = named(&slot["options"], n) else {
            return Ok(None);
        };
        let Some(path) = option["mesh"]["path"].as_str() else {
            return Ok(None);
        };
        let att: Value = read(path)?;
        let Ok(f) = named(&att["sockets"], "foregrip_l") else {
            return Ok(None);
        };
        let p = self
            .sockets
            .get("foregrip")
            .ok_or("no foregrip socket")?
            .to_owned()
            + v(&f["position"])?;
        self.sockets.insert("foregrip_l".into(), p);
        Ok(Some(n.into()))
    }
    pub fn frame(&self, w: &World) -> Frame {
        w["weapon"].then(Frame {
            r: self.rs,
            t: self.pos - self.rs * self.grip,
        })
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    pub fn hold(&self, sk: &Rig, p: &Layer, r: Quat, at: Vec3, q: Vec3) -> Frame {
        let wb = r * self.rs.inverse();
        let t = at - wb * (self.pos + self.rs * (q - self.grip));
        let hand = wb * p.get("weapon").inverse();
        let h = sk.head("weapon");
        Frame {
            r: hand,
            t: hand * sk.head("hand_r") + t + wb * h - hand * h,
        }
    }
}
#[derive(Clone)]
pub struct Layer {
    pub base: Arc<Pose>,
    pub turns: BTreeMap<String, Quat>,
    pub chest: Quat,
}
impl Layer {
    pub fn new(mut base: Pose, weapon: Quat) -> Self {
        for n in ["spine_1", "spine_2", "neck_1", "neck_2"] {
            base.r.remove(n);
        }
        Self {
            base: Arc::new(base),
            turns: BTreeMap::from([("weapon".into(), weapon)]),
            chest: Quat::IDENTITY,
        }
    }
    pub fn aim(sk: &Rig, c: &Clip) -> Self {
        let base = c.pose(0.);
        let mut p = Self::new(base.clone(), base.local("weapon"));
        for n in UPPER.into_iter().chain(["spine"]) {
            if n != "chest" {
                p.set(n, base.local(n));
            }
        }
        p.chest = sk.pose(&p.base)["chest"].r;
        p
    }
    pub fn set(&mut self, n: &str, q: Quat) {
        self.turns.insert(n.into(), q);
    }
    pub fn get(&self, n: &str) -> Quat {
        self.turns.get(n).copied().unwrap_or_default()
    }
    pub fn full(&self) -> Pose {
        let mut p = (*self.base).clone();
        for n in UPPER.into_iter().chain(["spine"]) {
            let q = match n {
                "spine" => p.local(n).slerp(self.get(n), 0.3),
                "chest" => self.chest,
                _ => self.get(n),
            };
            p.set(n, q);
        }
        if self.turns.contains_key("neck_curve") {
            p.set("neck_curve", self.get("neck_curve"));
        }
        let spine = p.local("root") * p.local("pelvis") * p.local("spine");
        p.set("chest", spine.inverse() * self.chest);
        p
    }
    pub fn world(&self, sk: &Rig) -> World {
        sk.pose(&self.full())
    }
    pub fn bend(&self, sk: &Rig, s: &str) -> f64 {
        let n = format!("hand_{s}");
        let axis = (sk.bones[&n].tail - sk.head(&n)).normalize();
        axis.angle_between(self.get(&n) * axis).to_degrees()
    }
    // Use the elbow plane as the upper arm's frame. Project residual hand
    // rotation onto the forearm and ease the twist before the joint stop.
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    pub fn arm(
        &mut self,
        sk: &Rig,
        s: &str,
        wrist: Frame,
        pole: Vec3,
        last: Option<&mut Option<f64>>,
        clamp: bool,
    ) -> (f64, f64) {
        let [ua, fa, hd, cl] =
            ["upper_arm", "forearm", "hand", "clavicle"].map(|n| format!("{n}_{s}"));
        let w = self.world(sk);
        let u0 = sk.head(&fa) - sk.head(&ua);
        let f0 = sk.head(&hd) - sk.head(&fa);
        let n0 = u0.cross(f0).normalize();
        let (l1, l2) = (u0.length(), f0.length());
        let shoulder = w[&ua].point(sk.head(&ua));
        let delta = wrist.t - shoulder;
        let d = delta.length().min((l1 + l2) * 0.999);
        let axis = delta.normalize();
        let perp = (pole - axis * pole.dot(axis)).normalize();
        let x = (l1 * l1 - l2 * l2 + d * d) / (2. * d);
        let h = (l1 * l1 - x * x).max(0.).sqrt();
        let elbow = axis * x + perp * h;
        let u1 = elbow / l1;
        let f1 = (axis * d - elbow) / l2;
        let n1 = u1.cross(f1).normalize();
        let basis = |u: Vec3, n: Vec3| Mat3::from_cols(u, n, u.cross(n));
        let upper = Quat::from_mat3(&(basis(u1, n1) * basis(u0 / l1, n0).transpose()));
        let v = upper.inverse() * f1;
        let dir = f0 / l2;
        let hinge = dir.cross(v).dot(n0).atan2(dir.dot(v));
        let mut lower = upper * Quat::from_axis_angle(n0, hinge);
        let rel = lower.inverse() * wrist.r;
        let mut tw = (2. * rel.xyz().dot(dir).atan2(rel.w)).to_degrees();
        tw = (tw + 180.).rem_euclid(360.) - 180.;
        if let Some(prev) = last {
            if let Some(old) = *prev {
                tw += 360. * ((old - tw) / 360.).round_ties_even();
            }
            *prev = Some(tw);
            if tw.abs() > 80. {
                tw = tw.signum() * (80. + 30. * ((tw.abs() - 80.) / 30.).tanh());
            }
        }
        lower *= Quat::from_axis_angle(dir, tw.clamp(-110., 110.).to_radians());
        self.set(&ua, w[&cl].r.inverse() * upper);
        self.set(&fa, upper.inverse() * lower);
        let mut hand = lower.inverse() * wrist.r;
        if clamp {
            let b = &sk.bones[&hd];
            if let Some(limit) = b.limit {
                let t = decompose(hand, b.axes());
                if limit.excess(t) > 0. {
                    hand = compose(limit.clamp(t), b.axes());
                }
            }
        }
        self.set(&hd, hand);
        let reached = shoulder + upper * u0 + lower * f0;
        (reached.distance(wrist.t), self.bend(sk, s))
    }
}
pub type Frames = Vec<(f64, Layer)>;
pub fn fix_gimbal(sk: &Rig, frames: &mut Frames) {
    for (s, _) in SIDES {
        let ua = format!("upper_arm_{s}");
        let fa = format!("forearm_{s}");
        let axis = (sk.head(&fa) - sk.head(&ua)).normalize();
        let times: Vec<_> = frames
            .iter()
            .filter(|(_, p)| euler(p.get(&ua)).y.abs() > 80.)
            .map(|(t, _)| *t)
            .collect();
        if times.is_empty() {
            continue;
        }
        let base: Vec<_> = frames
            .iter()
            .map(|(t, p)| {
                let bump = times
                    .iter()
                    .map(|a| (-((t - a) / 0.08).powi(2)).exp())
                    .fold(0., f64::max);
                (p.get(&ua), p.get(&fa), bump)
            })
            .collect();
        let mut best = (f64::INFINITY, 0.);
        for deg in [
            8., -8., 15., -15., 25., -25., 35., -35., 45., -45., 60., -60., 80., -80.,
        ] {
            let worst = base
                .iter()
                .map(|(u, _, b)| {
                    euler(*u * Quat::from_axis_angle(axis, (deg * b).to_radians()))
                        .y
                        .abs()
                })
                .fold(0., f64::max);
            if worst < best.0 {
                best = (worst, deg);
            }
            if worst <= 80. {
                break;
            }
        }
        for ((_, p), (u, f, b)) in frames.iter_mut().zip(base) {
            let roll = Quat::from_axis_angle(axis, (best.1 * b).to_radians());
            p.set(&ua, u * roll);
            p.set(&fa, roll.inverse() * f);
        }
    }
}
pub fn unwrap_track(tr: &mut Track) {
    let mut prev: Option<Vec3> = None;
    for k in &mut tr.keys {
        if let Some(p) = prev {
            let a = k.rotation;
            let b = Vec3::new(a.x + 180., 180. - a.y, a.z + 180.);
            let [x, y] = [a, b].map(|v| v + 360. * ((p - v) / 360.).map(f64::round_ties_even));
            k.rotation = round4(if x.distance_squared(p) <= y.distance_squared(p) {
                x
            } else {
                y
            });
        }
        prev = Some(k.rotation);
    }
}
pub fn clip_from(name: &str, frames: &Frames, duration: f64, pelvis: Option<Quat>) -> Clip {
    let mut names = UPPER.to_vec();
    if frames
        .iter()
        .any(|(_, p)| p.turns.contains_key("neck_curve"))
    {
        names.push("neck_curve");
    }
    if pelvis.is_some() {
        names.extend(["spine", "pelvis"]);
    }
    let tracks = names
        .into_iter()
        .map(|bone| {
            let mut tr = Track {
                bone: bone.into(),
                keys: frames
                    .iter()
                    .filter(|(_, p)| bone != "neck_curve" || p.turns.contains_key(bone))
                    .map(|(t, p)| {
                        let q = match (bone, pelvis) {
                            ("pelvis", Some(q)) => q,
                            ("chest", Some(q)) => {
                                (q * p.get("spine")).inverse() * rot(round4(euler(p.chest)))
                            }
                            ("chest", None) => p.chest,
                            _ => p.get(bone),
                        };
                        Key {
                            time: rounded(*t, 1e4),
                            rotation: round4(euler(q)),
                            offset: None,
                        }
                    })
                    .collect(),
            };
            unwrap_track(&mut tr);
            tr
        })
        .collect();
    Clip {
        name: name.into(),
        tracks,
        duration,
        ..Clip::default()
    }
}
pub fn lerp(a: Frame, b: Frame, t: f64) -> Frame {
    Frame {
        r: a.r.slerp(b.r, t),
        t: a.t.lerp(b.t, t),
    }
}
pub fn times(end: f64, hz: u32) -> impl Iterator<Item = f64> {
    (0_u32..)
        .map(move |i| f64::from(i) / f64::from(hz))
        .take_while(move |v| *v <= end + 1e-6)
        .map(|v| rounded(v, 1e4))
}
pub fn interval<const N: usize>(plan: &[f64; N], t: f64) -> (usize, usize, f64) {
    let i = plan.partition_point(|x| *x <= t + 1e-9).saturating_sub(1);
    let j = (i + 1).min(N - 1);
    (
        i,
        j,
        if i == j {
            0.
        } else {
            smooth((t - plan[i]) / (plan[j] - plan[i]))
        },
    )
}
pub struct Reload {
    pub workspace: Frame,
    pub pole: [Vec3; 2],
    pub mag: Vec3,
    pub seat: Vec3,
    pub strip: Vec3,
    pub support: Quat,
    pub scale: f64,
    pub hz: u32,
}
impl Reload {
    pub fn rifle(weapon: &Weapon, wear: &str) -> Self {
        Self {
            workspace: reload_workspace(wear),
            pole: [POLE_L, POLE_R],
            mag: weapon.sockets["magazine"],
            seat: Vec3::new(0.04, 0.02, 0.02),
            strip: Vec3::new(0.14, -0.14, 0.04),
            support: rot(SUPPORT),
            scale: 1.,
            hz: 240,
        }
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    pub fn solve(&self, sk: &Rig, aim: &Layer, weapon: &Weapon) -> (Clip, f64, f64, Frames) {
        let w = aim.world(sk);
        let start = weapon.frame(&w);
        let ws = w["chest"].then(self.workspace);
        let plan = [0., 0.35, 0.55, 0.9, 1.05, 1.45, 1.65, 1.85, 2.2].map(|x| x * self.scale);
        let fg = weapon.sockets["foregrip_l"];
        let strip = self.mag + self.strip;
        let positions = [
            fg,
            self.mag + Vec3::new(0.05, -0.08, 0.),
            strip,
            POUCH,
            POUCH,
            strip + Vec3::new(-0.01, 0.02, 0.),
            self.mag + Vec3::new(0.05, -0.09, 0.),
            self.seat,
            fg,
        ];
        let (up, head) = neck(sk, Vec3::Z * (-yaw(aim.chest)).clamp(-12., 12.));
        let mut frames = vec![];
        let mut pouch = f64::INFINITY;
        let mut miss = 0_f64;
        for t in times(plan[8], self.hz) {
            let (i, j, s) = interval(&plan, t);
            let share = if i == 0 {
                s
            } else if j == 8 && i == 7 {
                1. - s
            } else if i == 8 {
                0.
            } else {
                1.
            };
            let mut p = aim.clone();
            let target = lerp(start, ws, share);
            p.set("neck", aim.get("neck").slerp(up, share));
            p.set("head", aim.get("head").slerp(head, share));
            let hand = weapon.hold(sk, &p, target.r, target.t, Vec3::ZERO);
            miss = miss.max(p.arm(sk, "r", hand, self.pole[1], None, false).0);
            let actual = p.world(sk);
            let f = weapon.frame(&actual);
            let grip = |k: usize| Frame {
                t: if matches!(k, 3 | 4) {
                    actual["chest"].point(POUCH)
                } else {
                    f.point(positions[k])
                },
                r: f.r
                    * self.support
                    * if (1..=6).contains(&k) {
                        rz(40.)
                    } else {
                        Quat::IDENTITY
                    },
            };
            miss = miss.max(
                p.arm(
                    sk,
                    "l",
                    lerp(grip(i), grip(j), s),
                    self.pole[0],
                    None,
                    t > 0. && t < plan[8],
                )
                .0,
            );
            if (0.89 * self.scale..=1.06 * self.scale).contains(&t) {
                let a = p.world(sk);
                pouch = pouch.min(
                    a["hand_l"]
                        .point(sk.head("hand_l"))
                        .distance(a["chest"].point(POUCH)),
                );
            }
            frames.push((t, p));
        }
        fix_gimbal(sk, &mut frames);
        (
            clip_from("reload", &frames, plan[8], Some(w["pelvis"].r)),
            pouch,
            miss,
            frames,
        )
    }
}
