use clap::Parser;
use genos_character::{document::batch, Result};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    process::{Command, ExitCode},
};
/// Check continuous surfaces, mounting contacts and reference credits.
#[derive(Parser)]
struct Args {
    /// Native JSON or .gmesh
    document: PathBuf,
    /// Use an external `mesh_do` instead of the linked kernel
    #[arg(long)]
    mesh_do: Option<PathBuf>,
    /// Continuous surface including its descendants (repeatable)
    #[arg(long, required = true)]
    surface: Vec<String>,
    /// Detached child to exclude when checking one surface
    #[arg(long)]
    separate: Vec<String>,
    /// Mounting contact PART,...:UNDER,... (repeatable)
    #[arg(long, requires = "max_gap_mm")]
    contact: Vec<String>,
    /// Maximum permitted contact gap in millimetres
    #[arg(long)]
    max_gap_mm: Option<f64>,
    /// Require credited, consistent front and side references
    #[arg(long)]
    references: bool,
}
fn commands(args: &Args) -> Result<Vec<Value>> {
    if !args.separate.is_empty() && args.surface.len() != 1 {
        return Err("--separate needs one surface".into());
    }
    let mut cmds: Vec<_> = args
        .surface
        .iter()
        .map(|part| json!({"command":"evaluate","body":part,"separate":args.separate}))
        .collect();
    for contact in &args.contact {
        let (outer, inner) = contact.split_once(':').ok_or("expected PART:UNDER")?;
        let parts: Vec<_> = outer.split(',').collect();
        let under: Vec<_> = inner.split(',').collect();
        if parts.contains(&"") || under.contains(&"") {
            return Err("empty part name".into());
        }
        cmds.push(json!({"command":"contact_check","parts":parts,"under":under}));
    }
    if args.references {
        cmds.push(json!({"command":"reference_check"}));
    }
    Ok(cmds)
}
fn check(args: &Args) -> Result<bool> {
    let limit = args.max_gap_mm.unwrap_or_default();
    if !limit.is_finite() || limit < 0. {
        return Err("invalid maximum gap".into());
    }
    let hash = Command::new("sha256sum")
        .arg("--")
        .arg(&args.document)
        .output()?;
    if !hash.status.success() {
        return Err("cannot read document".into());
    }
    let cmds = commands(args)?;
    let replies = batch(&args.document, &cmds, args.mesh_do.as_deref())?;
    let mut pass = true;
    for (cmd, row) in cmds.iter().zip(replies) {
        match cmd["command"].as_str() {
            Some("evaluate") => {
                let b = &row["body"];
                println!(
                    "{}  islands {}  folds {}  degenerate {}  slivers {:.2}%",
                    b["part"],
                    b["skin_islands"],
                    b["folds"],
                    b["degenerate"],
                    100. * b["sliver_fraction"].as_f64().ok_or("missing fraction")?
                );
                if row["ok"] != true || b["faces"].as_u64().unwrap_or_default() == 0 {
                    pass = false;
                    println!("{}", row["failures"]);
                }
            }
            Some("contact_check") => {
                let names = cmd["parts"].as_array().ok_or("no parts")?;
                let parts = row["parts"]
                    .as_array()
                    .filter(|p| p.len() == names.len())
                    .ok_or("incomplete contact report")?;
                for (name, part) in names.iter().zip(parts) {
                    let gap = part["max_gap"].as_f64().ok_or("invalid gap")? * 1000.;
                    if name != &part["part"] || !gap.is_finite() {
                        return Err("invalid contact result".into());
                    }
                    println!(
                        "{name} on {}  judged {}  inside {}  max {gap:.3} mm",
                        cmd["under"], part["judged"], part["inside"]
                    );
                    pass &= part["judged"].as_u64().unwrap_or_default() > 0
                        && part["inside"] == 0
                        && gap <= limit;
                }
            }
            _ => {
                let refs = row["references"].as_array().ok_or("missing references")?;
                let views: BTreeSet<_> = refs
                    .iter()
                    .filter(|r| {
                        ["source", "licence"]
                            .iter()
                            .all(|s| r[s].as_str().is_some_and(|v| !v.trim().is_empty()))
                    })
                    .filter_map(|r| r["view"].as_str())
                    .collect();
                println!("credited views {views:?} {}", row["problems"]);
                pass &=
                    row["consistent"] == true && views.contains("front") && views.contains("side");
            }
        }
    }
    println!(
        "{} {} {}",
        if pass { "PASS" } else { "FAIL" },
        args.document.display(),
        String::from_utf8_lossy(&hash.stdout)
            .get(..12)
            .ok_or("short digest")?
    );
    Ok(pass)
}
fn main() -> ExitCode {
    match check(&Args::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("ERROR {e}");
            ExitCode::from(3)
        }
    }
}
