use clap::Parser;
use genos_character::Result;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
/// Generate the S3a skeleton or inspection command list.
#[derive(Parser)]
struct Args {
    /// Add bones or produce render views
    #[arg(value_parser=["bones","renders"])]
    what: String,
    /// Skeleton file or PNG folder
    src: PathBuf,
    /// Output list JSON
    out: PathBuf,
    /// Pose from a clip
    #[arg(long)]
    clip: Option<String>,
    /// Time within the clip in seconds
    #[arg(long, default_value_t = 0.)]
    time: f64,
    /// PNG name prefix
    #[arg(long, default_value = "skel_")]
    tag: String,
    /// Comma-separated view names
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
}
fn main() -> Result<()> {
    let args = Args::parse();
    let mut commands = vec![];
    if args.what == "bones" {
        let doc: Value = serde_json::from_slice(&fs::read(&args.src)?)?;
        for bone in doc["bones"].as_array().ok_or("missing bones")? {
            commands.push(json!({"command":"add_bone","name":bone["name"],"parent":bone["parent"],"position":bone["position"],"tail":bone["tail"],"dqs_blend":1}));
        }
    } else {
        let views: Vec<(String, Value)> =
            serde_json::from_str(include_str!("../../soldier_s3a/views.json"))?;
        for (name, mut view) in views {
            if !args.only.is_empty() && !args.only.contains(&name) {
                continue;
            }
            view["command"] = json!("render_view");
            view["size"] = json!(1024);
            view["bones"] = json!(true);
            view["png"] = json!(args.src.join(format!("{}{name}.png", args.tag)));
            if let Some(side) = name.strip_prefix("hand_").and_then(|s| s.chars().next()) {
                let mut names: Vec<_> = ["thumb", "index", "middle", "ring", "pinky"]
                    .iter()
                    .flat_map(|f| (1..=3).map(move |n| format!("{f}_{n}_{side}")))
                    .collect();
                names.extend([format!("hand_{side}"), format!("forearm_twist_{side}")]);
                if side == 'r' {
                    names.push("weapon".into());
                }
                view["bones"] = json!(names);
            }
            if let Some(clip) = &args.clip {
                view["clip"] = json!(clip);
                view["time"] = json!(args.time);
            }
            commands.push(view);
        }
    }
    fs::write(&args.out, serde_json::to_vec_pretty(&commands)?)?;
    println!("{} commands -> {}", commands.len(), args.out.display());
    Ok(())
}
