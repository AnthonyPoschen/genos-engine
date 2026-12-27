use super::{
    clavicles, clearance, direction, fold, head, neck_rom, pose, stance, twists, violations, wrap,
    yaw, Context, Frames, Layer, Result, Rig, Solution, Vec3, World, BUTT, EYE, SIDES,
};
use pose::{down, POCKET};
#[derive(Default)]
pub struct Gates {
    pub failures: Vec<String>,
}
fn rom(sk: &Rig, w: &World) -> bool {
    let n = neck_rom(sk, w);
    let mut low = Vec3::splat(-180.);
    let mut high = Vec3::splat(180.);
    let share = &sk.shares["head_turn"];
    for (i, b) in share.bones.iter().enumerate() {
        if let Some(l) = sk.bones[b].limit {
            let p = Vec3::new(share.flex[i], share.side[i], share.twist[i]);
            low = low.max(Vec3::new(l.flex[0], l.side[0], l.twist[0]) / p);
            high = high.min(Vec3::new(l.flex[1], l.side[1], l.twist[1]) / p);
        }
    }
    let clav = sk.bones["clavicle_l"].limit;
    n.cmpge(low - 0.05).all()
        && n.cmple(high + 0.05).all()
        && clavicles(sk, w).iter().all(|c| {
            clav.is_none_or(|l| c[0].abs() <= l.side[1].min(-l.side[0]) && c[1] <= l.flex[1])
        })
        && violations(sk, w).is_empty()
}
fn twist_ok([a, b, c]: [f64; 3]) -> bool {
    a.abs().max(b.abs()) <= 12. && c.abs() <= 20.
}
impl Gates {
    pub fn test(&mut self, ok: bool, msg: String) {
        println!("{} {msg}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failures.push(msg);
        }
    }
    pub fn twist(&mut self, name: &str, tw: [f64; 3]) {
        self.test(
            twist_ok(tw),
            format!("{name}: spine, chest and waist twist {tw:0.2?} deg"),
        );
    }
    pub fn range(&mut self, name: &str, sk: &Rig, w: &World) {
        self.test(
            rom(sk, w),
            format!(
                "{name}: neck {:0.2} clavicles {:0.2?} past limits {:?}",
                neck_rom(sk, w),
                clavicles(sk, w),
                violations(sk, w)
            ),
        );
    }
    pub fn clear(&mut self, name: &str, ctx: &Context, w: &World) {
        let (margin, label) = ["l", "r"]
            .map(|s| clearance(&ctx.sk, w, &ctx.kit, s, false))
            .into_iter()
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .unwrap_or_default();
        let msg = format!("{name}: {label} margin {:0.2} cm", 100. * margin);
        if ctx.wear == "carrier" {
            self.test(margin >= 0., msg);
        } else {
            println!("INFO {msg}");
        }
    }
    pub fn center(&mut self, ctx: &Context, sol: &Solution) {
        let sk = &ctx.sk;
        let w = sol.pose.world(sk);
        let st = stance(sk, &w, 0.);
        let at = |n: &str| head(sk, &w, n);
        self.test(
            sol.miss < 0.01
                && (-0.016..=0.005).contains(&sol.cheek)
                && sol.hands[0].max(sol.hands[1]) < 0.005,
            format!(
                "aim_c: butt {:0.2} cm, cheek {:0.2} cm, hands {:0.3?}",
                100. * sol.miss,
                100. * sol.cheek,
                sol.hands
            ),
        );
        self.test(
            sol.face[0].abs() <= 10.,
            format!("aim_c: face yaw {:0.2} deg", sol.face[0]),
        );
        let top = ctx.skin.shoulder(&w);
        if top.is_finite() {
            self.test(
                top >= 0.065,
                format!("aim_c: shoulder {:0.2} cm below eye", top * 100.),
            );
        } else {
            println!("UNSURE aim_c: no bound body for shoulder gate");
        }
        self.test(
            (20. ..=35.).contains(&st.shoulders),
            format!("aim_c: shoulder line {:0.2} deg", st.shoulders),
        );
        let [front, rear] = SIDES.map(|(s, sign)| {
            let d = at(&format!("toes_{s}")) - at(&format!("foot_{s}"));
            sign * wrap(d.x.atan2(d.z).to_degrees())
        });
        let apart = at("foot_l") - at("foot_r");
        self.test(
            front.abs() <= 15.
                && (35. ..=55.).contains(&rear)
                && (0.20..=0.40).contains(&apart.z)
                && (0.25..=0.40).contains(&apart.x),
            format!(
                "aim_c: foot yaw {front:0.1}/{rear:0.1}, stagger {:0.3} m, width {:0.3} m",
                apart.z, apart.x
            ),
        );
        let knees = SIDES.map(|(s, _)| {
            let [a, b, c] = ["thigh", "shin", "foot"].map(|n| at(&format!("{n}_{s}")));
            (b - a).angle_between(c - b).to_degrees()
        });
        self.test(
            knees.iter().all(|x| (5. ..=30.).contains(x)),
            format!("aim_c: knees {knees:0.2?} deg"),
        );
        let e = at("forearm_r") - at("upper_arm_r");
        let out = -(w["chest"].r.inverse() * e).x;
        self.test(
            (0.03..=0.20).contains(&-e.y) && out >= 0.02,
            format!(
                "aim_c: elbow {:0.2} cm below shoulder, {:0.2} cm out",
                -100. * e.y,
                100. * out
            ),
        );
        self.clear("aim_c", ctx, &w);
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    pub fn carry(&mut self, ctx: &Context, p: &Layer, hands: [f64; 4], crouch: bool) {
        let sk = &ctx.sk;
        let w = p.world(sk);
        let frame = ctx.rifle.frame(&w);
        let muzzle = down(frame.r);
        let name = if crouch { "carry_crouch" } else { "carry" };
        let [a, b, c] = ["upper_arm_l", "forearm_l", "hand_l"].map(|n| head(sk, &w, n));
        let bend = (b - a).angle_between(c - b).to_degrees();
        self.test(
            (30. ..=if crouch { 45. } else { 50. }).contains(&muzzle)
                && hands[0].max(hands[1]) < 0.005
                && bend >= 20.,
            format!("{name}: muzzle down {muzzle:0.1}, wrists {hands:0.3?}, elbow {bend:0.1}"),
        );
        if !crouch {
            let butt = frame.point(BUTT);
            let ahead = (w["chest"].r.inverse() * (butt - w["clavicle_r"].point(POCKET))).z;
            self.test(
                (0.95..=1.42).contains(&butt.y)
                    && butt.x < -0.05
                    && (ahead - ctx.ahead() - 0.004).abs() < 0.01
                    && (15. ..=80.).contains(&yaw(frame.r)),
                format!(
                    "carry: butt {butt:0.3}, ahead {ahead:0.3}, yaw {:0.2}",
                    yaw(frame.r)
                ),
            );
            self.test(
                (0. ..=12.).contains(&down(w["chest"].r)) && down(w["head"].r).abs() <= 5.,
                format!(
                    "carry: chest lean {:0.2}, head pitch {:0.2}",
                    down(w["chest"].r),
                    down(w["head"].r)
                ),
            );
            self.twist(name, twists(sk, &w));
        }
        self.clear(name, ctx, &w);
        self.range(name, sk, &w);
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    pub fn row(&mut self, ctx: &Context, center: &World, name: &str, w: &World, y: f64, p: f64) {
        let sk = &ctx.sk;
        let f = ctx.rifle.frame(w);
        let dir = f.r * Vec3::Z;
        let err = dir.angle_between(direction(y, p)).to_degrees();
        let eye = f.inverse().point(w["head"].point(EYE));
        let dist = eye.x.hypot(eye.y - ctx.cfg["SIGHT_Y"]);
        let q = f.inverse().point(w["clavicle_r"].point(ctx.pocket()));
        let miss = q.distance(Vec3::new(0., q.y.clamp(-0.066, 0.065), BUTT.z));
        self.test(
            err < 1. && dist < 0.01 && miss <= 0.008,
            format!(
                "{name}: bore {err:0.2} deg, eye {:0.2} cm, butt pad {:0.2} cm",
                dist * 100.,
                miss * 100.
            ),
        );
        let fold = fold(w);
        let st = stance(sk, w, y);
        let lean = if p < 0. {
            st.lean <= 35.
        } else if p > 0. {
            st.lean >= -10.
        } else {
            st.lean <= 10.
        };
        self.test(
            lean && st.lateral.abs() <= 3.
                && st.roll.abs() <= 10.
                && fold <= if p < 0. { 12. } else { 35. }
                && (p <= 0. || fold >= -10.05),
            format!("{name}: fold {fold:0.2}, {st:0.2?}"),
        );
        let feet = ["toes_l", "toes_r"]
            .map(|n| head(sk, w, n).distance(head(sk, center, n)))
            .into_iter()
            .fold(0., f64::max);
        let pivot = ["foot_l", "foot_r"]
            .map(|n| yaw(w[n].r) - yaw(center[n].r))
            .iter()
            .sum::<f64>()
            * 0.5;
        let hips = yaw(w["pelvis"].r) - yaw(center["pelvis"].r) - pivot;
        self.test(
            feet < 0.005 && hips.abs() <= 34.05 && pivot.abs() <= 8.05,
            format!(
                "{name}: ball drift {:0.2} mm, hips {hips:0.1}, pivot {pivot:0.1}",
                feet * 1000.
            ),
        );
        self.twist(name, twists(sk, w));
        self.range(name, sk, w);
    }
    pub fn motion(&mut self, ctx: &Context, name: &str, frames: &Frames) {
        let sk = &ctx.sk;
        let mut bad = 0;
        let mut worst = Vec3::ZERO;
        let mut max_tw = Vec3::ZERO;
        let mut margin = f64::INFINITY;
        for (_, p) in frames {
            let w = p.world(sk);
            let st = stance(sk, &w, 0.);
            max_tw = max_tw.max(Vec3::from_array(twists(sk, &w)).abs());
            worst = worst.max(Vec3::new(st.lateral.abs(), st.roll.abs(), st.lean));
            if !rom(sk, &w) {
                bad += 1;
            }
            if name == "reload" && ctx.wear == "carrier" {
                for s in ["l", "r"] {
                    margin = margin.min(clearance(sk, &w, &ctx.kit, s, true).0);
                }
            }
        }
        self.twist(name, max_tw.to_array());
        self.test(worst.cmple(Vec3::new(3.,10.,10.)).all()&&bad==0&&margin>=0.,format!("{name}: worst lateral bend, roll and lean {worst:0.2}, {bad} frames past limits, clearance {margin:0.4} m"));
    }
    pub fn finish(self) -> Result {
        let n = self.failures.len();
        println!(
            "SUMMARY {}: {n} gate(s) failed",
            if n == 0 { "PASS" } else { "FAIL" }
        );
        if n > 0 {
            return Err(self.failures.join("\n").into());
        }
        Ok(())
    }
}
