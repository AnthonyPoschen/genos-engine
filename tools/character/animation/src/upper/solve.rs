use super::{
    clavicles, clearance, head, look, neck, neck_rom, past, rot, rx, ry, stance, wrap, yaw, Clip,
    Context, Frame, Layer, Pose, Quat, Rig, Vec3, Weapon, AIM_POLE, BUTT, EYE, LEFT, SUPPORT,
};
pub struct Solution {
    pub pole: Vec3,
    pub pose: Layer,
    pub x: Vec<f64>,
    pub miss: f64,
    pub cheek: f64,
    pub hands: [f64; 4],
    pub face: [f64; 2],
}
pub fn fit(
    starts: &[Vec<f64>],
    lo: &[f64],
    hi: &[f64],
    res: impl Fn(&[f64]) -> Vec<f64>,
) -> Vec<f64> {
    let mut best = (f64::INFINITY, starts[0].clone());
    for x in starts {
        let x = genos_character::least_squares(x, lo, hi, 150 * (x.len() + 1), &res);
        let cost = res(&x).iter().map(|v| v * v).sum::<f64>();
        if cost < best.0 {
            best = (cost, x);
        }
    }
    // Refine with a smooth parameterization of the feasible intervals. A
    // projected Gauss-Newton step may stall when a clavicle hits its stop.
    if lo.iter().chain(hi).all(|x| x.is_finite()) && lo.iter().zip(hi).all(|(a, b)| a < b) {
        let mid: Vec<_> = lo.iter().zip(hi).map(|(a, b)| (a + b) * 0.5).collect();
        let scale: Vec<_> = lo.iter().zip(hi).map(|(a, b)| (b - a) * 0.5).collect();
        let map = |x: &[f64]| {
            x.iter()
                .enumerate()
                .map(|(i, t)| mid[i] + scale[i] * t.sin())
                .collect::<Vec<_>>()
        };
        let x: Vec<_> = best
            .1
            .iter()
            .enumerate()
            .map(|(i, v)| ((v - mid[i]) / scale[i]).clamp(-0.99999, 0.99999).asin())
            .collect();
        let answer = map(&genos_character::least_squares(
            &x,
            &vec![f64::NEG_INFINITY; x.len()],
            &vec![f64::INFINITY; x.len()],
            350 * (x.len() + 1),
            |t| res(&map(t)),
        ));
        if res(&answer).iter().map(|v| v * v).sum::<f64>() < best.0 {
            return answer;
        }
    }
    best.1
}
pub fn place(
    sk: &Rig,
    p: &mut Layer,
    gun: &Weapon,
    weapon: Frame,
    grip: Frame,
    poles: [Vec3; 2],
) -> [f64; 4] {
    let hand = gun.hold(sk, p, weapon.r, weapon.t, Vec3::ZERO);
    let (mr, br) = p.arm(sk, "r", hand, poles[1], None, false);
    let left = gun.frame(&p.world(sk)).then(grip);
    let (ml, bl) = p.arm(sk, "l", left, poles[0], None, false);
    [mr, ml, br, bl]
}
pub fn hinge(base: &mut Pose, deg: f64) {
    let q = rx(deg);
    base.set("pelvis", base.local("pelvis") * q);
    for n in ["thigh_l", "thigh_r"] {
        base.set(n, q.inverse() * base.local(n));
    }
}
impl Context {
    pub fn stance_base(&self, source: &Clip, key: Quat, heading: Option<f64>) -> Layer {
        let mut base = source.pose(0.);
        hinge(&mut base, self.cfg["HIP"]);
        let pelvis = self.sk.pose(&base)["pelvis"].r;
        let hips = yaw(pelvis);
        let spine = pelvis.inverse()
            * ry(heading.map_or(hips, |a| hips + 0.5 * (a - hips)))
            * rx(self.cfg["SPINE_LEAN"]);
        base.set("spine", spine);
        let mut p = Layer::new(base, key);
        p.set("spine", spine);
        p
    }
    pub fn center(&self, source: &Clip, key: Quat) -> Solution {
        let base = self.stance_base(source, key, None);
        let first = self.solve_aim(&base, Vec3::Z, None, None, Quat::IDENTITY);
        let base = self.stance_base(source, key, Some(yaw(first.pose.chest)));
        let mut sol = self.solve_aim(&base, Vec3::Z, None, None, Quat::IDENTITY);
        if self.wear == "carrier" {
            sol.pole = self
                .clear_pole(&mut sol.pose, "r", AIM_POLE, 0.003, false)
                .0;
            self.clear_pole(&mut sol.pose, "l", LEFT, 0.003, false);
        }
        sol
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "Keep the ordered stages of this pose solve together"
    )]
    pub fn solve_aim(
        &self,
        base: &Layer,
        dir: Vec3,
        chest: Option<Quat>,
        start: Option<&[f64]>,
        pole_turn: Quat,
    ) -> Solution {
        let sk = &self.sk;
        let cfg = &self.cfg;
        let fixed = chest.is_some();
        let yaw0 = dir.x.atan2(dir.z).to_degrees();
        let pitch = dir.y.clamp(-1., 1.).asin().to_degrees();
        let build = |x: &[f64]| {
            let mut p = base.clone();
            p.chest = chest.unwrap_or_else(|| rot(Vec3::from_slice(x)));
            let (n, h) = neck(sk, Vec3::from_slice(&x[3..]));
            p.set("neck", n);
            p.set("head", h);
            p.set("neck_curve", rot(Vec3::new(x[12], 0., x[13])));
            p.set("clavicle_r", rot(Vec3::new(0., x[6], x[7])));
            p.set("clavicle_l", ry(-6.));
            let w = p.world(sk);
            let eye = w["head"].point(EYE);
            let r = look(dir, Vec3::Y, x[11]);
            let rifle = Frame {
                r,
                t: eye - r * Vec3::new(0., cfg["SIGHT_Y"], x[8]),
            };
            let butt = rifle.point(BUTT + Vec3::Y * x[9]);
            let pocket = w["clavicle_r"].point(self.pocket()) + w["chest"].r * Vec3::X * x[10];
            let cheek = self.skin.cheek(&w, rifle);
            let face = [
                wrap(yaw(w["head"].r) - yaw0),
                (w["head"].r * Vec3::Z).y.clamp(-1., 1.).asin().to_degrees() - pitch,
            ];
            (p, w, rifle, butt - pocket, cheek, face)
        };
        let [forward, up, eye, butt, cant] = if fixed {
            [
                cfg["STEEP_CLAVICLE_FWD"],
                cfg["STEEP_CLAVICLE_UP"],
                cfg["STEEP_EYE_Z_MIN"],
                cfg["STEEP_BUTT_UP"],
                cfg["STEEP_CANT"],
            ]
        } else {
            [
                cfg["AIM_CLAVICLE_FWD"],
                cfg["AIM_CLAVICLE_UP"],
                -0.21,
                cfg["BUTT_UP"],
                cfg["CANT_MAX"],
            ]
        };
        let upper = if fixed {
            if pitch < 0. {
                cfg["STEEP_SHOULDER_TOP"]
            } else {
                cfg["STEEP_UP_SHOULDER_TOP"]
            }
        } else {
            cfg["SHOULDER_TOP"]
        };
        let [fl, sd, tw] =
            ["NECK_FLEX_MAX", "NECK_SIDE_MAX", "NECK_TWIST_MAX"].map(|n| cfg[n] - 0.5);
        let residuals = |x: &[f64]| {
            let (_, w, rifle, error, cheek, [y, p]) = build(x);
            let mut r = (error / 0.002).to_array().to_vec();
            // Keep the closest point on the physical pad in the solve. On steep
            // rows the nominal butt point can fall below its lower edge.
            let pocket = rifle.inverse().point(w["clavicle_r"].point(self.pocket()));
            let pad = Vec3::new(0., pocket.y.clamp(-0.066, 0.065), BUTT.z);
            r.push((pocket.distance(pad) - 0.0075).max(0.) / 0.0002);
            if !fixed {
                r.extend([
                    (x[0] - cfg["LEAN"]) / 4.,
                    (x[1] - cfg["BLADE"]) / 10.,
                    x[2] / 6.,
                ]);
            }
            r.extend([
                (x[3] - 8.) / 12.,
                x[4] / 6.,
                x[6] / 12.,
                x[7] / 12.,
                (x[8] + 0.11) / 0.3,
                x[9] / 0.04,
                x[10] / 0.03,
                x[11] / 4.,
            ]);
            if !fixed {
                r.push((y.abs() - cfg["HEAD_YAW_GOAL"] + 0.5).max(0.) / cfg["FACE_YAW_BAND"]);
            }
            r.extend([
                y.to_radians() / cfg["HEAD_FACE"],
                (p.abs() - cfg["FACE_PITCH_FREE"]).max(0.).to_radians() / cfg["HEAD_FACE"],
                x[12] / 6.,
                x[13] / 6.,
                (cheek + 0.008) / 0.004,
            ]);
            let st = stance(sk, &w, yaw0);
            let over = |a: f64| a.max(0.) / 0.2;
            r.extend([
                st.lateral / 0.3,
                over(st.lean - cfg["LEAN_MAX"] + 0.5),
                over(-cfg["LEAN_MAX"] + 0.5 - st.lean),
                over(st.roll.abs() - cfg["HEAD_ROLL_MAX"] + 2.5),
            ]);
            if !fixed {
                r.push(st.shoulders - cfg["SHOULDER_AIM"]);
            }
            let n = neck_rom(sk, &w).abs();
            r.extend([over(n.x - fl), over(n.y - sd), over(n.z - tw)]);
            r.extend(
                ["neck_1", "neck_2", "head", "clavicle_r", "clavicle_l"]
                    .map(|b| past(sk, &w, b) / 0.02),
            );
            let c = clavicles(sk, &w);
            r.extend(c.map(|a| over(a[0].abs() - forward + 0.5)));
            r.extend(c.map(|a| over(a[1] - up + 0.5)));
            r.push((upper + 0.003 - self.skin.shoulder(&w)).max(0.) / 0.002);
            r
        };
        let blade = cfg["BLADE"];
        let cx = cfg["NECK_CURVE_MAX"];
        let cz = cfg["NECK_CURVE_SIDE_MAX"];
        let lo = [
            -10.,
            blade - 15.,
            -20.,
            -fl,
            -sd,
            -tw,
            0.5 - forward,
            -up,
            eye,
            -butt,
            0.,
            -cant,
            -cx,
            -cz,
        ];
        let hi = [
            40.,
            10.,
            20.,
            fl,
            sd,
            tw,
            forward - 0.5,
            up,
            -0.06,
            0.,
            cfg["INBOARD"],
            cant,
            cx,
            cz,
        ];
        let mut starts = vec![];
        if !fixed {
            starts.push(vec![
                cfg["LEAN"],
                blade * 0.7,
                2.,
                25.,
                3.,
                5.,
                0.5 - forward,
                3.,
                -0.17,
                -butt,
                0.,
                -cant,
                cx,
                cz,
            ]);
        }
        if let Some(start) = start {
            for f in [start[3], -25., -12., 15.] {
                for u in [start[7], 15.] {
                    let mut v = start.to_vec();
                    v[3] = f;
                    v[7] = u;
                    starts.push(v);
                }
            }
        } else {
            for z in [-0.11, -0.15, -0.18] {
                for c in [0., 10.] {
                    starts.push(vec![
                        cfg["LEAN"],
                        blade,
                        0.,
                        8.,
                        0.,
                        tw * 0.8,
                        0.,
                        0.,
                        z,
                        -0.02,
                        0.,
                        0.,
                        c,
                        0.,
                    ]);
                }
            }
        }
        let mut x = fit(&starts, &lo, &hi, residuals);
        // Freeze active bounds while refining the free angles. Otherwise
        // a projected step at a clavicle stop can leave a centimetre gap.
        for _ in 0..5 {
            let cost = |x: &[f64]| residuals(x).iter().map(|v| v * v).sum::<f64>();
            let mut lower = lo;
            let mut upper = hi;
            let err = cost(&x);
            for i in 0..x.len() {
                let mut step = x.clone();
                let delta = 1e-5 * (hi[i] - lo[i]);
                if x[i] < lo[i] + delta {
                    step[i] += delta;
                } else if x[i] > hi[i] - delta {
                    step[i] -= delta;
                } else {
                    continue;
                }
                if cost(&step) > err {
                    lower[i] = x[i];
                    upper[i] = x[i];
                }
            }
            x = genos_character::least_squares(&x, &lower, &upper, 75 * (x.len() + 1), residuals);
            if cost(&x) > err - 1e-8 {
                break;
            }
        }
        let (mut pose, _, frame, error, cheek, face) = build(&x);
        let hands = place(
            sk,
            &mut pose,
            &self.rifle,
            frame,
            Frame {
                r: rot(SUPPORT),
                t: self.rifle.sockets["foregrip_l"],
            },
            [pole_turn * LEFT, pole_turn * AIM_POLE],
        );
        Solution {
            pole: AIM_POLE,
            pose,
            x,
            miss: error.length(),
            cheek,
            hands,
            face,
        }
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    pub fn clear_pole(
        &self,
        p: &mut Layer,
        s: &str,
        pole: Vec3,
        margin: f64,
        skip: bool,
    ) -> (Vec3, f64) {
        let sk = &self.sk;
        let w = p.world(sk);
        let hd = format!("hand_{s}");
        let arm = format!("upper_arm_{s}");
        let fore = format!("forearm_{s}");
        let hand = Frame {
            r: w[&hd].r,
            t: head(sk, &w, &hd),
        };
        let shoulder = head(sk, &w, &arm);
        let axis = (hand.t - shoulder).normalize();
        let mut best = (pole, f64::NEG_INFINITY);
        let mut low = None;
        let mut height = f64::INFINITY;
        for i in -36..36 {
            let a = f64::from(i) * 5.;
            let q = Quat::from_axis_angle(axis, a.to_radians()) * pole;
            let mut trial = p.clone();
            trial.arm(sk, s, hand, q, None, false);
            let tw = trial.world(sk);
            let c = clearance(sk, &tw, &self.kit, s, skip).0
                - 0.01
                    * [&arm, &fore, &hd]
                        .map(|n| past(sk, &tw, n))
                        .iter()
                        .sum::<f64>();
            let e = tw["chest"].r.inverse() * (head(sk, &tw, &fore) - shoulder);
            let y = e.y + 0.5 * e.x.abs() + 0.002 * a.abs() / 5.;
            if c > best.1 {
                best = (q, c);
            }
            if c >= margin && (i == 0 || y < height) {
                low = Some((q, c));
                height = y;
                if i == 0 {
                    break;
                }
            }
        }
        let pick = low.unwrap_or(best);
        p.arm(sk, s, hand, pick.0, None, false);
        pick
    }
}
