use crate::{
    key, read,
    rig::{
        euler, rot, round4, rounded, rx, ry, rz, smooth, Clip, Key, Rig, Set, Track, BALL, HEEL,
        SIDES, TOE,
    },
    write, Result, SKEL,
};
use genos_character::{Mat3, Quat, Vec3};
use num_traits::ToPrimitive;
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    f64::consts::{PI, TAU},
};
mod cycles;
use cycles::{fingers, keys, plants};
#[derive(clap::Args)]
pub struct Options {
    /// Shared rig.
    #[arg(long,default_value=SKEL)]
    skeleton: String,
    /// Clip-set destination without --write.
    #[arg(long, default_value = "genos-debug/soldier/a1/clips")]
    out: String,
    /// Only replace installed free walk cycles.
    #[arg(long, conflicts_with = "crouch_only")]
    walks_only: bool,
    /// Only replace installed crouch walk cycles.
    #[arg(long)]
    crouch_only: bool,
    /// Install sets in assets/anims, preserving their keys.
    #[arg(long)]
    write: bool,
}
#[derive(Clone, Deserialize)]
struct Gait {
    v: f64,
    #[serde(rename = "T")]
    period: f64,
    duty: f64,
    hs: f64,
    s1: f64,
    s2: f64,
    to: f64,
    lift: f64,
    skew: [f64; 2],
    cap: f64,
    flex: f64,
    yaw: f64,
    list: f64,
    tilt: f64,
    sway: f64,
    lean: f64,
    arm: f64,
    elbow: f64,
    elbow_swing: f64,
    arm_out: f64,
    width: f64,
    window: Option<[f64; 2]>,
    rate: Option<f64>,
    ext: Option<f64>,
    toe_out: Option<f64>,
    ankle_up: Option<f64>,
    prof: Option<[f64; 2]>,
    reach_from: Option<f64>,
    #[serde(default)]
    kick: bool,
    #[serde(default)]
    stagger: f64,
    #[serde(default)]
    back: f64,
    #[serde(default)]
    breath: f64,
    #[serde(default)]
    arm_bias: f64,
    plan: Vec<Vec<f64>>,
}
struct Leg {
    hip: Vec3,
    thigh: Vec3,
    shin: Vec3,
}
fn basis(axis: Vec3, pole: Vec3) -> Mat3 {
    let a = axis.normalize();
    let b = (pole - pole.dot(a) * a).normalize();
    Mat3::from_cols(a, b, a.cross(b))
}
impl Leg {
    fn new(sk: &Rig, s: &str) -> Self {
        let [hip, knee, ankle] = ["thigh", "shin", "foot"].map(|n| sk.head(&format!("{n}_{s}")));
        Self {
            hip,
            thigh: knee - hip,
            shin: ankle - knee,
        }
    }
    fn length(&self, flex: f64) -> f64 {
        (self.thigh + rx(flex) * self.shin).length()
    }
    // Ease squared reach as the knee approaches full extension to prevent snapping.
    fn within_reach(&self, hip: Vec3, ankle: Vec3) -> Vec3 {
        let full = self.length(0.).powi(2);
        let q1 = 2. * self.thigh.length() * self.shin.length() * (1. - 5_f64.to_radians().cos());
        let d = ankle - hip;
        let q = full - d.length_squared();
        if q >= q1 {
            return ankle;
        }
        let want = (full - q1 * (q / q1 - 1.).exp()).sqrt();
        let h = d.x.hypot(d.z);
        if h >= want {
            hip + d.normalize() * want
        } else {
            Vec3 {
                y: hip.y - (want * want - h * h).sqrt(),
                ..ankle
            }
        }
    }
    fn solve(&self, hip: Vec3, ankle: Vec3, pole: Vec3) -> (Quat, f64, f64) {
        let d = ankle.distance(hip);
        let (mut lo, mut hi) = (2., 170.);
        for _ in 0..60 {
            let mid = f64::midpoint(lo, hi);
            if self.length(mid) > d {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let flex = f64::midpoint(lo, hi);
        let v = self.thigh + rx(flex) * self.shin;
        let r = Quat::from_mat3(&(basis(ankle - hip, pole) * basis(v, Vec3::Z).transpose()));
        (r, flex, (hip + r * v).distance(ankle))
    }
}
struct Foot {
    ankle: Vec3,
    r: Quat,
    toe: Quat,
    planted: bool,
    phase: f64,
}
struct FramePlan {
    t: f64,
    psi: f64,
    list: f64,
    r: Quat,
    off: Vec3,
    feet: [Foot; 2],
    nod: f64,
}
struct Cycle {
    g: Gait,
    psi: f64,
    lat: Vec3,
    velocity: Vec3,
    cs: f64,
    yaw: f64,
    clear: f64,
    early: bool,
    pair: f64,
    cdf: Vec<f64>,
    base: [Vec3; 2],
    fm: f64,
    pelvis: Option<Quat>,
    rifle: bool,
    turn: f64,
}
pub(super) const DIRECTIONS: [(&str, f64); 16] = [
    ("f", 0.),
    ("fl", 45.),
    ("l", 90.),
    ("bl", 135.),
    ("b", 180.),
    ("br", -135.),
    ("r", -90.),
    ("fr", -45.),
    ("l67", 67.5),
    ("l112", 112.5),
    ("r112", -112.5),
    ("r67", -67.5),
    ("l22", 22.5),
    ("r22", -22.5),
    ("l157", 157.5),
    ("r157", -157.5),
];
fn quintic(x: f64) -> f64 {
    x.powi(3) * (10. - 15. * x + 6. * x * x)
}
impl Cycle {
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    fn new(mut g: Gait, name: &str, angle: f64) -> Self {
        let aim = name.starts_with("aim_walk");
        let early = name.starts_with("walk_");
        let (mut psi, mut pair, mut turn) = (0., 0., 0.5);
        let target = if aim {
            ((angle + 202.).rem_euclid(360.) - 180.).abs()
        } else {
            angle.abs()
        };
        if let Some(p) = g
            .plan
            .iter()
            .min_by(|a, b| (a[0] - target).abs().total_cmp(&(b[0] - target).abs()))
        {
            psi = if aim { -22. } else { angle.signum() * p[2] };
            turn = p[4];
            pair = p.get(5).copied().unwrap_or_default();
            g.v = p[1] * if aim { 0.8 } else { 1. };
            g.period = p.get(6).copied().unwrap_or(g.period) * if aim { 0.8 } else { 1. };
        }
        let rifle = name == "aim_idle";
        if rifle {
            psi = -26.;
        } else if name == "aim_idle_square" {
            psi = -4.;
            g.stagger = 0.04;
            g.width = 0.13;
            g.toe_out = Some(10.);
        }
        let a = angle.to_radians();
        let dir = Vec3::new(a.sin(), 0., a.cos());
        let lat = ry(psi) * Vec3::X;
        let cs = if g.v > 0. {
            dir.dot(ry(psi) * Vec3::Z)
        } else {
            1.
        };
        let lateral = if g.v > 0. { dir.dot(lat) } else { 0. };
        let yaw = psi + turn * lateral.clamp(-1., 1.).asin().to_degrees() * cs.signum();
        let mut clear = 0.;
        if early {
            g.sway = 0.016;
            g.list = 3.;
            if angle.abs() > 90. && angle.abs() < 180. {
                clear = 3. * (2. * a).sin();
            } else if angle.abs() < 90. {
                g.arm_out += 2.5 * (2. * a).sin().abs();
            }
        }
        let k = (0.45 + 0.55 * cs.abs())
            * (0.3 + 0.7 * cs.abs().min(1.))
            * if cs < 0. { 0.6 } else { 1. };
        g.hs *= k;
        g.to *= k;
        g.width += 0.08 * lateral.abs();
        let base = if rifle {
            [Vec3::new(0.15, 0., 0.14), Vec3::new(-0.15, 0., -0.14)]
        } else {
            SIDES.map(|(_, s)| s * (lat * g.width + g.stagger * (ry(psi) * Vec3::Z)))
        };
        let mut cdf = vec![0.];
        if g.window.is_some() {
            let [p, q] = if cs < 0. {
                [0.5, 0.5]
            } else {
                g.prof.unwrap_or([0.5, 0.5])
            };
            let mut sum = 0.;
            for i in 0..2000 {
                let mid = (f64::from(i) + 0.5) / 2000.;
                sum += mid.powf(p) * (1. - mid).powf(q);
                cdf.push(sum);
            }
            for x in &mut cdf {
                *x /= sum;
            }
        }
        Self {
            psi,
            lat,
            velocity: dir * g.v,
            cs,
            yaw,
            clear,
            early,
            pair,
            cdf,
            base,
            fm: 0.5,
            pelvis: None,
            rifle,
            turn: 0.,
            g,
        }
    }
    fn stance(&self, s: f64) -> (Vec3, f64) {
        let g = &self.g;
        let s = if self.cs < 0. { 1. - s } else { s };
        let (pivot, p) = if s < g.s1 {
            let x = s / g.s1;
            (
                HEEL,
                g.hs * if g.kick && self.cs < 0. {
                    (1. - x).powi(2)
                } else {
                    1. - smooth(x)
                },
            )
        } else if s <= g.s2 {
            return (Vec3::ZERO, 0.);
        } else {
            let x = (s - g.s2) / (1. - g.s2);
            (BALL, -g.to * if g.kick { x * x } else { smooth(x) })
        };
        (pivot - rx(-p) * pivot, p)
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    fn foot(&self, i: usize, t: f64) -> Foot {
        let g = &self.g;
        let s = SIDES[i].1;
        let u = (t / g.period - if i == 0 { 0. } else { 0.5 }).rem_euclid(1.);
        let yaw = ry(if self.rifle {
            [-8., -45.][i]
        } else {
            self.yaw + s * g.toe_out.unwrap_or(5.)
        });
        let base = self.base[i] + Vec3::Y * 0.08;
        let beta = g.duty;
        let duration = beta * g.period;
        let spot = |x: f64, rel: Vec3| base + self.velocity * duration * (self.fm - x) + yaw * rel;
        if u < beta {
            let phase = if g.v == 0. { 0.5 } else { u / beta };
            let (rel, p) = self.stance(phase);
            let r = yaw * rx(-p);
            return Foot {
                ankle: spot(phase, rel),
                r,
                toe: if p > 0. { r } else { yaw },
                planted: true,
                phase,
            };
        }
        let sig = (u - beta) / (1. - beta);
        let tau = (1. - beta) * g.period;
        let (rel1, p1) = self.stance(1.);
        let (rel0, p0) = self.stance(0.);
        let a0 = spot(1., rel1);
        let a1 = spot(0., rel0);
        let [start, end] = g.window.unwrap_or([0.06, 0.92]);
        let x = ((sig - start) / (end - start)).clamp(0., 1.);
        let prog = if self.cdf.len() < 2 {
            quintic(x)
        } else {
            let ix = x * 2000.;
            let j = ix.to_usize().unwrap_or_default().min(1999);
            self.cdf[j] + (self.cdf[j + 1] - self.cdf[j]) * (ix - j.to_f64().unwrap_or_default())
        };
        let mut ankle = a0 + (a1 + self.velocity * tau - a0) * prog - self.velocity * tau * sig;
        let [a, b] = g.skew;
        let peak = (a / (a + b)).powf(a) * (b / (a + b)).powf(b);
        ankle.y += g.lift * sig.powf(a) * (1. - sig).powf(b) / peak;
        ankle +=
            self.lat * s * 0.04 * (self.velocity.dot(self.lat) / g.v).abs() * 4. * sig * (1. - sig);
        let mut pitch = p1 + (p0 - p1) * smooth(sig);
        if g.kick {
            let (rel_e, p_e) = self.stance(0.9999);
            let hump = sig * (1. - sig).powi(2) * tau / (0.0001 * duration);
            ankle += yaw * (rel1 - rel_e) * hump;
            pitch += (p1 - p_e) * hump;
        }
        if self.pair > 0. && beta < 0.5 {
            let speed = self.velocity.dot(self.lat);
            let flight = (0.5 - beta) * g.period;
            let ts = sig * tau;
            let ease = |x: f64| {
                let k = (x / flight).clamp(0., 1.);
                k - (TAU * k).sin() / TAU
            };
            let paired = a0.dot(self.lat) - speed * ts
                + 0.5 * speed * g.period * (ease(ts) + ease(ts - flight - duration));
            ankle += self.lat * self.pair * (paired - ankle.dot(self.lat));
        }
        let r = yaw * rx(-pitch);
        let mut bend = pitch.min(0.);
        if bend < -g.to {
            bend = -g.to - 10. * ((-g.to - bend) / 10.).tanh();
        }
        Foot {
            ankle,
            r,
            toe: r * rx(bend),
            planted: false,
            phase: sig,
        }
    }
    fn frame(&self, t: f64) -> FramePlan {
        let g = &self.g;
        let a = TAU * t / g.period;
        let wave = (a - PI * g.duty).cos();
        let psi = self.psi
            + g.yaw
                * if g.v == 0. {
                    a.sin()
                } else {
                    -self.cs * a.cos()
                };
        let list = g.list
            * if self.early {
                (a + 0.5 * a.sin().powi(2)).sin()
            } else {
                wave
            };
        let tilt = g.tilt + if g.v > 0. { 1.5 * (2. * a).cos() } else { 0. };
        let r = self
            .pelvis
            .map_or_else(|| ry(psi) * rz(list) * rx(tilt), |q| ry(psi - self.psi) * q);
        let off = g.sway * wave * self.lat - g.back * (ry(self.psi) * Vec3::Z);
        FramePlan {
            t,
            psi,
            list,
            r,
            off,
            feet: [self.foot(0, t), self.foot(1, t)],
            nod: 0.,
        }
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "Keep the ordered stages of this gait cycle together"
    )]
    fn plan(&mut self, legs: &[Leg; 2], pelvis: Vec3) -> (Vec<FramePlan>, f64) {
        let n = (self.g.period * self.g.rate.unwrap_or(60.))
            .round_ties_even()
            .to_u32()
            .unwrap_or(60);
        let moving = self.g.v > 0.;
        let mut best_frames = vec![];
        let mut heights = vec![];
        let mut gap = 0.;
        for _ in 0..if moving { 3 } else { 1 } {
            let mut best = f64::NEG_INFINITY;
            for j in 0..if moving { 29 } else { 1 } {
                self.fm = if moving {
                    0.15 + 0.025 * f64::from(j)
                } else {
                    0.5
                };
                let frames: Vec<_> = (0..n)
                    .map(|i| self.frame(f64::from(i) * self.g.period / f64::from(n)))
                    .collect();
                let mut ext = 0_f64;
                let y: Vec<_> = frames
                    .iter()
                    .map(|f| {
                        let mut h = self.g.cap;
                        for (leg, ft) in legs.iter().zip(&f.feet) {
                            let sh = ft.phase;
                            if !ft.planted
                                && sh < self.g.reach_from.unwrap_or(2.)
                                && sh
                                    > if self.cs < 0. && self.g.kick {
                                        0.25
                                    } else {
                                        -1.
                                    }
                            {
                                continue;
                            }
                            let flex = 5.
                                + if ft.planted {
                                    self.g.flex
                                        * if self.cs < 0. { 0.5 } else { 1. }
                                        * (PI * sh).sin()
                                } else {
                                    0.
                                };
                            let hip = f.r * (leg.hip - pelvis) + pelvis + f.off;
                            let d = ft.ankle - hip;
                            let dh = d.x.hypot(d.z);
                            let l = leg.length(flex);
                            h = h.min(
                                if dh < l {
                                    d.y + (l * l - dh * dh).sqrt()
                                } else {
                                    -1.
                                } - 0.002,
                            );
                            let v = f.r.inverse() * d;
                            ext = ext.max((-v.z).atan2(-v.y).to_degrees());
                        }
                        h
                    })
                    .collect();
                let score = min(&y)
                    - 0.01
                        * (ext - self.g.ext.unwrap_or(26.)
                            + if self.cs < 0. && self.g.v > 3. {
                                4.
                            } else {
                                0.
                            })
                        .max(0.);
                if score > best {
                    best = score;
                    best_frames = frames;
                    heights = y;
                }
            }
            gap = best_frames
                .iter()
                .map(|f| {
                    let [a, b] = &f.feet;
                    [Vec3::ZERO, HEEL, TOE]
                        .map(|p| (a.ankle + a.r * p - b.ankle - b.r * p).dot(self.lat))
                        .into_iter()
                        .fold(f64::INFINITY, f64::min)
                })
                .fold(f64::INFINITY, f64::min);
            if gap >= 0.118 {
                break;
            }
            let d = (0.12 - gap) * 0.5 * self.lat;
            self.base[0] += d;
            self.base[1] -= d;
        }
        // Truncated Fourier reconstruction avoids abrupt changes at stance boundaries.
        let phase: Vec<_> = (0..n).map(|i| TAU * f64::from(i) / f64::from(n)).collect();
        let mean = heights.iter().sum::<f64>() / f64::from(n);
        let mut y = vec![mean; heights.len()];
        for k in 1..=if self.early { 2 } else { 6 } {
            let harmonic: Vec<_> = phase.iter().map(|a| (a * f64::from(k)).sin_cos()).collect();
            let sin = harmonic
                .iter()
                .zip(&heights)
                .map(|(p, h)| p.0 * h)
                .sum::<f64>();
            let cos = harmonic
                .iter()
                .zip(&heights)
                .map(|(p, h)| p.1 * h)
                .sum::<f64>();
            for (h, (s, c)) in y.iter_mut().zip(harmonic) {
                *h += 2. * (sin * s + cos * c) / f64::from(n);
            }
        }
        if self.early {
            let scale =
                (0.032 * self.g.period.powi(2).min(1.) / (max(&y) - min(&y)).max(1e-8)).min(1.);
            for (h, f) in y.iter_mut().zip(&mut best_frames) {
                *h = mean + (*h - mean) * scale;
                f.nod = smooth((self.g.v - 1.1) / 0.3) * (*h - mean).atan2(1.4).to_degrees();
            }
        }
        let shift = y.iter().zip(heights).map(|(a, b)| a - b).fold(0., f64::max);
        for (h, f) in y.into_iter().zip(&mut best_frames) {
            f.off.y += h - shift;
        }
        (best_frames, gap)
    }
}
fn min(v: &[f64]) -> f64 {
    v.iter().copied().fold(f64::INFINITY, f64::min)
}
fn max(v: &[f64]) -> f64 {
    v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
}

const UPPER: [&str; 13] = [
    "spine",
    "chest",
    "neck",
    "head",
    "clavicle_l",
    "clavicle_r",
    "upper_arm_l",
    "upper_arm_r",
    "forearm_l",
    "forearm_r",
    "hand_l",
    "hand_r",
    "weapon",
];
#[expect(
    clippy::too_many_lines,
    reason = "Keep the ordered stages of this gait cycle together"
)]
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(&args.skeleton)?;
    let legs = SIDES.map(|(s, _)| Leg::new(&sk, s));
    let hands: Set = read("assets/anims/humanoid_hands.clips")?;
    let reference: Set = read("assets/test/anims/test_humanoid_locomotion.clips")?;
    let src = reference.get("aim_idle")?;
    let gaits: HashMap<String, Gait> = serde_json::from_str(include_str!("gaits.json"))?;
    let make = |name: &str, gait: &str, angle: f64| -> Result<Clip> {
        let mut c = Cycle::new(gaits[gait].clone(), name, angle);
        let aim = gait == "aim_idle";
        if aim {
            let p = src.pose(0.);
            let turn = p.local("root") * p.local("pelvis");
            let v = turn * Vec3::Z;
            c.pelvis = Some(ry(c.psi - v.x.atan2(v.z).to_degrees()) * turn);
            c.g.period = src.duration;
        }
        let (frames, gap) = if name.starts_with("turn_") {
            c.turn = angle;
            c.g.period = 1.1;
            (cycles::turns(&c), 0.)
        } else {
            c.plan(&legs, sk.head("pelvis"))
        };
        let mut clip = keys(&sk, name, &c, &legs, &frames, gap)?;
        if aim {
            clip.tracks.retain(|tr| !UPPER.contains(&tr.bone.as_str()));
            clip.tracks.extend(
                src.tracks
                    .iter()
                    .filter(|tr| UPPER.contains(&tr.bone.as_str()))
                    .cloned(),
            );
        }
        plants(&sk, &mut clip);
        fingers(&mut clip, &hands)?;
        Ok(clip)
    };
    let mut loco = vec![];
    let mut dirs = vec![];
    let partial = args.walks_only || args.crouch_only;
    let selected = if args.crouch_only {
        "crouch_walk"
    } else {
        "walk"
    };
    if !partial {
        for n in ["idle", "crouch_idle", "aim_idle", "aim_idle_square"] {
            loco.push(make(
                n,
                if n == "aim_idle_square" {
                    "aim_idle"
                } else {
                    n
                },
                0.,
            )?);
        }
        loco.push(make("turn_l_90", "idle", 90.)?);
        loco.push(make("turn_r_90", "idle", -90.)?);
    }
    for gait in ["walk", "run", "crouch_walk", "aim_walk"] {
        if partial && gait != selected {
            continue;
        }
        let aimed = gait == "aim_walk";
        for (suffix, angle) in &DIRECTIONS[..if aimed { 16 } else { 12 }] {
            let mut clip = make(
                &format!("{gait}_{suffix}"),
                if aimed { "walk" } else { gait },
                *angle,
            )?;
            if partial {
                sk.convert(&mut clip, true);
            }
            if *suffix == "f" && !aimed {
                if gait == "crouch_walk" && !partial {
                    loco.push(make("sprint", "sprint", 0.)?);
                }
                loco.push(clip.renamed(gait));
            }
            dirs.push(clip);
        }
    }
    let out = if args.write {
        "assets/anims"
    } else {
        &args.out
    };
    let files = ["humanoid_locomotion.clips", "humanoid_directional.clips"];
    if partial {
        let mut replacements: HashMap<_, _> = loco
            .into_iter()
            .chain(dirs)
            .map(|c| (c.name.clone(), c))
            .collect();
        let mut sets = vec![];
        for file in files {
            let mut doc: serde_json::Value = read(format!("assets/anims/{file}"))?;
            if doc["skeleton"]["key"] != sk.key {
                return Err(format!("{file} belongs to a different skeleton").into());
            }
            for clip in doc["clips"].as_array_mut().ok_or("missing clips")? {
                if let Some(new) = replacements.remove(clip["name"].as_str().unwrap_or_default()) {
                    *clip = json!(new);
                }
            }
            sets.push(doc);
        }
        if !replacements.is_empty() {
            return Err(format!("missing installed walks: {:?}", replacements.keys()).into());
        }
        for (file, doc) in files.into_iter().zip(sets) {
            write(format!("{out}/{file}"), &doc)?;
        }
    } else {
        for (file, clips) in files.into_iter().zip([loco, dirs]) {
            write(
                format!("{out}/{file}"),
                &json!({"format":"genos-clip-set","version":1,"key":key(&format!("assets/anims/{file}"))?,"skeleton":{"path":SKEL,"key":sk.key},"clips":clips}),
            )?;
        }
    }
    Ok(())
}
