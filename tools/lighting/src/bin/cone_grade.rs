use genos_lighting_tools::{
    driver::{finish, num, Config, Driver},
    Result,
};
use serde_json::json;
fn run() -> Result<bool> {
    let mut cfg = Config::parse(
        include_str!("../../help/cone_grade.txt"),
        18782,
        "genos-debug/cone-grade",
        &[
            ("views", "hall,room-a,atrium,dark-corner"),
            ("width", "160"),
            ("spp", "16"),
            ("noise", "0.05"),
            ("seconds", "600"),
            ("block", "2"),
            ("limit", "0.10"),
        ],
    )?;
    cfg.settings["cone_cascades"] = json!("on");
    let mut results = json!({});
    let mut ok = true;
    let limit = cfg.num("limit")?;
    let mut ask = json!({"frames":2,"noise":cfg.num("noise")?});
    for key in ["width", "spp", "seconds", "block"] {
        ask[key] = json!(cfg[key].parse::<u32>()?);
    }
    for name in cfg["views"].split(',') {
        let scene = match name {
            "hall" | "room-a" => "lighting-stress",
            "atrium" | "dark-corner" => "sponza",
            _ => return Err(format!("unknown view {name}").into()),
        };
        let d = Driver::start(
            &cfg,
            &cfg.out.join(name),
            scene,
            &["--checkpoint", name],
            true,
            1800,
        )?;
        d.call("time", json!({"pause":true}))?;
        d.settle(2.)?;
        ask["prefix"] = json!("old");
        let old = d.call("compare", ask.clone())?;
        d.call("lighting.set_settings", cfg.settings.clone())?;
        d.ready(true)?;
        d.settle(2.)?;
        ask["prefix"] = json!("cone");
        let cone = d.call("compare", ask.clone())?;
        let pass = num(&cone, "mean_rel")? <= limit;
        ok &= pass;
        println!(
            "{} {name}: cone mean_rel {} bias {}, old mean_rel {} bias {}, limit {limit}",
            if pass { "PASS" } else { "FAIL" },
            cone["mean_rel"],
            cone["bias"],
            old["mean_rel"],
            old["bias"]
        );
        results[name] = json!({"old":old,"cone":cone});
        std::fs::write(
            cfg.out.join("grade.json"),
            serde_json::to_vec_pretty(&results)?,
        )?;
    }
    Ok(ok)
}
fn main() -> std::process::ExitCode {
    finish(include_str!("../../help/cone_grade.txt"), run, 2)
}
