use super::{
    euler, json, max, min, quintic, rot, round4, rounded, rx, ry, rz, smooth, Clip, Cycle, Foot,
    FramePlan, Key, Leg, Quat, Result, Rig, Set, ToPrimitive, Track, Vec3, PI, SIDES, TAU,
};
pub(super) fn turns(c: &Cycle) -> Vec<FramePlan> {
    let lead = usize::from(c.turn < 0.);
    let steps = [
        (lead, 0.12, 0.42, 0., 0.5),
        (1 - lead, 0.42, 0.74, 0., 1.),
        (lead, 0.74, 0.96, 0.5, 1.),
    ];
    (0..=66)
        .map(|i| {
            let t = f64::from(i) * c.g.period / 66.;
            let u = t / c.g.period;
            let psi = c.turn * smooth((u - 0.12) / 0.8);
            let feet = [0, 1].map(|j| {
                let rest = c.base[j] + 0.08 * Vec3::Y;
                let mut share = 0.;
                let mut phase = 0.5;
                let mut air = None;
                for (foot, a, e, k0, k1) in steps {
                    if foot != j {
                        continue;
                    }
                    if u >= e {
                        share = k1;
                    } else if u > a {
                        phase = (u - a) / (e - a);
                        let x = quintic(phase);
                        air = Some(
                            (ry(c.turn * k0) * rest).lerp(ry(c.turn * k1) * rest, x)
                                + Vec3::Y * 0.07 * (PI * phase).sin().powi(2),
                        );
                        share = k0 + (k1 - k0) * x;
                        break;
                    }
                }
                let r = ry(c.turn * share + SIDES[j].1 * c.g.toe_out.unwrap_or(5.));
                Foot {
                    ankle: air.unwrap_or_else(|| ry(c.turn * share) * rest),
                    r,
                    toe: r,
                    planted: air.is_none(),
                    phase,
                }
            });
            let mid = (feet[0].ankle + feet[1].ankle) * 0.5;
            let mut off = mid;
            for (foot, a, e, _, _) in steps {
                if u > a - 0.06 && u < e + 0.06 {
                    off += 0.45
                        * (PI * (u - a + 0.06) / (e - a + 0.12)).sin().powi(2)
                        * (feet[1 - foot].ankle - mid);
                }
            }
            off.y = c.g.cap;
            FramePlan {
                t,
                psi,
                list: 0.,
                r: ry(psi) * rx(c.g.tilt),
                off,
                feet,
                nod: 0.,
            }
        })
        .collect()
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
#[expect(
    clippy::too_many_lines,
    reason = "Keep the ordered stages of this gait cycle together"
)]
pub(super) fn keys(
    sk: &Rig,
    name: &str,
    c: &Cycle,
    legs: &[Leg; 2],
    frames: &[FramePlan],
    gap: f64,
) -> Result<Clip> {
    let g = &c.g;
    let pelvis = sk.head("pelvis");
    let upper = (sk.head("forearm_l") - sk.head("upper_arm_l")).normalize();
    let mut tracks: Vec<_> = [
        "pelvis",
        "spine",
        "chest",
        "neck",
        "head",
        "upper_arm_l",
        "forearm_l",
        "upper_arm_r",
        "forearm_r",
        "thigh_l",
        "shin_l",
        "foot_l",
        "toes_l",
        "thigh_r",
        "shin_r",
        "foot_r",
        "toes_r",
        "weapon",
    ]
    .map(|n| Track {
        bone: n.into(),
        keys: vec![],
    })
    .into();
    let (mut miss, mut knee, mut short) = (0_f64, 180_f64, 0_f64);
    for f in frames {
        let u = f.t / g.period;
        let a = TAU * f.t / g.period;
        let delta = f.psi - c.psi;
        let chest = if c.turn != 0. {
            ry(c.turn * smooth((u - 0.05) / 0.7)) * rx(g.lean + g.breath * a.sin())
        } else if g.v == 0. {
            ry(-0.6 * delta) * rx(g.lean + g.breath * a.sin())
        } else {
            ry(-0.45 * delta) * rz(-0.5 * f.list) * rx(g.lean + 0.5 * (2. * a).cos())
        };
        let head = ry(c.turn * smooth(u / 0.55)) * rx(0.3 * g.lean + f.nod);
        let spine = f.r.slerp(chest, 0.5);
        let neck = chest.slerp(head, 0.5);
        let mut qs = [Quat::IDENTITY; 18];
        qs[..5].copy_from_slice(&[
            f.r,
            f.r.inverse() * spine,
            spine.inverse() * chest,
            chest.inverse() * neck,
            neck.inverse() * head,
        ]);
        for (i, (_, s)) in SIDES.into_iter().enumerate() {
            let swing = if g.v > 0. {
                -s * g.arm * c.cs * a.cos()
            } else {
                g.arm + 1.5 * (a + s).sin()
            };
            let out = (g.arm_out + (s * c.clear).max(0.)).to_radians();
            let want = rx(-swing - g.arm_bias) * Vec3::new(s * out.sin(), -out.cos(), 0.);
            let rest = upper * Vec3::new(s, 1., 1.);
            let elbow = g.elbow + g.elbow_swing * swing / g.arm;
            qs[5 + 2 * i] = Quat::from_rotation_arc(rest, want);
            qs[6 + 2 * i] =
                Quat::from_axis_angle(rest.cross(Vec3::Z).normalize(), elbow.to_radians());
            let ft = &f.feet[i];
            let leg = &legs[i];
            let hip = f.r * (leg.hip - pelvis) + pelvis + f.off;
            let pole = if c.turn == 0. {
                ry(c.yaw + s * g.toe_out.unwrap_or(5.))
            } else {
                ft.r
            } * Vec3::Z;
            let target = if ft.planted {
                ft.ankle
            } else {
                leg.within_reach(hip, ft.ankle)
            };
            short = short.max(ft.ankle.distance(target));
            let (thigh, flex, error) = leg.solve(hip, target, pole);
            miss = miss.max(error);
            if ft.planted {
                knee = knee.min(flex);
            }
            let mut local = (thigh * rx(flex)).inverse() * ft.r;
            if !ft.planted {
                let v = local * Vec3::Z;
                let pitch = v.y.atan2(v.z).to_degrees();
                local = rx(pitch - pitch.clamp(-40., g.ankle_up.unwrap_or(25.))) * local;
            }
            qs[9 + 4 * i..13 + 4 * i].copy_from_slice(&[
                f.r.inverse() * thigh,
                rx(flex),
                local,
                ft.r.inverse() * ft.toe,
            ]);
        }
        qs[17] = rot(Vec3::new(64.35, -7.69, -60.74));
        for (tr, q) in tracks.iter_mut().zip(qs) {
            tr.keys.push(Key {
                time: rounded(f.t, 1e5),
                rotation: if c.turn != 0. && tr.bone == "pelvis" {
                    Vec3::new(g.tilt, f.psi, 0.)
                } else {
                    euler(q)
                },
                offset: (tr.bone == "pelvis").then(|| f.off.map(|x| rounded(x, 1e5))),
            });
        }
    }
    let duration = rounded(g.period, 1e5);
    for tr in &mut tracks {
        tr.unwrap_angles();
        if c.turn == 0. {
            if tr
                .keys
                .last()
                .is_some_and(|k| (k.rotation - tr.keys[0].rotation).abs().max_element() > 90.)
            {
                return Err(format!("{name}: {} winds a full turn", tr.bone).into());
            }
            tr.keys.push(Key {
                time: duration,
                ..tr.keys[0]
            });
        }
        for k in &mut tr.keys {
            k.rotation = round4(k.rotation);
        }
    }
    let mut clip = Clip {
        name: name.into(),
        duration,
        tracks,
        ..Clip::default()
    };
    if g.v > 0. {
        clip.extra
            .insert("velocity".into(), json!(round4(c.velocity)));
        clip.extra.insert(
            "markers".into(),
            json!({"foot_l_down":[0.],"foot_r_down":[rounded(g.period*0.5,1e5)]}),
        );
    }
    let heights: Vec<_> = frames.iter().map(|f| f.off.y).collect();
    print!("{name:16} ankle miss {:5.2} cm  knee in contact >= {knee:5.1} deg  pelvis y {:+0.3}..{:+0.3} m  swing short {:4.1} cm",miss*100.,min(&heights),max(&heights),short*100.);
    if g.v > 0. {
        print!(
            "  {:0.2} m/s, feet {:+0.1} cm apart at the narrowest",
            g.v,
            gap * 100.
        );
    }
    Ok(clip)
}
pub(super) fn plants(sk: &Rig, c: &mut Clip) {
    let mut curves = json!({});
    for side in ["l", "r"] {
        let foot = format!("foot_{side}");
        let mut heights: Vec<_> = c.tracks[0]
            .keys
            .iter()
            .map(|k| {
                let w = sk.pose(&c.pose(k.time.rem_euclid(c.duration)));
                [k.time, w[&foot].point(sk.head(&foot)).y]
            })
            .collect();
        let h = heights.iter().map(|x| x[1]).fold(f64::INFINITY, f64::min);
        for row in &mut heights {
            row[1] = rounded(((0.06 - (row[1] - h)) / 0.02).clamp(0., 1.), 1e3);
        }
        if side == "l" {
            let n = heights.len() - 1;
            println!(
                " left planted {:3.0} %",
                100. * heights[..n].iter().map(|x| x[1]).sum::<f64>() / n.to_f64().unwrap_or(1.)
            );
        }
        curves[format!("{foot}_plant")] = json!(heights);
    }
    c.extra.insert("curves".into(), curves);
}
pub(super) fn fingers(c: &mut Clip, hands: &Set) -> Result {
    let n = c.name.as_str();
    let (curl, swing) = if n.starts_with("run") || n.starts_with("sprint") {
        (0.2, 0.06)
    } else if n.starts_with("walk") || n.starts_with("crouch_walk") {
        (0.055, 0.04)
    } else if matches!(n, "idle" | "crouch_idle" | "turn_l_90" | "turn_r_90") {
        (0.04, 0.014)
    } else {
        return Ok(());
    };
    let v = c.velocity();
    let forward = if v == Vec3::ZERO {
        1.
    } else {
        v.z / v.x.hypot(v.z)
    };
    for (side, s) in SIDES {
        let fist = hands.get(&format!("fist_{side}"))?.pose(0.);
        for tr in &hands.get(&format!("relaxed_{side}"))?.tracks {
            let mut parts = tr.bone.split('_');
            let order = match parts.next() {
                Some("middle") => 1.,
                Some("ring") => 2.,
                Some("pinky") => 3.,
                _ => 0.,
            };
            let delay = 0.025
                + 0.012 * order
                + 0.008 * (parts.next().ok_or("missing digit index")?.parse::<f64>()? - 1.);
            let relaxed = tr.at(0.).rotation;
            let delta = fist.r[&tr.bone] - relaxed;
            let mut keys: Vec<_> = (0..8)
                .map(|i| {
                    let t = f64::from(i) / 8.;
                    let phase = TAU * (t - delay);
                    let pulse = forward * phase.cos() + 0.45 * (1. - forward.abs()) * phase.sin();
                    Key {
                        time: rounded(c.duration * t, 1e5),
                        rotation: round4(
                            relaxed + (curl + 0.021 * order - s * swing * pulse) * delta,
                        ),
                        offset: None,
                    }
                })
                .collect();
            keys.push(Key {
                time: c.duration,
                ..keys[0]
            });
            c.tracks.push(Track {
                bone: tr.bone.clone(),
                keys,
            });
        }
    }
    Ok(())
}
