use crate::{
    read,
    rig::{ry, Clip, Key, Rig, Set, Track, World, BALL, HEEL, SIDES, TOE},
    write, Result, SKEL,
};
use genos_character::Vec3;
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    f64::consts::{PI, TAU},
};
mod gait;
#[derive(clap::Args)]
pub struct Options {
    /// Clip sets (default installed locomotion and directional).
    #[arg(default_values=["assets/anims/humanoid_locomotion.clips","assets/anims/humanoid_directional.clips"])]
    clips: Vec<String>,
    /// Shared rig.
    #[arg(long,default_value=SKEL)]
    skeleton: String,
    /// JSON report.
    #[arg(long, default_value = "genos-debug/soldier/a1/gates.json")]
    out: String,
    /// Require the gates to reject broken walks and a short turn.
    #[arg(long, conflicts_with = "fingers")]
    calibrate: bool,
    /// Only measure fingertip travel on free hands.
    #[arg(long)]
    fingers: bool,
}
type Gates = BTreeMap<&'static str, (bool, String)>;
fn num(n: usize) -> f64 {
    n.to_f64().unwrap_or_default()
}
fn world(sk: &Rig, c: &Clip, t: f64) -> World {
    sk.pose(&c.pose(t.clamp(0., c.duration)))
}
fn point(sk: &Rig, w: &World, b: &str) -> Vec3 {
    sk.point(w, b, sk.head(b))
}
fn sole(sk: &Rig, w: &World, s: &str) -> [Vec3; 3] {
    let foot = format!("foot_{s}");
    let a = sk.head(&foot);
    [
        w[&foot].point(a + HEEL),
        w[&foot].point(a + BALL),
        w[&format!("toes_{s}")].point(a + TOE),
    ]
}
pub(super) fn free(n: &str) -> bool {
    [
        "idle",
        "crouch_idle",
        "turn_",
        "walk",
        "crouch_walk",
        "run",
        "sprint",
    ]
    .iter()
    .any(|s| n.starts_with(s))
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
#[expect(
    clippy::too_many_lines,
    reason = "Keep the ordered stages of this contact check together"
)]
fn contact(sk: &Rig, c: &Clip, ws: &[World], g: &mut Gates, once: bool) {
    let n = ws.len();
    let d = c.duration;
    let vel = c.velocity();
    let speed = vel.length();
    let mut worst = 0.;
    let mut at = String::new();
    let mut floor = [0.; 2];
    let mut lowest = 1_f64;
    let mut sweep = Vec3::ZERO;
    let mut weight = 0.;
    let mut starts = [[None; 2]; 2];
    for (j, (s, _)) in SIDES.iter().enumerate() {
        let pts: Vec<_> = ws.iter().map(|w| sole(sk, w, s)).collect();
        floor[j] = num(pts.iter().filter(|p| p.iter().any(|v| v.y < 0.005)).count()) / num(n);
        lowest = pts.iter().flatten().map(|v| v.y).fold(lowest, f64::min);
        for (k, label) in ["heel", "ball", "toe"].iter().enumerate() {
            let start = if once {
                0
            } else {
                pts.iter().position(|p| p[k].y >= 0.005).unwrap_or(0)
            };
            let order: Vec<_> = (start..start + n).collect();
            for run in order
                .split(|i| pts[i % n][k].y >= 0.005)
                .filter(|r| r.len() >= 3)
            {
                let a = run[0];
                let dt = d / num(n);
                let count = num(run.len());
                let mid = (count - 1.) * 0.5;
                let mut slope = Vec3::ZERO;
                let mut den = 0.;
                for (index, i) in run.iter().enumerate() {
                    let p = pts[i % n][k];
                    let t = num(index) * dt;
                    let drift = p - pts[a % n][k] + t * vel;
                    let dist = drift.x.hypot(drift.z);
                    if dist > worst {
                        worst = dist;
                        at = format!(
                            "{label}_{s} at {:0.2}..{:0.2}",
                            num(a % n) / num(n),
                            num(a % n + run.len() - 1) / num(n)
                        );
                    }
                    let x = (num(index) - mid) * dt;
                    slope += x * p;
                    den += x * x;
                    if p.y < 0.002 && k != 1 {
                        starts[j][k / 2].get_or_insert(num(i % n) * dt);
                    }
                }
                if k != 2 {
                    slope.y = 0.;
                    sweep += slope * count / den;
                    weight += count;
                }
            }
        }
    }
    g.insert("slide",(worst<0.01&&floor[0].min(floor[1])>=0.25&&lowest>-0.006,format!("worst {:0.2} cm per contact ({at}), feet on the floor {:0.0}/{:0.0} %, sole low {:+0.1} cm",worst*100.,floor[0]*100.,floor[1]*100.,lowest*100.)));
    if speed > 0. {
        let u = if weight > 0. {
            -sweep / weight
        } else {
            Vec3::ZERO
        };
        let err = u.distance(vel) / speed;
        g.insert("speed",(err<0.05,format!("planted sweep {:0.2} m/s vs {speed:0.2} ({:0.1} %); stride {:0.2} m x cadence {:0.2}/s",u.length(),100.*err,u.length()*d,1./d)));
        let mk = c.extra.get("markers").unwrap_or(&Value::Null);
        let mut ok = true;
        let mut errors = vec![];
        let mut norm = [0.; 2];
        for j in 0..2 {
            let want = num(j) * 0.5 * d;
            let value = mk[format!("foot_{}_down", SIDES[j].0)][0].as_f64();
            ok &= value.is_some_and(|v| (v - want).abs() < [1e-6, 1e-3][j]);
            norm[j] = value.unwrap_or_default() / d;
            let e = starts[j]
                .iter()
                .flatten()
                .map(|t| ((t - want + d * 0.5).rem_euclid(d) - d * 0.5).abs() / d)
                .fold(f64::INFINITY, f64::min);
            ok &= e <= 0.03;
            errors.push(if e.is_finite() {
                format!("{:0.1} %", e * 100.)
            } else {
                "none".into()
            });
        }
        g.insert(
            "phase",
            (
                ok,
                format!(
                    "markers {mk}; contact vs marker {}; normalized {:0.2}, {:0.2}; cycle {d} s",
                    errors.join(", "),
                    norm[0],
                    norm[1]
                ),
            ),
        );
    }
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
fn smoothness(sk: &Rig, c: &Clip, times: &[f64], g: &mut Gates, once: bool) {
    let h = times
        .windows(2)
        .map(|p| (p[1] - p[0]) * 0.25)
        .fold(c.duration * 0.25, f64::min);
    let d = c.duration;
    let heads = |w: &World| sk.order.iter().map(|n| point(sk, w, n)).collect::<Vec<_>>();
    let [a, b, y, z] = [0., h, d - h, d].map(|t| heads(&world(sk, c, t)));
    let mut gap = 0_f64;
    let mut seam = 0_f64;
    for i in 0..a.len() {
        gap = gap.max(a[i].distance(z[i]));
        seam = seam.max((b[i] - a[i]).distance(z[i] - y[i]) / h);
    }
    let mut allowed = 0.1_f64;
    let mut kink = 0.;
    let mut where_at = String::new();
    let labels = ["knee_l", "knee_r", "ankle_l", "ankle_r", "toe_l", "toe_r"];
    for &t in times.iter().skip(1).take(times.len().saturating_sub(2)) {
        let ws = [t - h, t, t + h].map(|v| world(sk, c, v));
        let [a, b, z] = ws.each_ref().map(heads);
        for i in 0..a.len() {
            allowed = allowed.max(1.05 * (z[i] - b[i]).distance(b[i] - a[i]) / h);
        }
        let [a, b, z] = ws.each_ref().map(|w| {
            [
                point(sk, w, "shin_l"),
                point(sk, w, "shin_r"),
                point(sk, w, "foot_l"),
                point(sk, w, "foot_r"),
                sole(sk, w, "l")[2],
                sole(sk, w, "r")[2],
            ]
        });
        for i in 0..6 {
            let v = (z[i] - b[i]).distance(b[i] - a[i]) / h;
            if v > kink {
                kink = v;
                where_at = format!("{} at {:0.2}", labels[i], t / d);
            }
        }
    }
    g.insert(
        "smooth",
        (
            kink <= 6.,
            format!("largest leg velocity change at a key {kink:0.2} m/s ({where_at}; at most 6)"),
        ),
    );
    if !once {
        g.insert("seam",(gap<0.001&&seam<=allowed,format!("pose gap {:0.2} mm, velocity jump {seam:0.2} m/s (at most {allowed:0.2}, the largest change at a key inside)",gap*1000.)));
    }
}
fn turn_gate(sk: &Rig, c: &Clip, idle: Option<&Clip>) -> Result<(bool, String)> {
    let Some(rest) = idle else {
        return Ok((false, "no idle clip to compare with".into()));
    };
    let angle = c
        .name
        .rsplit('_')
        .next()
        .ok_or("turn angle missing")?
        .parse::<f64>()?
        * if c.name.contains("_l_") { 1. } else { -1. };
    let a = world(sk, c, 0.);
    let b = world(sk, rest, 0.);
    let end = world(sk, c, c.duration);
    let start = sk
        .order
        .iter()
        .map(|n| point(sk, &a, n).distance(point(sk, &b, n)))
        .fold(0., f64::max);
    let lat = point(sk, &end, "thigh_l") - point(sk, &end, "thigh_r");
    let yaw = (-lat.z).atan2(lat.x).to_degrees();
    let feet = ["foot_l", "foot_r"]
        .map(|n| point(sk, &end, n).distance(ry(angle) * point(sk, &b, n)))
        .into_iter()
        .fold(0., f64::max);
    Ok((start<0.015&&(yaw-angle).abs()<3.&&feet<0.02,format!("starts {:0.1} cm from idle; ends with the hips turned {yaw:+0.1} deg (want {angle:+0.0}) and the ankles {:0.1} cm from idle turned",start*100.,feet*100.)))
}
fn naive(idle: Option<&Clip>) -> Vec<Clip> {
    let mut clips = vec![];
    for suffix in ["", "_open", "_crossed", "_snap"] {
        let mut c = Clip {
            name: format!("naive_walk{suffix}"),
            duration: 1.06,
            ..Clip::default()
        };
        c.extra.insert("velocity".into(), json!([0., 0., 1.4]));
        c.extra.insert(
            "markers".into(),
            json!({"foot_l_down":[0.],"foot_r_down":[0.53]}),
        );
        for (s, sign) in SIDES {
            for bone in ["thigh", "shin"] {
                let keys = (0..=32)
                    .map(|i| {
                        let time = f64::from(i) * c.duration / 32.;
                        let a = TAU * time
                            / (c.duration * if suffix == "_open" { 0.9 } else { 1. })
                            + if s == "l" { 0. } else { PI };
                        let flex = if suffix == "_crossed" {
                            -15.
                        } else {
                            20. * (1. - (a + 1.2).cos())
                                + if suffix == "_snap" && i == 10 {
                                    40.
                                } else {
                                    0.
                                }
                        };
                        Key {
                            time,
                            rotation: if bone == "thigh" {
                                Vec3::new(
                                    -25. * a.cos(),
                                    0.,
                                    if suffix == "_crossed" {
                                        -22. * sign
                                    } else {
                                        0.
                                    },
                                )
                            } else {
                                Vec3::X * flex
                            },
                            offset: None,
                        }
                    })
                    .collect();
                c.tracks.push(Track {
                    bone: format!("{bone}_{s}"),
                    keys,
                });
            }
        }
        if suffix.is_empty() {
            let keys = (0..=32)
                .map(|i| {
                    let f = f64::from(i) / 32.;
                    let a = 2. * TAU * f;
                    let sway = (TAU * (f - 0.31)).cos();
                    Key {
                        time: f * c.duration,
                        rotation: Vec3::Z * 4. * sway,
                        offset: Some(Vec3::new(
                            0.022 * sway,
                            -0.013 * a.cos() - 0.004 * (2. * a).cos(),
                            0.,
                        )),
                    }
                })
                .collect();
            c.tracks.push(Track {
                bone: "pelvis".into(),
                keys,
            });
        }
        clips.push(c);
    }
    if let Some(rest) = idle {
        let mut c = rest.renamed("turn_l_90");
        c.duration = 1.;
        c.extra.remove("curves");
        for t in &mut c.tracks {
            let k = t.at(0.);
            t.keys = vec![k, Key { time: 1., ..k }];
            if t.bone == "pelvis" {
                t.keys[1].rotation.y += 80.;
            }
        }
        clips.push(c);
    }
    clips
}
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(&args.skeleton)?;
    let mut clips = vec![];
    for file in std::iter::once(&args.skeleton).chain(&args.clips) {
        println!(
            "{file} mtime {}",
            std::fs::metadata(file)?
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs_f64()
        );
    }
    for file in &args.clips {
        clips.extend(read::<Set>(file)?.clips);
    }
    let idle = clips.iter().find(|c| c.name == "idle").cloned();
    if args.calibrate {
        clips = naive(idle.as_ref());
    }
    if args.fingers {
        clips.retain(|c| free(&c.name));
        if clips.is_empty() {
            return Err("--fingers found no unarmed locomotion clips".into());
        }
    }
    let mut report = json!({});
    let mut failures = 0;
    let mut wrong = vec![];
    for c in &clips {
        if c.duration <= 0. {
            return Err(format!("{} has nonpositive duration", c.name).into());
        }
        let mut gates = Gates::new();
        let n = &c.name;
        if free(n) {
            gates.insert("fingers", gait::fingers(&sk, c));
        }
        if !args.fingers {
            let count = (c.duration * 240.)
                .round_ties_even()
                .to_u32()
                .ok_or("invalid duration")?
                .max(8);
            let poses: Vec<_> = (0..count)
                .map(|i| world(&sk, c, f64::from(i) * c.duration / f64::from(count)))
                .collect();
            let once = n.starts_with("turn_") || n.starts_with("regrip");
            let mut times: Vec<_> = c
                .tracks
                .iter()
                .flat_map(|t| t.keys.iter().map(|k| k.time))
                .collect();
            times.sort_by(f64::total_cmp);
            times.dedup();
            contact(&sk, c, &poses, &mut gates, once);
            smoothness(&sk, c, &times, &mut gates, once);
            gait::measure(&sk, c, &poses, &times, &mut gates)?;
            if n.starts_with("turn_") {
                gates.insert("turn", turn_gate(&sk, c, idle.as_ref())?);
            }
        }
        for (gate, (ok, detail)) in gates {
            println!(
                "{n:16} {gate:7} {}  {detail}",
                if ok { "PASS" } else { "FAIL" }
            );
            report[n][gate] = json!({"pass":ok,"detail":detail});
            if !ok {
                failures += 1;
            } else if args.calibrate {
                let expected = match n.as_str() {
                    "naive_walk" | "naive_walk_snap" => {
                        &["seam", "legs", "limits", "cross", "smooth"][..]
                    }
                    "naive_walk_open" | "turn_l_90" => &["legs", "limits", "cross", "smooth"],
                    _ => &["seam", "smooth"],
                };
                if !expected.contains(&gate) {
                    wrong.push(format!("{n}:{gate}"));
                }
            }
        }
    }
    write(&args.out, &report)?;
    if args.calibrate {
        if !wrong.is_empty() {
            return Err(format!("CALIBRATION FAIL: {}", wrong.join(", ")).into());
        }
        println!("CALIBRATION PASS: all faulty motions rejected");
    } else {
        println!(
            "{}: {failures} failing gates over {} clips; report {}",
            if failures == 0 { "PASS" } else { "FAIL" },
            clips.len(),
            args.out
        );
        if failures != 0 {
            return Err("locomotion gates failed".into());
        }
    }
    Ok(())
}
