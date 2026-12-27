use genos_lighting_tools::{
    driver::{finish, num, worst_flicker, Config, Driver, Grades},
    mean, number,
    voxels::{point, sample, Voxels},
    Result,
};
use serde_json::json;
use std::collections::BTreeMap;
const HELP: &str = include_str!("../../help/moving_lamp_gate.txt");
fn noise(v: &[f64]) -> f64 {
    let avg = mean(v);
    if avg <= 1e-6 || v.len() < 3 {
        return 0.;
    }
    let sum = v
        .windows(3)
        .map(|p| (p[0] - 2. * p[1] + p[2]).powi(2))
        .sum::<f64>();
    (sum / number(v.len() - 2) / 6.).sqrt() / avg
}
fn voxels(d: &Driver, g: &mut Grades) -> Result {
    let points = [
        [4.75, 0.25, 5.],
        [7.85, 1.5, 4.],
        [0.2, 0.3, 0.2],
        [4., 1.5, 0.15],
    ];
    let mut series = BTreeMap::<(usize, String), Vec<f64>>::new();
    d.paused(|| {
        for _ in 0..24 {
            d.call("scene.step", json!({"frames":4}))?;
            for (i, p) in points.iter().enumerate() {
                for (key, v) in sample(d, *p, 0.4)? {
                    series
                        .entry((i, key))
                        .or_default()
                        .push(mean(&point(&v["radiance"])?));
                }
            }
        }
        Ok(())
    })?;
    let mut values: Vec<_> = series
        .values()
        .filter(|v| v.len() == 24)
        .map(|v| noise(v))
        .collect();
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n < 20 {
        g.grade("room voxels", false, &format!("{n} read, need 20"));
        return Ok(());
    }
    let median = values[n / 2];
    let worst = values[n * 9 / 10];
    g.grade(
        "moving lamp median noise",
        median < 0.04,
        &format!("{median:.4} over {n} voxels (limit <0.04, broken 0.077)"),
    );
    g.grade(
        "moving lamp 90th percentile",
        worst < 0.08,
        &format!("{worst:.4} (limit <0.08, broken 0.141)"),
    );
    Ok(())
}
fn follows(d: &Driver, g: &mut Grades) -> Result {
    let lum = || {
        num(
            &d.call("capture.luminance", json!({"mode":"bounce"}))?,
            "luminance",
        )
    };
    let base = mean(&(0..4).map(|_| lum()).collect::<Result<Vec<_>>>()?);
    for i in 0..5 {
        d.call("lighting.light", json!({"index":i,"on":false}))?;
    }
    let seq = d.paused(|| {
        (0..60)
            .map(|_| {
                d.call("scene.step", json!({"frames":6}))?;
                lum()
            })
            .collect::<Result<Vec<_>>>()
    })?;
    let tail = (0..6)
        .map(|_| {
            d.wait(150)?;
            lum()
        })
        .collect::<Result<Vec<_>>>()?;
    let end = mean(&tail[2..]);
    for i in 0..5 {
        d.call("lighting.light", json!({"index":i,"reset":true}))?;
    }
    let diff = (end - base).abs();
    let step = diff / base.max(1e-6);
    let frames = seq
        .iter()
        .position(|v| (v - end).abs() <= 0.5 * diff)
        .map_or(999, |i| (i + 1) * 6);
    g.grade(
        "room bounce follows lamps going out",
        step > 0.08 && frames <= 240,
        &format!("halfway after {frames} frames, step {step:.2} (limit 240, broken 330)"),
    );
    Ok(())
}
fn leaks(d: &Driver, g: &mut Grades) -> Result {
    let mut seen = Voxels::new();
    let reply = d.paused(|| {
        d.wait(120)?;
        let reply = d.call("capture.luminance", json!({"mode":"full"}))?;
        for z in 0..=16 {
            for y in [0.1, 2.9] {
                seen.extend(sample(d, [7.85, y, f64::from(z) * 0.5], 0.4)?);
            }
        }
        Ok(reply)
    })?;
    let ratio = num(&reply, "max")? / num(&reply, "luminance")?.max(1e-6);
    g.grade(
        "room bright streak",
        ratio < 2.,
        &format!("{ratio:.2} times the mean (limit <2, broken 2.85)"),
    );
    let mut blue = 0f64;
    for v in seen.values() {
        let [r, _, b] = point(&v["radiance"])?;
        blue = blue.max(b / r.max(1e-6));
    }
    g.grade(
        "room wall voxels",
        seen.len() >= 20 && blue < 1.,
        &format!(
            "blue over red {blue:.2} over {} voxels (limit <1, broken 1.27)",
            seen.len()
        ),
    );
    Ok(())
}
fn run() -> Result<bool> {
    let cfg = Config::parse(
        HELP,
        18791,
        "genos-debug/moving-lamp-gate",
        &[("only", ""), ("size", "1280x720")],
    )?;
    let d = Driver::start(
        &cfg,
        &cfg.out,
        "lighting-stress",
        &["--preset", "high"],
        false,
        900,
    )?;
    let mut g = Grades::default();
    for name in ["leaks", "voxels", "flicker", "follows"] {
        if !(cfg.only(name) || cfg["only"].is_empty() && name != "leaks") {
            continue;
        }
        d.call("scene.time", json!({"pause":false}))?;
        d.call(
            "render.set_hdr_settings",
            json!({"exposure_mode":"fixed","ev100":-1.4}),
        )?;
        d.call(
            "scene.camera",
            json!({"position":[4.75393,1.7,7.51477],"yaw":0.0466,"pitch":-0.079}),
        )?;
        d.wait(400)?;
        match name {
            "leaks" => leaks(&d, &mut g)?,
            "voxels" => voxels(&d, &mut g)?,
            "follows" => follows(&d, &mut g)?,
            _ => {
                let reply = worst_flicker(&d)?;
                let share = num(&reply, "popped_share")?;
                g.grade(
                    "moving room bounce",
                    share < 0.0003,
                    &format!(
                        "popped share {share:.5}, mean step {} (limit <0.0003, broken 0.00075)",
                        reply["mean_delta"]
                    ),
                );
            }
        }
    }
    d.call("render.set_hdr_settings", json!({"exposure_mode":"auto"}))?;
    if g.total == 0 {
        return Err("no check ran".into());
    }
    Ok(g.result())
}
fn main() -> std::process::ExitCode {
    finish(HELP, run, 3)
}
