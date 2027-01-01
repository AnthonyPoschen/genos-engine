//! Hand actions follow the mechanism's own socket travel. Targets are
//! interpolated in weapon or chest space before solving the arm chains.
use crate::{
    body::{
        clip_from, fix_gimbal, lerp, look, neck, reload_workspace, times, Layer, Reload, Weapon,
        PISTOL_SUPPORT, POLE_L, POLE_R, POUCH, SUPPORT,
    },
    key,
    place::{named, v},
    read,
    rig::{angles, rot, round4, rounded, rx, rz, smooth, Clip, Frame, Rig, Set},
    write, Result, SKEL,
};
use genos_character::{Mat3, Quat, Vec3};
use serde_json::{json, Value};
#[derive(clap::Args)]
pub struct Options {
    /// Update the installed action clips in place.
    #[arg(long)]
    write: bool,
    /// Destination folder without --write.
    #[arg(long, default_value = "genos-debug/soldier/a3/actions")]
    out: String,
    /// Outermost clothing layer.
    #[arg(long,default_value="all",value_parser=["body","coat","carrier","all"])]
    wear: String,
    /// Rifle socket document.
    #[arg(long, default_value = "assets/meshes/m4_rifle.json")]
    rifle: String,
    /// Pistol socket document.
    #[arg(long, default_value = "assets/meshes/pistol.json")]
    pistol: String,
    /// Rifle mechanism.
    #[arg(long, default_value = "assets/weapons/m4_rifle.weapon")]
    rifle_weapon: String,
    /// Pistol mechanism.
    #[arg(long, default_value = "assets/weapons/pistol.weapon")]
    pistol_weapon: String,
    /// AK socket document.
    #[arg(long, default_value = "assets/meshes/ak_rifle.json")]
    ak: String,
    /// AK mechanism.
    #[arg(long, default_value = "assets/weapons/ak_rifle.weapon")]
    ak_weapon: String,
    /// Shared skeleton.
    #[arg(long,default_value=SKEL)]
    skeleton: String,
    /// Compare the rebuilt reload against the installed combat clip.
    #[arg(long)]
    check: bool,
}
fn r4(x: f64) -> f64 {
    rounded(x, 1e4)
}
fn q6(mut q: Quat) -> [f64; 4] {
    // Use the sign of the dominant component, as in matrix-to-quaternion conversion.
    let a = q.to_array();
    let i = (0..4)
        .max_by(|&i, &j| a[i].abs().total_cmp(&a[j].abs()))
        .unwrap_or_default();
    if a[i] < 0. {
        q = -q;
    }
    q.to_array().map(|x| rounded(x, 1e6))
}
fn hand_turn(sk: &Rig, s: &str, fingers: Vec3, palm: Vec3) -> Quat {
    let n = format!("hand_{s}");
    let f0 = (sk.bones[&n].tail - sk.head(&n)).normalize();
    let line = sk.head(&format!("index_1_{s}")) - sk.head(&format!("pinky_1_{s}"));
    let side = (line - f0 * f0.dot(line)).normalize();
    let sign = if s == "l" { 1. } else { -1. };
    let f1 = fingers.normalize();
    let p = (palm - f1 * f1.dot(palm)).normalize();
    Quat::from_mat3(
        &(Mat3::from_cols(f1, sign * p.cross(f1), p)
            * Mat3::from_cols(f0, side, sign * f0.cross(side)).transpose()),
    )
}
struct Mech {
    data: Value,
    doc: Value,
}
#[derive(Clone, Copy)]
struct Grip {
    socket: Frame,
    wrist: Vec3,
    hand: Quat,
    axis: Vec3,
    pivot: Vec3,
    slide: bool,
    travel: f64,
}
impl Mech {
    fn load(weapon: &str, doc: &str) -> Result<Self> {
        Ok(Self {
            data: read(weapon)?,
            doc: read(doc)?,
        })
    }
    fn grip(&self, name: &str, wrist: Vec3, hand: Quat) -> Result<Grip> {
        let s = named(
            &self.doc["sockets"],
            self.data["hands"]["grips"][name]
                .as_str()
                .ok_or("missing grip")?,
        )?;
        let socket = Frame {
            t: v(&s["position"])?,
            r: rot(s.get("rotation").map(v).transpose()?.unwrap_or_default()),
        };
        let mut g = Grip {
            socket,
            wrist,
            hand,
            axis: Vec3::X,
            pivot: Vec3::ZERO,
            slide: true,
            travel: 0.,
        };
        if let Some(role) = self.data["roles"]
            .as_array()
            .ok_or("missing roles")?
            .iter()
            .find(|r| r.get("bone").unwrap_or(&r["role"]) == &s["bone"])
        {
            let [a, b]: [f64; 2] = serde_json::from_value(role["travel"].clone())?;
            let rest = role["rest"].as_f64().unwrap_or(a);
            g.travel = if (rest - a).abs() <= (rest - b).abs() {
                b - rest
            } else {
                a - rest
            };
            g.axis = v(&role["axis"])?.normalize();
            g.slide = role["motion"] == "slide";
            g.pivot = role.get("pivot").map(v).transpose()?.unwrap_or_default();
        }
        Ok(g)
    }
}
impl Grip {
    fn at(self, x: f64) -> Vec3 {
        let p = self.socket.point(self.wrist);
        if self.slide {
            p + self.axis * self.travel * x
        } else {
            self.pivot
                + Quat::from_axis_angle(self.axis, (self.travel * x).to_radians())
                    * (p - self.pivot)
        }
    }
    fn offset(self, t: Vec3) -> Vec3 {
        self.socket.point(self.wrist + t)
    }
    fn reach(self, name: &str, t: [f64; 4]) -> Value {
        let [start, on, off, end] = t.map(r4);
        json!({"grip":name,"start":start,"on":on,"off":off,"end":end,"wrist":round4(self.wrist),"hand":q6(self.socket.r.inverse()*self.hand)})
    }
}
#[derive(Clone, Copy)]
enum Goal {
    Fixed(Vec3),
    Chest,
    Travel(Grip, f64, f64, bool),
    Right,
}
#[derive(Clone, Copy)]
struct Row {
    t: f64,
    share: f64,
    goal: Goal,
    turn: Quat,
    pole: Vec3,
}
impl Row {
    fn new(t: f64, goal: Goal, turn: Quat, pole: Vec3) -> Self {
        Self {
            t,
            share: 1.,
            goal,
            turn,
            pole,
        }
    }
    fn share(self, share: f64) -> Self {
        Self { share, ..self }
    }
    fn at(self, t: f64, f: Frame, chest: Frame, hand: Frame) -> Frame {
        let target = match self.goal {
            Goal::Fixed(v) => f.point(v),
            Goal::Chest => chest.point(POUCH),
            Goal::Right => return hand,
            Goal::Travel(grip, start, end, reverse) => {
                let x = smooth((t - start) / (end - start));
                f.point(grip.at(if reverse { 1. - x } else { x }))
            }
        };
        Frame {
            t: target,
            r: f.r * self.turn,
        }
    }
}
struct Solver<'a> {
    sk: &'a Rig,
    aim: &'a Layer,
    gun: &'a Weapon,
    pole: [Vec3; 2],
    start: Frame,
    chest: Frame,
    pelvis: Quat,
}
impl<'a> Solver<'a> {
    fn new(sk: &'a Rig, aim: &'a Layer, gun: &'a Weapon, pistol: bool) -> Self {
        let w = aim.world(sk);
        Self {
            sk,
            aim,
            gun,
            pole: if pistol {
                [Vec3::new(0.6, -1., 0.), Vec3::new(-0.6, -1., 0.)]
            } else {
                [POLE_L, POLE_R]
            },
            start: gun.frame(&w),
            chest: w["chest"],
            pelvis: w["pelvis"].r,
        }
    }
    fn workspace(&self, x: f64, z: f64, offset: Vec3) -> Frame {
        Frame {
            r: self.start.r * rx(x) * rz(z),
            t: self.start.t + self.chest.r * offset,
        }
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    fn build(
        &self,
        name: &str,
        plan: &[Row],
        mut action: Value,
        ws: Frame,
        via: Option<[Vec3; 2]>,
    ) -> (Clip, f64) {
        let sk = self.sk;
        let end = r4(plan[plan.len() - 1].t);
        let mut frames = vec![];
        let mut miss = 0_f64;
        let mut offsets = vec![];
        let mut twist_l = None;
        let mut twist_r = None;
        let right = name == "charge_handle_r";
        let mag = name.starts_with("mag_change");
        let mut carry = None;
        let mut stowed = false;
        for t in times(end, 120) {
            let i = plan.partition_point(|r| r.t <= t + 1e-9).saturating_sub(1);
            let a = plan[i];
            let b = plan[(i + 1).min(plan.len() - 1)];
            let s = if b.t > a.t {
                smooth((t - a.t) / (b.t - a.t))
            } else {
                0.
            };
            let share = a.share + (b.share - a.share) * s;
            let target = lerp(self.start, ws, share);
            let mut p = self.aim.clone();
            if !right {
                let w = p.world(sk);
                p.set(
                    "head",
                    w["neck"].r.inverse() * w["head"].r.slerp(look(Vec3::Z, Vec3::Y, 0.), share),
                );
            }
            let hold = self.gun.hold(sk, &p, target.r, target.t, Vec3::ZERO);
            if !right {
                miss = miss.max(p.arm(sk, "r", hold, self.pole[1], None, false).0);
            }
            let f = if right {
                target
            } else {
                self.gun.frame(&p.world(sk))
            };
            let start = a.at(t, f, self.chest, hold);
            let finish = b.at(t, f, self.chest, hold);
            let mut wrist = lerp(start, finish, s);
            let pole = a.pole.lerp(b.pole, s);
            if let Some(control) = via {
                if i == 0 || i == 3 {
                    let mid = f.point(control[usize::from(i != 0)]);
                    wrist.t = start.t.lerp(mid, s).lerp(mid.lerp(finish.t, s), s);
                }
            }
            if right {
                miss = miss.max(
                    p.arm(sk, "r", wrist, self.pole[1], Some(&mut twist_r), true)
                        .0,
                );
                let support = Frame {
                    t: f.point(self.gun.sockets["foregrip_l"]),
                    r: f.r * rot(SUPPORT),
                };
                miss = miss.max(
                    p.arm(sk, "l", support, self.pole[0], Some(&mut twist_l), true)
                        .0,
                );
                let wb = f.r * self.gun.rs.inverse();
                let tw = f.t - wb * (self.gun.pos - self.gun.rs * self.gun.grip);
                let hand = p.world(sk)["hand_r"];
                let local = hand.r.inverse() * wb;
                let h = sk.head("weapon");
                offsets.push(hand.r.inverse() * (tw - hand.t) - (h - local * h));
                p.set("weapon", local);
            } else {
                miss = miss.max(p.arm(sk, "l", wrist, pole, Some(&mut twist_l), true).0);
                if mag && !stowed && t >= 0.5 - 1e-9 && (carry.is_none() || t >= 1.34 - 1e-9) {
                    let w = p.world(sk);
                    let bone = |n: &str| Frame {
                        r: w[n].r,
                        t: w[n].point(sk.head(n)),
                    };
                    let hand = bone("hand_l");
                    let relative =
                        carry.get_or_insert_with(|| hand.inverse().then(self.gun.frame(&w)));
                    if t >= 1.34 - 1e-9 {
                        let stow = bone("chest").inverse().then(hand.then(*relative));
                        action["stow"] = json!({"bone":"chest","trans":stow.t.map(|x|rounded(x,1e5)),"rot":q6(stow.r)});
                        stowed = true;
                    }
                }
            }
            frames.push((t, p));
        }
        fix_gimbal(sk, &mut frames);
        let mut c = clip_from(name, &frames, end, Some(self.pelvis));
        if right {
            if let Some(tr) = c.tracks.iter_mut().find(|tr| tr.bone == "weapon") {
                for (k, o) in tr.keys.iter_mut().zip(offsets) {
                    k.offset = Some(o.map(|x| rounded(x, 1e5)));
                }
            }
        }
        c.extra.insert("action".into(), action);
        (c, miss)
    }
    fn charge(&self, m: &Mech) -> Result<(Clip, f64)> {
        let turn = hand_turn(
            self.sk,
            "r",
            Vec3::new(0., -0.35, 1.),
            Vec3::new(1., -0.25, 0.),
        );
        let mut handle = m.grip("handle", Vec3::ZERO, turn)?;
        handle.wrist = handle.socket.r.inverse() * Vec3::new(-0.025, -0.01, -0.085);
        let pull = Goal::Travel(handle, 0.62, 0.86, false);
        let row = |t, goal| Row::new(t, goal, turn, POLE_R);
        let plan = [
            row(0., Goal::Right).share(0.),
            row(0.14, Goal::Right).share(0.15),
            row(
                0.46,
                Goal::Fixed(handle.at(0.) + Vec3::new(-0.06, 0.05, -0.03)),
            ),
            row(0.62, pull),
            row(0.86, pull),
            row(0.94, pull),
            row(
                1.08,
                Goal::Fixed(handle.at(1.) + Vec3::new(-0.05, 0.02, 0.)),
            ),
            row(1.52, Goal::Right).share(0.1),
            row(1.70, Goal::Right).share(0.),
        ];
        let action = json!({"markers":{"grab":0.62,"pull":0.86,"release":0.94},"reach_right":[handle.reach("handle",[0.46,0.62,0.94,1.08])]});
        Ok(self.build(
            "charge_handle_r",
            &plan,
            action,
            self.start.then(Frame {
                r: rot(Vec3::new(-6., 0., -18.)),
                t: Vec3::new(0., -0.03, -0.02),
            }),
            None,
        ))
    }
    #[expect(
        clippy::too_many_lines,
        reason = "Keep the ordered stages of this action sequence together"
    )]
    fn clips(&self, m: &Mech, pistol: bool, wear: &str) -> Result<Vec<(Clip, f64)>> {
        let mut clips = vec![];
        let support = rot(if pistol { PISTOL_SUPPORT } else { SUPPORT });
        let pole = self.pole[0];
        let fg = Goal::Fixed(self.gun.sockets["foregrip_l"]);
        let rest = |t| Row::new(t, fg, support, pole).share(0.);
        let grip = |name, rifle, pistol_pos, fingers, palm| {
            m.grip(
                name,
                if pistol { pistol_pos } else { rifle },
                hand_turn(self.sk, "l", fingers, palm),
            )
        };
        let handle = grip(
            "handle",
            Vec3::new(0.08, 0.04, 0.01),
            Vec3::new(0.055, 0.045, -0.03),
            if pistol {
                Vec3::new(-1., -0.45, -0.1)
            } else {
                Vec3::new(-1., -0.25, 0.)
            },
            if pistol {
                Vec3::new(0., -1., 0.1)
            } else {
                -Vec3::Y
            },
        )?;
        let release = grip(
            "release",
            Vec3::new(0.03, -0.03, -0.04),
            Vec3::new(0.03, -0.03, -0.04),
            Vec3::new(0., 0.5, 0.86),
            -Vec3::X,
        )?;
        let mag = grip(
            "magazine",
            Vec3::new(0.07, -0.08, 0.04),
            Vec3::new(0.035, -0.12, -0.02),
            Vec3::new(-1., -0.2, 0.),
            -Vec3::Z,
        )?;
        let (g, pl, rl, end): (f64, f64, f64, f64) = if pistol {
            (0.86, 1.06, 1.16, 2.25)
        } else {
            (0.5, 0.7, 0.78, 1.45)
        };
        let rack_ws = if pistol {
            self.workspace(-10., -25., Vec3::new(0., -0.10, -0.24))
        } else {
            self.workspace(15., -10., Vec3::new(0.03, -0.10, 0.10))
        };
        let hp = if pistol {
            Vec3::new(1., -0.45, 0.1)
        } else {
            pole
        };
        let pull = |t| Row::new(t, Goal::Travel(handle, g, pl, false), handle.hand, hp);
        let mut plan = vec![rest(0.)];
        if !pistol {
            plan.push(Row::new(
                0.4,
                Goal::Fixed(handle.offset(Vec3::new(0.03, 0.04, 0.))),
                handle.hand,
                hp,
            ));
        }
        plan.extend([pull(g), pull(pl), pull(rl), rest(end)]);
        let via = pistol.then(|| {
            [
                handle.offset(Vec3::new(0.08, 0.03, -0.02)),
                handle.offset(Vec3::new(0.09, 0.06, -0.04)),
            ]
        });
        let action = json!({"markers":{"grab":g,"pull":pl,"release":rl},"reach":[handle.reach("handle",[0.10,g,rl,rl+0.45*(end/1.45).sqrt()])]});
        clips.push(self.build(
            if pistol { "rack_slide" } else { "rack_handle" },
            &plan,
            action,
            rack_ws,
            via,
        ));
        let k = if pistol { 1.3 } else { 1. };
        let g = 0.52 * k;
        let pl = g + 0.08;
        let rl = g + 0.14;
        let rel = |t, point| Row::new(t, Goal::Fixed(point), release.hand, pole);
        let approach = release.offset(Vec3::new(0.03, -0.02, -0.02));
        let plan = [
            rest(0.),
            rel(0.38 * k, approach),
            rel(g, release.at(0.)),
            rel(pl, release.at(1.)),
            rel(rl, release.at(1.)),
            rest(rl + 0.46 * k),
        ];
        let action = json!({"markers":{"grab":r4(g),"pull":r4(pl),"release":r4(rl)},"reach":[release.reach("release",[0.05,g,rl,rl+0.3])]});
        let ws = if pistol {
            self.workspace(-5., -15., Vec3::new(0., -0.05, -0.12))
        } else {
            self.workspace(8., -10., Vec3::new(0., -0.04, 0.04))
        };
        clips.push(self.build(
            if pistol {
                "slide_release"
            } else {
                "bolt_catch_press"
            },
            &plan,
            action,
            ws,
            None,
        ));
        let g = 0.5;
        let pl = g + m.data["durations"]["mag_out"]
            .as_f64()
            .ok_or("missing mag_out")?;
        let seat = 1.93;
        let duration = m.data["durations"]["mag_in"]
            .as_f64()
            .ok_or("missing mag_in")?;
        let held = seat + duration;
        let down = Goal::Travel(mag, g, pl, false);
        let up = Goal::Travel(mag, seat, seat + 0.85 * duration, true);
        let row = |t, goal| Row::new(t, goal, mag.hand, pole);
        let workspace = if pistol {
            rack_ws
        } else {
            let mut ws = reload_workspace(wear);
            ws.t.z -= match wear {
                "coat" => 0.03,
                "carrier" => 0.05,
                _ => 0.,
            };
            self.chest.then(ws)
        };
        for empty in [false, true] {
            let mut plan = vec![
                rest(0.),
                row(0.38, Goal::Fixed(mag.offset(Vec3::new(0.02, -0.03, 0.)))),
                row(g, down),
                row(pl, down),
                row(1.30, Goal::Chest),
                row(1.38, Goal::Chest),
                row(1.83, up),
                row(seat, up),
                row(held, up),
            ];
            let mut markers = json!({"grab":g,"pull":r4(pl),"seat":seat,"stow":1.34});
            let mut reaches = vec![
                mag.reach("magazine", [0.1, g, g, g + 0.25]),
                mag.reach("magazine", [1.55, 1.83, held, held + 0.25]),
            ];
            let end = if empty {
                let press = held + 0.55;
                plan.extend([
                    rel(held + 0.30, approach),
                    rel(press - 0.08, release.at(0.)),
                    rel(press, release.at(1.)),
                    rel(press + 0.06, release.at(1.)),
                ]);
                markers["press"] = json!(r4(press));
                markers["release"] = json!(r4(press + 0.06));
                markers["drop"] = json!(r4(pl + 0.08));
                reaches[1]["end"] = json!(r4(press - 0.08));
                reaches.push(
                    release.reach("release", [held, press - 0.08, press + 0.06, press + 0.40]),
                );
                press + 0.75
            } else {
                markers["release"] = json!(r4(held));
                held + 0.45
            };
            plan.push(rest(end));
            let action =
                json!({"markers":markers,"reach":reaches,"carry":{"from":"grab","to":r4(held)}});
            clips.push(self.build(
                if empty {
                    "mag_change_empty"
                } else {
                    "mag_change_tactical"
                },
                &plan,
                action,
                workspace,
                None,
            ));
        }
        Ok(clips)
    }
}

