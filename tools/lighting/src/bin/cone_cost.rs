use genos_lighting_tools::{
    driver::{finish, view, Config, Driver},
    Result,
};
use serde_json::json;
use std::time::Instant;
fn run() -> Result<bool> {
    let mut cfg = Config::parse(
        include_str!("../../help/cone_cost.txt"),
        18799,
        "",
        &[
            ("pose", ""),
            ("view", "hall"),
            ("size", "1280x720"),
            ("frames", "120"),
        ],
    )?;
    let (scene, camera, out) = view(&cfg, "cone-cost")?;
    let d = Driver::start(&cfg, &out, scene, &[], true, 300)?;
    let frames = cfg["frames"].parse::<u32>()?;
    let timed = || {
        d.wait(frames)?;
        d.call("timing", json!({"frames":frames}))
    };
    d.call("time", json!({"pause":true}))?;
    d.call("camera", camera)?;
    d.call("wait_settled", json!({"timeout_frames":900}))?;
    let old = timed()?;
    cfg.settings["cone_cascades"] = json!("on");
    d.call("lighting.set_settings", cfg.settings.clone())?;
    let switched = Instant::now();
    d.ready(false)?;
    let ready = switched.elapsed().as_secs_f64();
    d.ready(true)?;
    let full = switched.elapsed().as_secs_f64();
    d.wait(5)?;
    let cone = timed()?;
    let stats = d.get("cone_stats")?;
    let result = json!({"view":&cfg["view"],"size":&cfg["size"],"old":old,"cone":cone,"cone_stats":stats["cascades"],"ready_seconds":ready,"full_seconds":full});
    d.save("cost.json", &result)?;
    println!("{result:#}\nfield: {}", stats["field"]);
    Ok(true)
}
fn main() -> std::process::ExitCode {
    finish(include_str!("../../help/cone_cost.txt"), run, 2)
}
