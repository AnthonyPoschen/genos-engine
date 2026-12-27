use genos_lighting_tools::{
    driver::{finish, list, pose, Config, Driver},
    number, Result,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
fn captures(cfg: &Config, d: &Driver) -> Result<Vec<Value>> {
    for mode in &cfg.captures {
        println!(
            "{}",
            d.call("capture", json!({"path":format!("{mode}.png"),"mode":mode}))?
        );
    }
    let mut picks = vec![];
    for pair in &cfg.picks {
        let (x, y) = pair.split_once(',').ok_or("--pick requires x,y")?;
        let mut p = json!({"x":x.parse::<u32>()?,"y":y.parse::<u32>()?});
        let mut reply = d.call("cone_pick", p.clone())?;
        for _ in 0..10 {
            if reply["pending"] != true {
                break;
            }
            d.wait(2)?;
            reply = d.call("cone_pick", p.clone())?;
        }
        p["pick"] = reply;
        println!("{p:#}");
        picks.push(p);
    }
    for view in &cfg.views {
        d.call("lighting.set_settings", json!({"cone_cascades.view":view}))?;
        d.wait(4)?;
        println!(
            "{}",
            d.call(
                "capture",
                json!({"path":format!("view-{view}.png"),"mode":"full"})
            )?
        );
    }
    Ok(picks)
}
fn run() -> Result<bool> {
    let cfg = Config::parse(
        include_str!("../../help/cone_view.txt"),
        18797,
        "genos-debug/cone-view",
        &[
            ("scene", "sponza"),
            ("pose", "11.35,1.8,-0.98,-1.435,0"),
            ("size", "1920x1080"),
            ("sun", "on"),
            ("cone", "on"),
            ("ev", ""),
            ("settle", "3"),
            ("samples", "20"),
            ("frames", "120"),
        ],
    )?;
    let d = Driver::start(&cfg, &cfg.out, &cfg["scene"], &[], true, 300)?;
    d.call("time", json!({"pause":true}))?;
    d.call("camera", pose(&cfg["pose"])?)?;
    if &cfg["sun"] == "off" {
        for (i, l) in list(&d.get("lights")?)?.iter().enumerate() {
            if l["directional"] == true {
                d.call("light", json!({"index":i,"on":false}))?;
            }
        }
    }
    if !cfg["ev"].is_empty() {
        d.call(
            "set_hdr_settings",
            json!({"exposure_mode":"fixed","ev100":&cfg["ev"]}),
        )?;
    }
    let mut settings = cfg.settings.clone();
    settings["cone_cascades"] = json!(&cfg["cone"]);
    d.call("lighting.set_settings", settings)?;
    if &cfg["cone"] == "on" {
        d.ready(true)?;
    }
    d.settle(cfg.num("settle")?)?;
    let samples = cfg["samples"].parse::<usize>()?;
    let mut sums = BTreeMap::<String, f64>::new();
    for _ in 0..samples {
        d.wait(2)?;
        if let Some(pass) = d.get("cone_stats")?["pass_ms"].as_object() {
            for (k, v) in pass {
                *sums.entry(k.clone()).or_default() +=
                    v.as_f64().ok_or("numeric pass_ms")? / number(samples);
            }
        }
    }
    let stats = d.get("cone_stats")?;
    let frames = cfg["frames"].parse::<u32>()?;
    d.wait(frames)?;
    let timing = d.call("timing", json!({"frames":frames}))?;
    let mut result = json!({"args":cfg.values,"sets":cfg.settings,"pass_ms":sums,"timing":timing,"cascades":stats["cascades"],"field":stats["field"]});
    println!(
        "{result:#}\nmap tiles asked {} traced {}, ev100 {}",
        stats["map_tiles_asked"],
        stats["map_tiles_traced"],
        d.get("get_hdr")?["ev100"]
    );
    result["picks"] = json!(captures(&cfg, &d)?);
    d.save("view.json", &result)?;
    Ok(true)
}
fn main() -> std::process::ExitCode {
    finish(include_str!("../../help/cone_view.txt"), run, 2)
}