fn merge(sk: &Rig, folder: &str, name: &str, clips: &[Clip]) -> Result {
    let file = format!("humanoid_{name}.clips");
    let path = format!("assets/anims/{file}");
    let mut doc = if std::path::Path::new(&path).exists() {
        read::<Value>(&path)?
    } else {
        json!({"format":"genos-clip-set","version":1,"key":key(&path)?,"skeleton":{"path":SKEL,"key":sk.key},"clips":[]})
    };
    let old = doc["clips"].as_array_mut().ok_or("missing clips")?;
    old.retain(|c| !clips.iter().any(|x| x.name == c["name"]));
    old.extend(clips.iter().map(|c| json!(c)));
    write(format!("{folder}/{file}"), &doc)
}
fn report(wear: &str, clips: Vec<(Clip, f64)>, fails: &mut usize) -> Vec<Clip> {
    clips
        .into_iter()
        .map(|(c, miss)| {
            let ok = miss < 0.01;
            *fails += usize::from(!ok);
            println!(
                "{} {wear} {}: {:0.2} s, hands on their targets within {:0.2} cm; markers {}",
                if ok { "PASS" } else { "FAIL" },
                c.name,
                c.duration,
                miss * 100.,
                c.extra["action"]["markers"]
            );
            c
        })
        .collect()
}
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(&args.skeleton)?;
    let mut rifle = Weapon::load(&args.rifle)?;
    rifle.fit_foregrip(&args.rifle)?;
    let get = |set: &str| -> Result<Layer> {
        let doc: Set = read(format!("assets/anims/humanoid_{set}.clips"))?;
        Ok(Layer::aim(&sk, doc.get("aim_idle")?))
    };
    if args.check {
        let mut idle = read::<Set>("assets/anims/humanoid_locomotion.clips")?
            .get("aim_idle")?
            .clone();
        let raw = idle.pose(0.);
        sk.convert(&mut idle, false);
        let mut aim = Layer::aim(&sk, &idle);
        if raw.r.contains_key("neck_1") {
            use genos_character::joint_limits::{axes_of, decompose};
            let axes = axes_of(sk.bones["head"].tail - sk.head("neck_1"));
            let whole = angles(decompose(aim.get("neck") * aim.get("head"), axes));
            let first = angles(decompose(raw.local("neck_1"), sk.bones["neck_1"].axes()));
            let rule = &sk.shares["head_turn"];
            let bend = first - whole * Vec3::new(rule.flex[0], rule.side[0], rule.twist[0]);
            aim.set("neck_curve", rot(Vec3::new(bend.x, 0., bend.y)));
            let (n, h) = neck(
                &sk,
                angles(decompose(
                    aim.get("neck") * aim.get("head"),
                    axes_of(sk.head("head") - sk.head("neck")),
                )),
            );
            aim.set("neck", n);
            aim.set("head", h);
        }
        let mut recipe = Reload::rifle(&rifle, "body");
        recipe.hz = 360;
        recipe.pole[1] = crate::upper::aim_pole();
        let (mut mine, _, _, _) = recipe.solve(&sk, &aim, &rifle);
        let combat: Set = read("assets/anims/humanoid_combat.clips")?;
        let stored = combat.get("reload")?;
        if stored.track("spine_1").is_some() {
            sk.convert(&mut mine, true);
        }
        let worst = reload_error(&mine, stored)?;
        println!("{} check: the reload rebuilt from aim_idle is within {worst:0.2} deg of the stored clip",if worst<1.{"PASS"}else{"FAIL"});
        if worst >= 1. {
            return Err("reload differs from stored clip".into());
        }
        return Ok(());
    }
    let pistol = Weapon::load(&args.pistol)?;
    let ak = Weapon::load(&args.ak)?;
    let rm = Mech::load(&args.rifle_weapon, &args.rifle)?;
    let pm = Mech::load(&args.pistol_weapon, &args.pistol)?;
    let am = Mech::load(&args.ak_weapon, &args.ak)?;
    let folder = if args.write {
        "assets/anims"
    } else {
        &args.out
    };
    let mut fails = 0;
    for wear in ["body", "coat", "carrier"] {
        if args.wear != "all" && args.wear != wear {
            continue;
        }
        let aim = get(if wear == "body" { "locomotion" } else { wear })?;
        let mut made = Solver::new(&sk, &aim, &rifle, false).clips(&rm, false, wear)?;
        made.push(Solver::new(&sk, &aim, &ak, false).charge(&am)?);
        let mut clips = report(wear, made, &mut fails);
        if wear == "body" {
            let paim = get("pistol")?;
            let pc = report(
                "pistol",
                Solver::new(&sk, &paim, &pistol, true).clips(&pm, true, wear)?,
                &mut fails,
            );
            clips.extend(pc[..2].iter().cloned());
            merge(&sk, folder, "combat", &clips)?;
            merge(&sk, folder, "pistol", &pc)?;
        } else {
            merge(&sk, folder, wear, &clips)?;
        }
    }
    println!(
        "SUMMARY {}: {fails} clip(s) missed their targets",
        if fails == 0 { "PASS" } else { "FAIL" }
    );
    if fails > 0 {
        return Err("hand placement failed".into());
    }
    Ok(())
}
fn reload_error(mine: &Clip, stored: &Clip) -> Result<f64> {
    if (mine.duration - stored.duration).abs() > 1e-4 {
        return Err("reload duration changed".into());
    }
    let mut worst = 0_f64;
    for a in &mine.tracks {
        let mut per = 0_f64;
        let b = stored
            .track(&a.bone)
            .ok_or_else(|| format!("missing reload track {}", a.bone))?;
        if b.keys.is_empty() {
            return Err(format!("empty reload track {}", b.bone).into());
        }
        for k in &a.keys {
            let error = rot(k.rotation)
                .angle_between(rot(b.at(k.time).rotation))
                .to_degrees();
            worst = worst.max(error);
            per = per.max(error);
        }
        if per > 0.01 {
            println!("{} {:.3}", a.bone, per);
        }
    }
    Ok(worst)
}

#[test]
fn reload_matches_bones_and_times_and_catches_changed_rotation() -> Result {
    use crate::rig::{Key, Track};
    let track = |name: &str, step: u32| Track {
        bone: name.into(),
        keys: (0..=step)
            .map(|k| {
                let time = f64::from(k) / f64::from(step);
                Key {
                    time,
                    rotation: if name == "hand_l" {
                        Vec3::Y * 30. * time
                    } else {
                        Vec3::X * 10. * time
                    },
                    offset: None,
                }
            })
            .collect(),
    };
    let mine = Clip {
        duration: 1.,
        tracks: vec![track("hand_l", 6), track("hand_r", 6)],
        ..Clip::default()
    };
    let mut stored = Clip {
        duration: 1.,
        tracks: vec![track("hand_r", 3), track("hand_l", 3)],
        ..Clip::default()
    };
    assert!(reload_error(&mine, &stored)? < 1e-5);
    stored.tracks[0].keys[2].rotation.x += 12.;
    assert!((reload_error(&mine, &stored)? - 12.).abs() < 1e-5);
    stored.tracks.remove(0);
    assert!(reload_error(&mine, &stored).is_err());
    Ok(())
}
