use super::{
    clip_from, direction, euler, excessive, fit, fold, head, past, rot, round4, rounded, rx, ry,
    stance, twists, yaw, Arc, Clip, Context, Frame, Key, Layer, Pose, Quat, Rig, Track, Vec3,
    World, AIM_POLE, LEFT, SIDES, UPPER,
};
pub const GRID: [(&str, f64, f64); 9] = [
    ("aim_c", 0., 0.),
    ("aim_u", 0., 45.),
    ("aim_d", 0., -45.),
    ("aim_l", 45., 0.),
    ("aim_r", -45., 0.),
    ("aim_ul", 45., 45.),
    ("aim_ur", -45., 45.),
    ("aim_dl", 45., -45.),
    ("aim_dr", -45., -45.),
];
pub const LEGS: [&str; 6] = ["thigh_l", "thigh_r", "shin_l", "shin_r", "foot_l", "foot_r"];
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
fn solve_leg(sk: &Rig, p: &mut Pose, s: &str, ankle: Frame, knee: Vec3) {
    let w = sk.pose(p);
    let [th, sh, ft] = ["thigh", "shin", "foot"].map(|b| format!("{b}_{s}"));
    let hip = head(sk, &w, &th);
    let u = sk.head(&sh) - sk.head(&th);
    let v = sk.head(&ft) - sk.head(&sh);
    let l = u.length();
    let m = v.length();
    let delta = ankle.t - hip;
    let d = delta.length().min((l + m) * 0.9999);
    let axis = delta.normalize();
    let pole = knee - hip;
    let perp = (pole - axis * pole.dot(axis)).normalize();
    let x = (l * l - m * m + d * d) / (2. * d);
    let k = axis * x + perp * (l * l - x * x).max(0.).sqrt();
    let upper = Quat::from_rotation_arc(w[&th].r * (u / l), k.normalize()) * w[&th].r;
    let initial = upper * w[&th].r.inverse() * w[&sh].r;
    let lower = Quat::from_rotation_arc(initial * (v / m), (axis * d - k).normalize()) * initial;
    p.set(&th, w["pelvis"].r.inverse() * upper);
    p.set(&sh, upper.inverse() * lower);
    p.set(&ft, lower.inverse() * ankle.r);
}
pub fn key_past(sk: &Rig, c: &Clip, n: &str) -> f64 {
    c.track(n).map_or(0., |t| {
        (excessive(sk, n, rot(t.at(0.).rotation)) - 0.02).max(0.)
    })
}
pub struct Grid<'a> {
    pub ctx: &'a Context,
    pub center: &'a Layer,
    pub start: Option<&'a [f64]>,
}
impl Grid<'_> {
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "Keep the ordered stages of this pose solve together"
    )]
    pub fn row(&self, name: &str, y: f64, pitch: f64) -> (Clip, World) {
        let sk = &self.ctx.sk;
        let cfg = &self.ctx.cfg;
        let center = self.center;
        let base = center.full();
        let w0 = sk.pose(&base);
        let pelvis = w0["pelvis"].r;
        let rolls = stance(sk, &w0, 0.).roll;
        let balls = ["toes_l", "toes_r"].map(|n| head(sk, &w0, n));
        let steep = self.start.is_some() && pitch != 0.;
        let down = (-pitch / 45.).max(0.);
        let up = (pitch / 45.).max(0.);
        let h0 = cfg["STEEP_HIP_DOWN"] * down - cfg["STEEP_HIP_UP"] * up;
        let dir = direction(y, pitch);
        let knee = if steep {
            cfg["STEEP_KNEE_DROP"]
        } else {
            cfg["KNEE_DROP"]
        };
        let back = if steep {
            cfg["STEEP_SIT_BACK"]
        } else {
            cfg["SIT_BACK"]
        };
        let drop = Vec3::new(0., -knee * down - cfg["KNEE_DROP_UP"] * up, -back * down);
        let pose = |v: &[f64], finish: bool, smooth: bool| {
            let hip = v[0];
            let pivot = ry(v[1]);
            let target = Quat::from_axis_angle(dir, v[2].to_radians())
                * ry(y)
                * rx(-pitch * v[4])
                * center.chest;
            let h = if steep {
                v[5]
            } else {
                cfg["HIP_DOWN"] * down - cfg["HIP_UP"] * up
            };
            let mut out = base.clone();
            out.set("root", ry(hip) * w0["root"].r);
            let pel = ry(y) * rx(h) * ry(hip - y) * pelvis;
            out.set("pelvis", out.local("root").inverse() * pel);
            out.off
                .insert("pelvis".into(), base.offset("pelvis") + drop);
            for (i, (side, _)) in SIDES.into_iter().enumerate() {
                let foot = format!("foot_{side}");
                let turn = |n: &str| balls[i] + pivot * (head(sk, &w0, n) - balls[i]);
                solve_leg(
                    sk,
                    &mut out,
                    side,
                    Frame {
                        r: pivot * w0[&foot].r,
                        t: turn(&foot),
                    },
                    turn(&format!("shin_{side}")) + pelvis * Vec3::Z * 0.2,
                );
            }
            let hips = pel * pelvis.inverse();
            let left = target * center.chest.inverse() * hips.inverse();
            let spine = Quat::IDENTITY.slerp(left, v[3]) * hips * w0["spine"].r;
            out.set("spine", pel.inverse() * spine);
            out.set("chest", spine.inverse() * target);
            let mut w = sk.pose(&out);
            let mut source = center.clone();
            if let Some(start) = self.start.filter(|_| finish && steep && v[4] < 0.995) {
                let mut p = center.clone();
                p.base = Arc::new(out.clone());
                p.set("spine", out.local("spine"));
                p.chest = w["chest"].r;
                let turn = p.chest * center.chest.inverse();
                let mut sol = self
                    .ctx
                    .solve_aim(&p, dir, Some(p.chest), Some(start), turn);
                self.ctx
                    .clear_pole(&mut sol.pose, "r", turn * AIM_POLE, 0.003, false);
                self.ctx
                    .clear_pole(&mut sol.pose, "l", turn * LEFT, 0.003, false);
                sol.print(name);
                for b in UPPER {
                    if b != "chest" && sol.pose.turns.contains_key(b) {
                        source.set(b, sol.pose.get(b));
                    }
                }
                w = sol.pose.world(sk);
            }
            let mut c = clip_from(name, &vec![(0., source)], 0., Some(pelvis));
            for n in ["root", "pelvis"]
                .into_iter()
                .chain(LEGS)
                .chain(["spine", "chest"])
            {
                let q = base.local(n).inverse() * out.local(n);
                if let Some(tr) = c.tracks.iter_mut().find(|tr| tr.bone == n) {
                    let k = &mut tr.keys[0];
                    k.rotation = round4(euler(rot(k.rotation) * q));
                    if n == "pelvis" && drop != Vec3::ZERO {
                        k.offset = Some(drop.map(|x| rounded(x, 1e5)));
                    }
                } else {
                    c.tracks.push(Track {
                        bone: n.into(),
                        keys: vec![Key {
                            // Preserve sub-key differences for the numerical Jacobian.
                            rotation: if smooth { euler(q) } else { round4(euler(q)) },
                            ..Key::default()
                        }],
                    });
                }
            }
            (c, w)
        };
        if pitch == 0. && y == 0. {
            return pose(&[0., 0., 0., 0.5, 1., 0.], true, false);
        }
        let residual = |v: &[f64], smooth: bool| {
            let (c, w) = pose(v, false, smooth);
            let st = stance(sk, &w, y);
            let [spine, chest, waist] = twists(sk, &w);
            let hips = yaw(w["pelvis"].r) - yaw(pelvis) - v[1];
            let ball = head(sk, &w, "toes_l")
                .distance(balls[0])
                .max(head(sk, &w, "toes_r").distance(balls[1]));
            let fold_max = if steep && pitch < 0. {
                cfg["FOLD_STEEP"]
            } else {
                cfg["FOLD_MAX"]
            };
            let arch = if steep {
                cfg["ARCH_STEEP"]
            } else {
                cfg["ARCH_MAX"]
            };
            let over = |x: f64| x.max(0.) / 0.2;
            let f = fold(&w);
            let mut r = vec![
                st.lateral / 0.3,
                over(st.roll.abs() - cfg["HEAD_ROLL_MAX"] + 3.),
                over(waist.abs() - cfg["WAIST_GOAL"]),
                waist / 15.,
                (spine - chest) / 2.,
                over(spine.abs().max(chest.abs()) - cfg["TWIST_MAX"] + 1.),
                (hips.abs() - cfg["HIP_MAX"] + 0.3).max(0.) / 0.1,
                v[1] / 4.,
                (st.roll - rolls) / 6.,
                over(f - fold_max + 2.),
                over(-f - arch),
                (ball - 0.003).max(0.) / 0.0005,
                if steep {
                    over(st.lean - cfg["LEAN_DOWN_MAX"] + 2.)
                } else {
                    0.
                },
                if steep {
                    over(-cfg["LEAN_BACK_MAX"] + 1. - st.lean)
                } else {
                    0.
                },
                (v[4] - 1.) / 0.5,
                (v[5] - h0) / 20.,
                if steep {
                    st.lean
                        - if pitch < 0. {
                            cfg["LEAN_DOWN_MAX"] - 1.
                        } else {
                            1. - cfg["LEAN_BACK_MAX"]
                        }
                } else {
                    0.
                },
            ];
            r.extend(
                ["spine_1", "spine_2", "chest"]
                    .into_iter()
                    .chain(LEGS)
                    .map(|n| past(sk, &w, n) / 0.02),
            );
            r.extend(LEGS.map(|n| key_past(sk, &c, n) / 0.02));
            r
        };
        let pivot = cfg["FOOT_PIVOT_MAX"];
        let min_k = if steep {
            cfg["STEEP_K_MIN"].min(1. - 1e-6)
        } else {
            1. - 1e-6
        };
        let (lo, hi) = if steep {
            (-15., 40.)
        } else {
            (h0 - 1e-6, h0 + 1e-6)
        };
        let solve = |smooth| {
            fit(
                &[
                    vec![y, 0., 0., 0.5, 1., h0],
                    vec![0.6 * y, 0., 0., 0.5, if steep { 0.7 } else { 1. }, h0],
                ],
                &[y - 70., -pivot, -30., 0.15, min_k, lo],
                &[y + 70., pivot, 30., 0.95, 1., hi],
                |v| residual(v, smooth),
            )
        };
        // Match the quantized leg keys that the engine reads. At a joint
        // stop rounding can hide the slope from the finite differences.
        // Retry with smooth angles when the additive correction is larger
        // than clipsets can hold, then round only the saved result.
        let mut best = solve(false);
        let excess = |v: &[f64]| {
            let (clip, _) = pose(v, false, false);
            LEGS.map(|n| key_past(sk, &clip, n))
                .into_iter()
                .fold(0., f64::max)
        };
        let miss = excess(&best);
        if miss > 0.98 {
            let candidate = solve(true);
            if excess(&candidate) < miss {
                best = candidate;
            }
        }
        println!(
            "INFO {name}: chest takes {:0.2} of the pitch, hips bend {:+0.1} deg",
            best[4], best[5]
        );
        pose(&best, true, false)
    }
}
