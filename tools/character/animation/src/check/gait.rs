use super::{num, point, sole, world, BTreeMap, Clip, Gates, Result, Rig, Vec3, World, SIDES, TAU};
fn span(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - values.iter().copied().fold(f64::INFINITY, f64::min)
}
pub(super) fn fingers(sk: &Rig, c: &Clip) -> (bool, String) {
    let ws: Vec<_> = (0..32)
        .map(|i| world(sk, c, f64::from(i) * c.duration / 32.))
        .collect();
    let mut bad = vec![];
    let (mut low, mut high) = (f64::INFINITY, 0_f64);
    for (s, _) in SIDES {
        let palm = format!("hand_{s}");
        for digit in ["thumb", "index", "middle", "ring", "pinky"] {
            let b = format!("{digit}_3_{s}");
            let tip = sk.bones[&b].tail;
            let pts: Vec<_> = ws
                .iter()
                .map(|w| w[&palm].inverse().point(w[&b].point(tip)))
                .collect();
            let travel = 1000.
                * pts
                    .iter()
                    .flat_map(|a| pts.iter().map(move |b| a.distance(*b)))
                    .fold(0., f64::max);
            low = low.min(travel);
            high = high.max(travel);
            if travel > 25. || travel < if digit == "thumb" { 0.5 } else { 1. } {
                bad.push(b);
            }
        }
    }
    let mut detail = format!("tip span in palm frame {low:0.2}..{high:0.2} mm");
    if !bad.is_empty() {
        detail.push_str(", out of range: ");
        detail.push_str(&bad.join(", "));
    }
    (bad.is_empty(), detail)
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
fn walk(sk: &Rig, c: &Clip, ws: &[World], g: &mut Gates) {
    let n = num(ws.len());
    let y: Vec<_> = ws.iter().map(|w| point(sk, w, "head").y).collect();
    let travel = span(&y);
    let peak = y
        .iter()
        .enumerate()
        .map(|(i, h)| (h - y[(i + 1) % ws.len()]).abs())
        .fold(0., f64::max)
        * n
        / c.duration;
    let mean = y.iter().sum::<f64>() / n;
    let mut residual: Vec<_> = y.iter().map(|h| h - mean).collect();
    for k in [1., 2.] {
        let wave: Vec<_> = (0..ws.len())
            .map(|i| (TAU * k * num(i) / n).sin_cos())
            .collect();
        let sin = wave.iter().zip(&y).map(|(p, h)| p.0 * h).sum::<f64>();
        let cos = wave.iter().zip(&y).map(|(p, h)| p.1 * h).sum::<f64>();
        for (v, (s, t)) in residual.iter_mut().zip(wave) {
            *v -= 2. * (s * sin + t * cos) / n;
        }
    }
    let rms = (residual.iter().map(|v| v * v).sum::<f64>() / n).sqrt();
    let low = if matches!(c.name.as_str(), "walk" | "walk_f") {
        0.022
    } else {
        0.003
    };
    g.insert(
        "head",
        (
            (low..=0.042).contains(&travel) && peak <= 0.31 && rms <= 0.0015,
            format!(
                "head travel {:0.1} mm, peak {peak:0.3} m/s, above step frequency {:0.2} mm RMS",
                travel * 1000.,
                rms * 1000.
            ),
        ),
    );
    let axes: Vec<_> = ws.iter().map(|w| w["pelvis"].r * Vec3::X).collect();
    let mut side = axes.iter().sum::<Vec3>();
    side.y = 0.;
    side = side.normalize_or_zero();
    let shift: Vec<_> = ws
        .iter()
        .map(|w| point(sk, w, "pelvis").dot(side))
        .collect();
    let travel = span(&shift) * 1000.;
    let roll: Vec<_> = axes
        .iter()
        .map(|v| v.y.clamp(-1., 1.).asin().to_degrees())
        .collect();
    let contact = roll[0].abs().max(roll[ws.len() / 2].abs());
    let [l, r] = [1., -1.].map(|s| {
        num((0..ws.len())
            .min_by(|&i, &j| (-s * roll[i]).total_cmp(&(-s * roll[j])))
            .unwrap_or_default())
            / n
    });
    let range = span(&roll);
    g.insert("pelvis",((20. ..=38.).contains(&travel)&&(4. ..=7.).contains(&range)&&contact<=1.&&(0.10..=0.24).contains(&l)&&(0.60..=0.74).contains(&r),format!("side travel {travel:0.1} mm, roll {range:0.1} deg, at contact up to {contact:0.1} deg, peaks at {l:0.2}/{r:0.2}")));
}
fn limbs(sk: &Rig, w: &World, s: &str, arm: bool) -> [Vec3; 3] {
    let bones = if arm {
        ["upper_arm", "forearm", "hand"]
    } else {
        ["thigh", "shin", "foot"]
    };
    bones.map(|b| point(sk, w, &format!("{b}_{s}")))
}
fn crouch(sk: &Rig, ws: &[World]) -> (bool, String) {
    let (mut lo, mut hi, mut clear, mut swing) = (180_f64, 0_f64, f64::INFINITY, 0_f64);
    for (s, _) in SIDES {
        let mut z = vec![];
        for w in ws {
            let [a, b, c] = limbs(sk, w, s, true);
            let flex = (b - a).angle_between(c - b).to_degrees();
            lo = lo.min(flex);
            hi = hi.max(flex);
            z.push(c.z);
            clear = clear.min(c.y - point(sk, w, "shin_l").y.max(point(sk, w, "shin_r").y));
        }
        swing = swing.max(span(&z));
    }
    (lo>=60.&&hi<=100.&&clear>=0.22&&swing<=0.12,format!("elbow bend {lo:0.1}..{hi:0.1} deg, wrist above knees {:0.0} mm, fore-aft span {:0.0} mm",1000.*clear,1000.*swing))
}
fn plant(keys: &[[f64; 2]], t: f64) -> f64 {
    let i = keys.partition_point(|k| k[0] <= t);
    if i == 0 {
        return keys.first().map_or(0., |v| v[1]);
    }
    let [a, x] = keys[i - 1];
    keys.get(i)
        .map_or(x, |&[b, y]| x + (y - x) * (t - a) / (b - a))
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
fn limits(sk: &Rig, c: &Clip, times: &[f64]) -> Result<(bool, String)> {
    let mut worst = BTreeMap::new();
    let mut note = |key: &'static str, value: f64, lo: f64, hi: f64| {
        let excess = (lo - value).max(value - hi).max(0.);
        let v = worst.entry(key).or_insert((value, lo, hi, excess));
        if excess > v.3 || (excess == 0. && v.3 == 0. && value.abs() > v.0.abs()) {
            *v = (value, lo, hi, excess);
        }
    };
    let mut plants = vec![];
    for (s, _) in SIDES {
        let curve = c
            .extra
            .get("curves")
            .and_then(|v| v.get(format!("foot_{s}_plant")));
        plants.push(if let Some(v) = curve {
            serde_json::from_value::<Vec<[f64; 2]>>(v.clone())?
        } else {
            vec![]
        });
    }
    for &t in times {
        let w = world(sk, c, t);
        let inv = w["pelvis"].r.inverse();
        for (i, (s, side)) in SIDES.into_iter().enumerate() {
            let [a, b, z] = limbs(sk, &w, s, false);
            let thigh = w[&format!("thigh_{s}")].r;
            let flex = (b - a).angle_between(z - b).to_degrees()
                * if (b - a).cross(z - b).dot(thigh * Vec3::X) >= 0. {
                    1.
                } else {
                    -1.
                };
            note("knee flex", flex, 0., 150.);
            if plant(&plants[i], t.rem_euclid(c.duration)) >= 0.99 {
                note("planted knee bent", flex, 3., 180.);
            }
            let d = inv * (b - a);
            note("hip flexion", d.z.atan2(-d.y).to_degrees(), -30., 125.);
            note(
                "hip abduction",
                (side * d.normalize().x).clamp(-1., 1.).asin().to_degrees(),
                -30.,
                45.,
            );
            let f = inv * thigh * Vec3::Z;
            note("hip turn", f.x.atan2(f.z).to_degrees() * side, -45., 45.);
            let [shin, foot, toe] = ["shin", "foot", "toes"].map(|n| w[&format!("{n}_{s}")].r);
            let f = shin.inverse() * foot * Vec3::Z;
            note("ankle (+ toe up)", f.y.atan2(f.z).to_degrees(), -55., 45.);
            let f = foot.inverse() * toe * Vec3::Z;
            note("toes (+ up)", f.y.atan2(f.z).to_degrees(), -30., 65.);
            let [a, b, z] = limbs(sk, &w, s, true);
            note(
                "elbow flex",
                (b - a).angle_between(z - b).to_degrees(),
                0.,
                150.,
            );
            note(
                "arm raise",
                (b - a).angle_between(-Vec3::Y).to_degrees(),
                0.,
                120.,
            );
        }
        let rel = inv * w["chest"].r;
        let f = rel * Vec3::Z;
        let u = rel * Vec3::Y;
        note("pelvis-chest twist", f.x.atan2(f.z).to_degrees(), -50., 50.);
        note(
            "pelvis-chest side bend",
            u.x.atan2(u.y).to_degrees(),
            -30.,
            30.,
        );
    }
    let bad: Vec<_> = worst
        .iter()
        .filter(|(_, v)| v.3 > 0.)
        .map(|(n, v)| format!("{n} {:0.0} ({}..{})", v.0, v.1, v.2))
        .collect();
    if !bad.is_empty() {
        return Ok((false, bad.join("; ")));
    }
    Ok((
        true,
        [
            "knee flex",
            "planted knee bent",
            "hip flexion",
            "hip abduction",
            "ankle (+ toe up)",
        ]
        .iter()
        .filter_map(|n| worst.get(n).map(|v| format!("{n} {:0.0}", v.0)))
        .collect::<Vec<_>>()
        .join(", "),
    ))
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
fn segment(p: Vec3, q: Vec3, r: Vec3, s: Vec3) -> f64 {
    let (u, v, d) = (q - p, s - r, p - r);
    let (a, b, c, e, f) = (u.dot(u), u.dot(v), u.dot(d), v.dot(v), v.dot(d));
    let den = a * e - b * b;
    let x = if den > 1e-12 {
        ((b * f - c * e) / den).clamp(0., 1.)
    } else {
        0.
    };
    let y = ((b * x + f) / e).clamp(0., 1.);
    let x = ((b * y - c) / a).clamp(0., 1.);
    (p + u * x).distance(r + v * y)
}
#[expect(
    clippy::many_single_char_names,
    reason = "Pose samples and segment endpoints"
)]
pub(super) fn measure(sk: &Rig, c: &Clip, ws: &[World], times: &[f64], g: &mut Gates) -> Result {
    let n = &c.name;
    if n == "walk" || n.starts_with("walk_") || n.starts_with("naive_walk") {
        walk(sk, c, ws, g);
    }
    if n.starts_with("crouch_walk") || n.starts_with("naive_walk") {
        g.insert("crouch", crouch(sk, ws));
    }
    g.insert("limits", limits(sk, c, times)?);
    let mut clear = 1.;
    let mut at = String::new();
    let (mut narrow, mut wide, mut phase) = (1., -1_f64, 0.);
    for (i, w) in ws.iter().enumerate().step_by((ws.len() / 96).max(1)) {
        let mut lat = point(sk, w, "thigh_l") - point(sk, w, "thigh_r");
        lat.y = 0.;
        lat = lat.normalize();
        let [(a, l), (b, r)] = SIDES.map(|(s, _)| {
            let [hip, knee, ankle] = limbs(sk, w, s, false);
            let [heel, _, toe] = sole(sk, w, s);
            let lift = 0.035 * Vec3::Y;
            let back = heel + w[&format!("foot_{s}")].r * lift;
            (
                [ankle, heel, toe],
                [
                    ("thigh", hip.lerp(knee, 0.5), knee, 0.07),
                    ("shin", knee, ankle, 0.055),
                    ("foot", back, toe + lift, 0.045),
                ],
            )
        });
        for (label, p, q, r1) in l {
            for (other, u, v, r2) in r {
                let dist = segment(p, q, u, v) - r1 - r2;
                if dist < clear {
                    clear = dist;
                    at = format!("{label}_l/{other}_r");
                }
            }
        }
        for j in 0..3 {
            let gap = (a[j] - b[j]).dot(lat);
            if gap < narrow {
                narrow = gap;
                phase = num(i) / num(ws.len());
            }
        }
        wide = wide.max((a[0] - b[0]).dot(lat));
    }
    g.insert(
        "legs",
        (clear > 0., format!("closest {at} {:+0.1} cm", clear * 100.)),
    );
    g.insert("cross",(narrow>=0.06,format!("narrowest {:+0.1} cm across the hips (at {phase:0.2}; at least 6), ankles up to {:0.0} cm apart",narrow*100.,wide*100.)));
    Ok(())
}
