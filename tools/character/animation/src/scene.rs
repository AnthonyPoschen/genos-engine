use crate::{
    read,
    rig::{rounded, Set},
    write, Result,
};
use serde_json::{json, Value};
use std::collections::HashMap;
#[derive(clap::Args)]
pub struct Options {
    /// Directory with new humanoid clip sets.
    source: String,
    /// Temporary copy of the test animation directory.
    fixture: String,
    /// Production animator, or empty to derive speeds for the test animator.
    #[arg(default_value = "")]
    production: String,
}
pub fn run(args: &Options) -> Result {
    let path = |name: &str| format!("{}/test_humanoid_{name}.clips", args.fixture);
    let source = |name: &str| read::<Value>(format!("{}/humanoid_{name}.clips", args.source));
    let mut loco = source("locomotion")?;
    let dir = source("directional")?;
    let clips = loco["clips"].as_array_mut().ok_or("missing clips")?;
    if !clips.iter().any(|c| c["name"] == "aim_idle") {
        let old: Value = read(path("locomotion"))?;
        clips.extend(
            old["clips"]
                .as_array()
                .ok_or("missing fixture clips")?
                .iter()
                .filter(|c| c["name"] == "aim_idle")
                .cloned(),
        );
    }
    let file = format!("{}/test_humanoid.anim", args.fixture);
    let mut anim: Value = read(&file)?;
    if args.production.is_empty() {
        let mut speeds = HashMap::new();
        for set in [&loco, &dir] {
            for c in serde_json::from_value::<Set>(set.clone())?.clips {
                if c.extra.contains_key("velocity") {
                    let speed = rounded(c.velocity().length(), 1e4);
                    speeds.insert(c.name, speed);
                }
            }
        }
        for row in anim["base"]["directional"]["samples"]
            .as_array_mut()
            .ok_or("missing samples")?
        {
            if let Some(speed) = row[2].as_str().and_then(|n| speeds.get(n)) {
                row[1] = json!(speed);
            }
        }
    } else {
        let mut production: Value = read(&args.production)?;
        production["key"] = anim["key"].take();
        anim = production;
    }
    write(path("locomotion"), &loco)?;
    write(path("directional"), &dir)?;
    write(file, &anim)
}
