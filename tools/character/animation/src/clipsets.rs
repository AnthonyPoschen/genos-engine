use crate::{
    read,
    rig::{euler, rot, round4, Clip, Rig},
    write, Result, SKEL,
};
use genos_character::joint_limits::{compose, decompose};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
#[derive(clap::Args)]
pub struct Options {
    /// Merge for authoring or split onto the real joints for playback.
    #[arg(value_parser=["merge","split"])]
    operation: String,
    /// Sets to update in place (default assets/anims/humanoid*.clips).
    files: Vec<String>,
    /// Skeleton defining share rules and limits.
    #[arg(long,default_value=SKEL)]
    skeleton: String,
}
fn anchors(doc: &Value) -> BTreeMap<String, BTreeSet<String>> {
    let mut model: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for layer in doc["layers"].as_array().into_iter().flatten() {
        let aim = &layer["aim"];
        let Some(anchor) = layer["anchor"]
            .as_str()
            .or_else(|| aim.is_object().then_some("chest"))
        else {
            continue;
        };
        let graph = layer["graph"]["states"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| &s["clip"]);
        let grid = aim["clips"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten();
        for name in graph
            .chain(grid)
            .chain([&aim["reference"]])
            .filter_map(Value::as_str)
        {
            model.entry(name.into()).or_default().insert(anchor.into());
        }
    }
    model
}
pub(super) fn hold(sk: &Rig, clip: &mut Clip) {
    let (mut count, mut worst, mut left) = (0, 0_f64, 0_f64);
    for tr in &mut clip.tracks {
        let Some(bone) = sk.bones.get(&tr.bone) else {
            continue;
        };
        let Some(limit) = bone.limit else { continue };
        for k in &mut tr.keys {
            let turn = decompose(rot(k.rotation), bone.axes());
            let e = limit.excess(turn);
            if e > 1. {
                left = left.max(e);
            } else if e > 0. {
                count += 1;
                worst = worst.max(e);
                k.rotation = round4(euler(compose(limit.clamp(turn), bone.axes())));
            }
        }
    }
    if count > 0 || left > 0. {
        println!("hold {}: {count} keys held on their limit (worst {worst:0.2} deg past); worst left past {left:0.2}",clip.name);
    }
}
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(&args.skeleton)?;
    if sk.order.len() == sk.bones.len() {
        return Err("the skeleton has no split bones".into());
    }
    let files = crate::limits::files(&args.files)?;
    let model = anchors(&read("assets/anims/humanoid.anim")?);
    let split = args.operation == "split";
    for path in files {
        let mut doc: Value = read(&path)?;
        if doc["skeleton"]["key"] != sk.key {
            continue;
        }
        let clips = doc["clips"].as_array_mut().ok_or("missing clips")?;
        for item in clips.iter_mut() {
            let mut clip: Clip = serde_json::from_value(item.clone())?;
            sk.convert(&mut clip, split);
            if split {
                if let Some(anchors) = model.get(&clip.name) {
                    item["model_space"] = json!(anchors);
                }
                hold(&sk, &mut clip);
            }
            item["tracks"] = json!(clip.tracks);
        }
        println!("{} {path} {}", args.operation, clips.len());
        write(path, &doc)?;
    }
    Ok(())
}
