use crate::{
    key,
    locomotion::DIRECTIONS,
    read,
    rig::{rounded, Set},
    write, Result, SKEL,
};
use serde_json::{json, Value};
use std::collections::HashMap;
#[derive(clap::Args)]
pub struct Options {
    /// Animator to update, retaining its document key.
    #[arg(long, default_value = "assets/anims/humanoid.anim")]
    out: String,
    /// Directory of locomotion and directional clip sets.
    #[arg(long, default_value = "assets/anims")]
    clips: String,
}
pub fn run(args: &Options) -> Result {
    let mut speeds = HashMap::new();
    for name in ["locomotion", "directional"] {
        let clips: Set = read(format!("{}/humanoid_{name}.clips", args.clips))?;
        for c in clips.clips {
            if c.extra.contains_key("velocity") {
                let speed = rounded(c.velocity().length(), 1e4);
                speeds.insert(c.name, speed);
            }
        }
    }
    let mut dirs = DIRECTIONS.to_vec();
    dirs.insert(9, ("l78", 78.75));
    dirs.insert(12, ("r78", -78.75));
    let gait = |prefix: &str| {
        let n = if speeds.contains_key(&format!("{prefix}_l67")) {
            dirs.len()
        } else {
            8
        };
        dirs[..n]
            .iter()
            .filter_map(|(suffix, a)| {
                let name = format!("{prefix}_{suffix}");
                speeds.get(&name).map(|speed| json!([a, speed, name]))
            })
            .collect::<Vec<_>>()
    };
    let mut doc: Value = serde_json::from_str(include_str!("animator.json"))?;
    doc["key"] = json!(key(&args.out)?);
    doc["skeleton"] = json!({"path":SKEL,"key":read::<Value>(SKEL)?["key"]});
    let base = &mut doc["base"]["directional"];
    let mut samples = vec![json!([0, 0, "idle"])];
    samples.extend(gait("walk"));
    samples.extend(gait("run"));
    samples.push(json!([
        0,
        speeds.get("sprint").ok_or("missing sprint speed")?,
        "sprint"
    ]));
    base["samples"] = Value::Array(samples);
    for (i, idle, prefix) in [
        (0, "aim_idle", "aim_walk"),
        (1, "crouch_idle", "crouch_walk"),
    ] {
        let mut samples = vec![json!([0, 0, idle])];
        samples.extend(gait(prefix));
        base["stances"][i]["samples"] = Value::Array(samples);
    }
    write(&args.out, &doc)
}
