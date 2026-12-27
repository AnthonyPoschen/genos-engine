use genos_lighting_tools::{
    driver::{finish, num, pose, worst_flicker, Config, Driver, Grades},
    number,
    voxels::{sky, walk, Walk},
    Result,
};
use serde_json::{json, Value};
const HELP: &str = include_str!("../../help/sponza_gate.txt");
fn camera(d: &Driver, text: &str) -> Result<Value> {
    let pose = pose(text)?;
    d.call("scene.camera", pose.clone())?;
    d.call("scene.wait_settled", json!({"timeout_frames":900}))?;
    Ok(pose)
}
fn jump(d: &Driver, name: &str) -> Result {
    d.call("scene.jump_checkpoint", json!({"name":name}))?;
    Ok(())
}
fn exposure(d: &Driver, g: &mut Grades) -> Result {
    let read = || num(&d.get("render.get_hdr")?, "exposure");
    jump(d, "dark-corner")?;
    d.call("scene.wait_settled", json!({"timeout_frames":900}))?;
    d.wait(120)?;
    let (before, values) = d.paused(|| {
        let before = read()?;
        jump(d, "atrium")?;
        let values = (0..20)
            .map(|_| {
                d.call("scene.step", json!({"frames":2}))?;
                read()
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((before, values))
    })?;
    d.wait(240)?;
    let settled = read()?;
    let first = values[0] / before.max(1e-6);
    let gap = (values[19] - settled).abs();
    g.grade("exposure across checkpoint jump",first>=0.75&&gap<=(before-settled).abs()+0.01,&format!("first {first:.2} of previous, error {gap:.3} (limit >=0.75 and approaching target, broken 0.25)"));
    Ok(())
}
fn lamp(d: &Driver, g: &mut Grades) -> Result {
    d.call(
        "render.set_hdr_settings",
        json!({"exposure_mode":"fixed","ev100":0}),
    )?;
    jump(d, "atrium")?;
    d.call("capture.view", json!({"mode":"bounce"}))?;
    d.wait(300)?;
    let lum = || num(&d.get("capture.luminance")?, "luminance");
    let base = lum()?;
    let seq = d.paused(|| {
        d.call("lighting.light", json!({"index":1,"position":[4,6,-0.4]}))?;
        (0..30)
            .map(|_| {
                d.call("scene.step", json!({"frames":3}))?;
                lum()
            })
            .collect::<Result<Vec<_>>>()
    })?;
    d.wait(600)?;
    let end = lum()?;
    d.call("lighting.light", json!({"index":1,"reset":true}))?;
    d.call("capture.view", json!({"mode":"full"}))?;
    d.call("render.set_hdr_settings", json!({"exposure_mode":"auto"}))?;
    let diff = (end - base).abs();
    let step = diff / base.max(1e-6);
    let frames = seq
        .iter()
        .position(|v| (v - end).abs() <= 0.1 * diff + 1e-4)
        .map_or(999, |i| (i + 1) * 3);
    g.grade(
        "bounce follows a moved lamp",
        step > 0.1 && frames <= 30,
        &format!("within a tenth after {frames} frames, step {step:.2} (limit 30, broken 69)"),
    );
    Ok(())
}
fn colour(d: &Driver, g: &mut Grades) -> Result {
    for (place, limit, broken) in [("atrium", 0.03, 0.054), ("dark-corner", 0.02, 1.)] {
        jump(d, place)?;
        d.wait(30)?;
        let mut params = json!({"mode":"albedo"});
        if place == "dark-corner" {
            params["region"] = json!([0.3, 0.75, 0.6, 0.25]);
        }
        let share = num(&d.call("capture.luminance", params)?, "black_share")?;
        g.grade(
            place,
            share < limit,
            &format!("black share {share:.4} (limit <{limit}, broken {broken})"),
        );
    }
    Ok(())
}
fn still(d: &Driver, g: &mut Grades) -> Result {
    for (place, limit, before) in [
        ("atrium", 0.004, "0.001 to 0.009"),
        ("dark-corner", 0.01, "0.03 to 0.11"),
        ("curtains", 0.02, "0.10 to 0.30"),
    ] {
        d.call("render.set_hdr_settings", json!({"exposure_mode":"auto"}))?;
        jump(d, place)?;
        d.wait(240)?;
        d.call(
            "render.set_hdr_settings",
            json!({"exposure_mode":"fixed","ev100":d.get("render.get_hdr")?["ev100"]}),
        )?;
        d.wait(60)?;
        let worst = num(&worst_flicker(d)?, "popped_share")?;
        d.call("render.set_hdr_settings", json!({"exposure_mode":"auto"}))?;
        g.grade(
            place,
            worst < limit,
            &format!("still bounce popped share {worst:.4} (limit <{limit}, broken {before})"),
        );
    }
    Ok(())
}
fn pan(d: &Driver, g: &mut Grades) -> Result {
    let cam = camera(d, "-6.47298,1.8,0.14095,-1.5312,-0.03")?;
    let c = d.paused(|| {
        walk(
            d,
            &cam,
            &Walk {
                label: None,
                mode: "yaw",
                step: 0.006,
                probe: None,
            },
        )
    })?;
    if c.kept == 0 {
        g.grade("pan", false, "no voxels read");
        return Ok(());
    }
    let seated = number(c.seated) / number(c.kept);
    let changed = number(c.big) / number(c.kept);
    g.grade(
        "pan seats",
        seated > 0.95,
        &format!("{seated:.3} (limit >0.95, broken 0.095)"),
    );
    g.grade(
        "pan light",
        changed < 0.04,
        &format!("{changed:.3} (limit <0.04, broken 0.17)"),
    );
    Ok(())
}
fn check(d: &Driver, g: &mut Grades, name: &str) -> Result {
    match name {
        "leaf-holes" => {
            camera(d, "-11.6,1.6,-0.4,0.38051,-0.45979")?;
            let max = num(
                &d.call("capture.luminance", json!({"mode":"normal"}))?,
                "max",
            )?;
            g.grade(
                name,
                max < 0.97,
                &format!("normal view max {max:.3} (limit <0.97, broken 1.000)"),
            );
        }
        "colour" => colour(d, g)?,
        "still" => still(d, g)?,
        "pan" => pan(d, g)?,
        "sky" => {
            for (text, before) in [
                ("11.79419,6.53626,0.32577,-0.3132,-0.222", "0.180"),
                ("10.69568,6.61347,-3.47993,-1.1412,-0.28", "0.112"),
                ("8,1.5,3.5,2.356,-0.1", "cool patches"),
            ] {
                let (n, total, share) = sky(d, &camera(d, text)?)?;
                g.grade(
                    name,
                    total > 100 && share < 0.02,
                    &format!("{text}: {n} of {total} ({share:.3}, limit <0.02, broken {before})"),
                );
            }
        }
        "void" => {
            camera(d, "13.63523,10.04472,-7.5,4.2438,-0.441")?;
            let share = num(
                &d.call("capture.luminance", json!({"mode":"full"}))?,
                "black_share",
            )?;
            g.grade(
                name,
                share > 0.4,
                &format!("black share {share:.3} (limit >0.4, broken 0)"),
            );
        }
        "reference" => {
            jump(d, "atrium")?;
            d.call("scene.wait_settled", json!({"timeout_frames":900}))?;
            let r = d.paused(|| {
                d.call(
                    "capture.compare",
                    json!({"prefix":"gate-atrium","seconds":120,"width":320,"height":180}),
                )
            })?;
            g.grade(
                name,
                num(&r, "coverage")? > 0.9 && num(&r, "mean_rel")? < 0.25,
                &format!(
                    "error {}, coverage {} (limit <0.25, broken 0.38)",
                    r["mean_rel"], r["coverage"]
                ),
            );
        }
        "lamp" => lamp(d, g)?,
        "jump" => exposure(d, g)?,
        _ => return Err("unknown check".into()),
    }
    Ok(())
}
fn run() -> Result<bool> {
    let cfg = Config::parse(HELP, 18790, "genos-debug/sponza-gate", &[("only", "")])?;
    let d = Driver::start(
        &cfg,
        &cfg.out,
        "sponza",
        &["--checkpoint", "atrium", "--preset", "high"],
        false,
        900,
    )?;
    let mut grades = Grades::default();
    for name in [
        "leaf-holes",
        "colour",
        "still",
        "pan",
        "sky",
        "void",
        "lamp",
        "jump",
        "reference",
    ] {
        if !cfg["only"].is_empty() && !cfg.only(name)
            || name == "reference" && !cfg.values.contains_key("reference")
        {
            continue;
        }
        if let Err(e) = check(&d, &mut grades, name) {
            grades.grade(name, false, &e.to_string());
        }
    }
    Ok(grades.result())
}
fn main() -> std::process::ExitCode {
    finish(HELP, run, 3)
}
