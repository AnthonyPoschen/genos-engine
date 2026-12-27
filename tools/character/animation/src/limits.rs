use crate::{
    read,
    rig::{rot, Rig, Set},
    Result, SKEL,
};
use genos_character::joint_limits::decompose;
use std::collections::BTreeMap;
#[derive(clap::Args)]
pub struct Options {
    /// Clip sets (default all humanoid sets).
    files: Vec<String>,
    /// Merge tracks and solve shared turns again in memory.
    #[arg(long)]
    resplit: bool,
    /// Flag keys this many degrees past a limit.
    #[arg(long, default_value_t = 0.05)]
    slack: f64,
}
pub fn files(given: &[String]) -> Result<Vec<String>> {
    if !given.is_empty() {
        return Ok(given.to_vec());
    }
    let mut paths = vec![];
    for entry in std::fs::read_dir("assets/anims")? {
        let e = entry?;
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n.starts_with("humanoid") && n.ends_with(".clips") {
            paths.push(e.path().display().to_string());
        }
    }
    paths.sort();
    Ok(paths)
}
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(SKEL)?;
    let mut bad = 0;
    let mut left = 0_f64;
    for path in files(&args.files)? {
        let doc: Set = read(&path)?;
        if doc.extra.get("skeleton").is_none_or(|v| v["key"] != sk.key) {
            continue;
        }
        for mut clip in doc.clips {
            if args.resplit {
                sk.convert(&mut clip, false);
                let loss = sk.convert(&mut clip, true);
                if loss.values().any(|&v| v > 0.05) {
                    println!("LEFT {path}:{} {loss:?}", clip.name);
                    left = loss.values().copied().fold(left, f64::max);
                }
            }
            let mut worst = BTreeMap::new();
            for tr in &clip.tracks {
                let Some(b) = sk.bones.get(&tr.bone) else {
                    continue;
                };
                let Some(limit) = b.limit else { continue };
                for k in &tr.keys {
                    let e = limit.excess(decompose(rot(k.rotation), b.axes()));
                    if e > args.slack && worst.get(&tr.bone).is_none_or(|&(v, _)| e > v) {
                        worst.insert(&tr.bone, (e, k.time));
                    }
                }
            }
            if !worst.is_empty() {
                bad += worst.len();
                print!("{path}:{}", clip.name);
                for (bone, (e, t)) in worst {
                    let ms = clip
                        .extra
                        .get("model_space")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|v| v.iter().any(|x| x == bone));
                    print!(" {bone}{} {e:0.1}@{t:0.2}", if ms { "(ms)" } else { "" });
                }
                println!();
            }
        }
    }
    println!(
        "{} past-limit bones {bad}; worst left off {left:0.2} deg",
        if bad == 0 { "PASS" } else { "FAIL" }
    );
    if bad > 0 {
        return Err("clip limits exceeded".into());
    }
    Ok(())
}
