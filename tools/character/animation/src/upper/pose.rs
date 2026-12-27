use super::{
    clip_from, direction, euler, fit, fix_gimbal, head, look, neck, place, rot, round4, rounded,
    rx, ry, smooth, times, unwrap_track, Clip, Context, Frame, Frames, Key, Layer, Quat, Result,
    Rig, Track, Vec3, Weapon, BUTT, EYE, PISTOL_SUPPORT, SUPPORT, UPPER,
};
pub const PISTOL_SIGHT: Vec3 = Vec3::new(0., 0.026, -0.062);
pub const PISTOL_POLES: [Vec3; 2] = [Vec3::new(0.6, -1., 0.), Vec3::new(-0.6, -1., 0.)];
pub const POCKET: Vec3 = Vec3::new(-0.15, 1.40, 0.14);
pub fn down(q: Quat) -> f64 {
    (-(q * Vec3::Z).y).clamp(-1., 1.).asin().to_degrees()
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
pub fn mix(a: &Clip, b: &Clip, s: f64) -> Clip {
    let mut out = a.clone();
    out.duration = 0.;
    let p = b.pose(0.);
    for tr in &mut out.tracks {
        let mut e = tr.at(0.).rotation;
        if p.r.contains_key(&tr.bone) {
            e = euler(rot(e).slerp(p.local(&tr.bone), s));
        }
        tr.keys = vec![Key {
            rotation: round4(e),
            ..Key::default()
        }];
    }
    out
}
pub fn indexed(sk: &Rig, p: &Layer, gun: &Weapon, mut clip: Clip) -> Clip {
    let mut loc = p.full();
    let fingers = clip.pose(0.);
    let names = ["index_1_r", "index_2_r", "index_3_r"];
    for b in names {
        if let Some(v) = fingers.r.get(b) {
            loc.r.insert(b.into(), *v);
        }
    }
    let w = sk.pose(&loc);
    let target = gun.frame(&w).r * rx(-22.) * Vec3::Z;
    let mut parent = w["hand_r"].r;
    let mut old = parent;
    for (i, n) in names.into_iter().enumerate() {
        let j = i.min(1);
        let seg = (sk.head(names[j + 1]) - sk.head(names[j])).normalize();
        let r = parent * old.inverse() * w[n].r;
        let new = Quat::from_rotation_arc(r * seg, target) * r;
        let rotation = round4(euler(parent.inverse() * new));
        if let Some(t) = clip.tracks.iter_mut().find(|t| t.bone == n) {
            for k in &mut t.keys {
                k.rotation = rotation;
            }
        } else {
            clip.tracks.push(Track {
                bone: n.into(),
                keys: vec![Key {
                    rotation,
                    ..Key::default()
                }],
            });
        }
        old = w[n].r;
        parent = new;
    }
    clip
}
impl Context {
    pub fn ahead(&self) -> f64 {
        match self.wear.as_str() {
            "coat" => 0.055,
            "carrier" => 0.085,
            _ => 0.015,
        }
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    pub fn carry(&self, base: &Layer, crouch: bool) -> (Layer, [f64; 4], Quat) {
        let sk = &self.sk;
        let mut p = base.clone();
        let cfg = &self.cfg;
        let local = p.base.local("chest").slerp(Quat::IDENTITY, 0.7);
        let spine = p.base.local("pelvis") * p.base.local("spine").slerp(Quat::IDENTITY, 0.3);
        let lean = if crouch { down(spine * local) } else { 3. };
        let yaw = cfg["CARRY_CHEST"] + if crouch { 1.5 } else { 0. };
        p.chest = ry(yaw) * rx(lean);
        let key = local.slerp(spine.inverse() * p.chest, 1. / 0.7);
        if !crouch {
            p.set("spine", ry(cfg["CARRY_SPINE"]));
        }
        p.set("clavicle_r", rot(Vec3::new(0., 4., -3.)));
        p.set("clavicle_l", ry(cfg["CARRY_CLAV_L"]));
        let cap = cfg["NECK_TWIST_MAX"] - if crouch { 10. } else { 5. };
        let (n, h) = neck(
            sk,
            Vec3::new(
                -lean * if crouch { 0.5 } else { 1. },
                0.,
                (-yaw).clamp(-cap, cap),
            ),
        );
        p.set("neck", n);
        p.set("head", h);
        let w = p.world(sk);
        let (across, down, drop, ahead) = if crouch {
            (65., 34., 0.04, cfg["CROUCH_OFF_VEST"])
        } else {
            (
                cfg["CARRY_ACROSS"],
                cfg["CARRY_DOWN"],
                cfg["CARRY_BUTT_DROP"],
                cfg["CARRY_OFF_VEST"],
            )
        };
        let r = look(direction(across, -down), Vec3::Y, cfg["CARRY_CANT"]);
        let pocket = w["clavicle_r"].point(POCKET) - Vec3::Y * drop
            + w["chest"].r * Vec3::new(-cfg["CARRY_BUTT_OUT"], 0., self.ahead() + ahead);
        let poles = [Vec3::new(0.5, -1., -0.2), Vec3::new(-0.6, -1., -0.3)];
        let hands = place(
            sk,
            &mut p,
            &self.rifle,
            Frame {
                r,
                t: pocket - r * BUTT,
            },
            Frame {
                r: rot(SUPPORT),
                t: self.rifle.sockets["foregrip_l"],
            },
            poles,
        );
        if self.wear == "carrier" {
            self.clear_pole(&mut p, "r", poles[1], 0.003, false);
            self.clear_pole(&mut p, "l", poles[0], 0.016, false);
        }
        (p, hands, key)
    }
}
pub fn pistol(sk: &Rig, base: &Layer, gun: &Weapon, support: Quat, aim: bool) -> (Layer, [f64; 4]) {
    let mut p = base.clone();
    p.chest = rx(if aim { 10. } else { 5. });
    if aim {
        p.set("neck", rx(4.));
    }
    p.set("clavicle_r", ry(if aim { 10. } else { 4. }));
    p.set("clavicle_l", ry(if aim { -16. } else { -4. }));
    p.set("head", p.world(sk)["neck"].r.inverse());
    let w = p.world(sk);
    let grip = Frame {
        r: support,
        t: gun.sockets["foregrip_l"],
    };
    let (frame, poles) = if aim {
        let eye = w["head"].point(EYE);
        let shoulder = head(sk, &w, "upper_arm_r");
        let other = head(sk, &w, "upper_arm_l");
        let reach = sk.head("forearm_r").distance(sk.head("upper_arm_r"))
            + sk.head("hand_r").distance(sk.head("forearm_r"));
        let (mut lo, mut hi) = (0.2, 0.9);
        for _ in 0..40 {
            let mid = f64::midpoint(lo, hi);
            let origin = eye + Vec3::Z * mid - PISTOL_SIGHT;
            let h = gun.hold(sk, &p, Quat::IDENTITY, origin, Vec3::ZERO);
            if h.t.distance(shoulder) > 0.97 * reach
                || (origin + grip.t).distance(other) > 0.92 * reach
            {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        (
            Frame {
                r: Quat::IDENTITY,
                t: eye + Vec3::Z * lo - PISTOL_SIGHT,
            },
            PISTOL_POLES,
        )
    } else {
        let r = rx(15.);
        let t = w["chest"].point(Vec3::new(-0.02, 1.22, 0.30)) - r * gun.grip;
        (
            Frame { r, t },
            [Vec3::new(0.5, -1., -0.3), Vec3::new(-0.5, -1., -0.3)],
        )
    };
    let hands = place(sk, &mut p, gun, frame, grip, poles);
    (p, hands)
}
pub fn side_carry(sk: &Rig, base: &Layer, gun: &Weapon) -> (Layer, f64, f64) {
    let mut p = base.clone();
    let w = p.world(sk);
    let mut h = gun.hold(sk, &p, rx(68.), Vec3::ZERO, gun.grip);
    h.t = head(sk, &w, "upper_arm_r") + w["pelvis"].r * Vec3::new(-0.1, -0.46, 0.24);
    let (miss, bend) = p.arm(sk, "r", h, Vec3::new(-0.8, -0.5, -0.3), None, false);
    (p, miss, bend)
}
pub fn fit_pistol(sk: &Rig, aim: &Layer, carry: &Layer, gun: &Weapon, support: bool) -> Result {
    let start = rot(PISTOL_SUPPORT);
    let socket = crate::place::frame(crate::place::SOCKET)?;
    let residual = |x: &[f64]| {
        let q = rot(Vec3::from_slice(x));
        let mut gun = gun.clone();
        if !support {
            gun.rs = socket.r * q.inverse();
        }
        let hand = if support { start * q } else { start };
        let (_, a) = pistol(sk, aim, &gun, hand, true);
        let (_, b) = pistol(sk, carry, &gun, hand, false);
        let mut r = if support {
            vec![a[3] / 10., b[3] / 10.]
        } else {
            vec![a[2] / 10., b[2] / 10., a[3] / 30., b[3] / 30.]
        };
        r.extend(x.iter().map(|x| x / if support { 90. } else { 60. }));
        r
    };
    let x = fit(
        &[vec![0.; 3]],
        &[f64::NEG_INFINITY; 3],
        &[f64::INFINITY; 3],
        residual,
    );
    let v = Vec3::from_slice(&x);
    let angles = if support { euler(start * rot(v)) } else { v };
    println!(
        "pistol {} rotation {:0.2}",
        if support { "support" } else { "grip_r" },
        angles
    );
    Ok(())
}
pub fn fire(sk: &Rig, p: &Layer, pistol: bool) -> (Clip, Frames) {
    let (kick, back, duration) = if pistol {
        (5., 0.5, 0.22)
    } else {
        (3., 1., 0.25)
    };
    let frames = [0., 0.03, 0.06, 0.1, 0.15, 0.2, duration]
        .into_iter()
        .zip([0., 1., 0.75, 0.42, 0.16, 0.04, 0.])
        .map(|(t, a)| {
            let mut q = p.clone();
            q.chest = rot(Vec3::new(-kick * a, -back * a, 0.)) * p.chest;
            (t, q)
        })
        .collect();
    (
        clip_from("fire", &frames, duration, Some(p.world(sk)["pelvis"].r)),
        frames,
    )
}
pub fn relaxed(sk: &Rig, base: &Layer) -> Layer {
    let mut p = base.clone();
    for n in UPPER {
        if !matches!(n, "chest" | "weapon") {
            p.set(n, p.base.local(n));
        }
    }
    p.chest = p.world(sk)["spine"].r * p.base.local("chest").slerp(Quat::IDENTITY, 0.7);
    p
}
fn layered(name: &str, frames: &Frames, end: f64) -> Clip {
    let mut clip = clip_from(
        name,
        frames,
        end,
        frames[0]
            .1
            .turns
            .contains_key("spine")
            .then_some(Quat::IDENTITY),
    );
    clip.tracks.retain(|t| t.bone != "pelvis");
    clip
}
pub fn constant(name: &str, p: &Layer) -> Clip {
    layered(name, &vec![(0., p.clone()), (1., p.clone())], 1.)
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
pub fn regrip(sk: &Rig, a: &Layer, b: &Layer) -> Clip {
    let mut frames = times(0.45, 240)
        .map(|t| {
            let mut p = a.clone();
            let s = smooth(t / 0.45);
            p.chest = a.chest.slerp(b.chest, s);
            for k in a.turns.keys().chain(b.turns.keys()) {
                let x = if matches!(k.as_str(), "upper_arm_l" | "forearm_l" | "hand_l") {
                    smooth(t / 0.36)
                } else {
                    s
                };
                p.set(k, a.get(k).slerp(b.get(k), x));
            }
            (t, p)
        })
        .collect();
    fix_gimbal(sk, &mut frames);
    layered("regrip", &frames, 0.45)
}
pub fn stance_clip(sk: &Rig, src: &Clip, p: &Layer, name: &str, bend: bool) -> Clip {
    let mut c = src.renamed(name);
    c.tracks.retain(|tr| {
        !UPPER.contains(&tr.bone.as_str()) && !matches!(tr.bone.as_str(), "spine" | "neck_curve")
    });
    if bend {
        for tr in &mut c.tracks {
            if matches!(tr.bone.as_str(), "pelvis" | "thigh_l" | "thigh_r") {
                for k in &mut tr.keys {
                    let q = rot(k.rotation);
                    k.rotation = round4(euler(if tr.bone == "pelvis" {
                        q * rx(8.)
                    } else {
                        rx(-8.) * q
                    }));
                }
                unwrap_track(tr);
            }
        }
    }
    let spine = p.world(sk)["spine"].r;
    let mut tracks = clip_from(
        name,
        &vec![(0., p.clone()), (src.duration, p.clone())],
        src.duration,
        None,
    )
    .tracks;
    for t in &mut tracks {
        if t.bone == "chest" {
            for k in &mut t.keys {
                k.rotation = round4(euler(spine.inverse() * p.chest));
            }
        }
    }
    let k = Key {
        rotation: round4(euler(p.get("spine"))),
        ..Key::default()
    };
    tracks.push(Track {
        bone: "spine".into(),
        keys: vec![
            k,
            Key {
                time: src.duration,
                ..k
            },
        ],
    });
    c.tracks.extend(tracks);
    c
}
pub fn composed(sk: &Rig, center: &Layer, reference: &Clip, c: &Clip) -> Layer {
    let mut base = center.full();
    let reference = reference.pose(0.);
    for tr in &c.tracks {
        let k = tr.keys[0];
        let b = &tr.bone;
        base.set(
            b,
            base.local(b) * reference.local(b).inverse() * rot(k.rotation),
        );
        if let Some(d) = k.offset {
            base.off.insert(b.clone(), base.offset(b) + d);
        }
    }
    let mut p = Layer::new(base, center.get("weapon"));
    p.chest = sk.pose(&p.base)["chest"].r;
    for b in UPPER.into_iter().chain(["spine"]) {
        if b != "chest" {
            p.set(b, p.base.local(b));
        }
    }
    p
}
pub fn preview(sk: &Rig, name: &str, frames: &Frames) -> Clip {
    let mut names: Vec<_> = sk
        .order
        .iter()
        .filter(|n| !matches!(n.as_str(), "spine_2" | "neck_2"))
        .map(|n| match n.as_str() {
            "spine_1" => "spine",
            "neck_1" => "neck",
            s => s,
        })
        .collect();
    if frames
        .iter()
        .any(|(_, p)| p.turns.contains_key("neck_curve"))
    {
        names.push("neck_curve");
    }
    let poses: Vec<_> = frames
        .iter()
        .map(|(t, p)| (rounded(*t, 1e4), p.full()))
        .collect();
    let duration = if frames.len() == 1 {
        1.
    } else {
        poses.last().map_or(1., |v| v.0)
    };
    let tracks = names
        .into_iter()
        .map(|n| {
            let mut keys: Vec<_> = poses
                .iter()
                .map(|(time, p)| Key {
                    time: *time,
                    rotation: round4(p.r.get(n).copied().unwrap_or_default()),
                    offset: p.off.get(n).map(|v| v.map(|x| rounded(x, 1e5))),
                })
                .collect();
            if keys.len() == 1 {
                keys.push(Key {
                    time: 1.,
                    ..keys[0]
                });
            }
            Track {
                bone: n.into(),
                keys,
            }
        })
        .collect();
    Clip {
        name: name.into(),
        duration,
        tracks,
        ..Clip::default()
    }
}
