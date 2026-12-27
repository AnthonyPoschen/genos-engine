//! Measure an elbow or knee in native poses. Print JSON and exit 1 on missed limits or 2 on invalid input.
use clap::Parser;
use genos_character::{
    document,
    human_bend::{measure_bend, Bend},
    Result,
};
use serde_json::{json, Value};
use std::{path::PathBuf, process::ExitCode};

fn finite(text: &str) -> std::result::Result<f64, String> {
    let v: f64 = text.parse().map_err(|_| "Expected a number")?;
    if !v.is_finite() {
        return Err("Expected a finite number".into());
    }
    Ok(v)
}
#[derive(Parser)]
#[command(about)]
struct Args {
    /// Native .gmesh or JSON mesh document
    document: PathBuf,
    /// Optional external `mesh_do` executable instead of the linked kernel
    #[arg(long)]
    mesh_do: Option<PathBuf>,
    /// Sample this external .clips file instead of inline clips
    #[arg(long)]
    clips: Option<PathBuf>,
    /// Clip name
    #[arg(long)]
    clip: String,
    /// Seconds into clip, repeat for each sample
    #[arg(long,required=true,value_parser=finite)]
    time: Vec<f64>,
    #[command(flatten)]
    bend: Bend,
    /// Minimum continuous near-contact length on the centre section
    #[arg(long,value_parser=finite)]
    min_run_mm: Option<f64>,
    /// Minimum signed gap on the grid (negative means crossing)
    #[arg(long,value_parser=finite,allow_negative_numbers=true)]
    min_gap_mm: Option<f64>,
    /// Maximum angle between adjacent face normals
    #[arg(long,value_parser=finite)]
    max_fold_deg: Option<f64>,
}
fn run(args: &Args) -> Result<ExitCode> {
    if !args.document.is_file() {
        return Err(format!("Missing document {}", args.document.display()).into());
    }
    let mut commands = Vec::new();
    if let Some(path) = &args.clips {
        let file: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let matches = file["clips"]
            .as_array()
            .ok_or("Missing clips")?
            .iter()
            .filter(|c| c["name"] == args.clip)
            .collect::<Vec<_>>();
        let [clip] = matches.as_slice() else {
            return Err(format!(
                "Expected one clip named {} in {}",
                args.clip,
                path.display()
            )
            .into());
        };
        commands.push(json!({"command":"set_clip","name":args.clip,"tracks":clip["tracks"],"duration":clip["duration"]}));
    }
    let temp = tempfile::tempdir()?;
    let path = temp
        .path()
        .join(args.document.file_name().ok_or("Invalid path")?)
        .with_extension("json");
    commands.push(json!({"command":"save","path":path}));
    let first = commands.len();
    commands.extend(
        args.time
            .iter()
            .map(|t| json!({"command":"sample_clip","name":args.clip,"time":t})),
    );
    let replies = document::batch(&args.document, &commands, args.mesh_do.as_deref())?;
    let doc: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let mut reports = vec![];
    let mut failed = false;
    for (time, sample) in args.time.iter().zip(&replies[first..]) {
        if !(0.0..=sample["duration"].as_f64().ok_or("Missing clip duration")?).contains(time) {
            return Err(format!("Time {time} outside {}", args.clip).into());
        }
        let mut row = measure_bend(&doc["mesh"], sample, &args.bend)?;
        let mut failures = vec![];
        for (key, min) in [
            ("center_run_mm", args.min_run_mm),
            ("min_gap_mm", args.min_gap_mm),
        ] {
            if let Some(limit) = min {
                match row[key].as_f64() {
                    None => failures.push("No opposing surfaces in the sampled grid".to_owned()),
                    Some(v) if v < limit => failures.push(format!("{key} below {limit}")),
                    _ => {}
                }
            }
        }
        if let Some(limit) = args.max_fold_deg {
            if row["max_fold_deg"].as_f64().ok_or("Missing angle")? > limit {
                failures.push(format!("max_fold_deg above {limit}"));
            }
        }
        failed |= !failures.is_empty();
        row["failures"] = json!(failures);
        reports.push(row);
    }
    println!("{}", serde_json::to_string_pretty(&reports)?);
    Ok(ExitCode::from(u8::from(failed)))
}
fn main() -> ExitCode {
    run(&Args::parse()).unwrap_or_else(|e| {
        eprintln!("{e}");
        ExitCode::from(2)
    })
}
