//! Check a mesh-workbench workspace and print what is wrong.
//!
//! `genos-meshcheck [--json] [--nanite] [--asset-role hero|prop|architecture|foliage]
//! [--triangle-budget N] [--texture-size PIXELS] [--uv-stretch LIMIT] [--density-ratio LIMIT]
//! [--pose-stretch LIMIT] [--pose-volume LIMIT] [--pose-twist LIMIT] DIR|project.json` reads the
//! workspace, runs every check and prints one line per check and one line per failure, or the whole
//! report as JSON. Exit 0 when nothing failed, 1 when a check failed, 2 on a usage or read error.

use std::process::ExitCode;

use genos_meshcheck::{load, run, AssetRole, Options};

const USAGE: &str = "\
usage: genos-meshcheck [--json] [--nanite] [--asset-role hero|prop|architecture|foliage] [--triangle-budget N] [--texture-size PIXELS] [--uv-stretch LIMIT] [--density-ratio LIMIT] [--pose-stretch LIMIT] [--pose-volume LIMIT] [--pose-twist LIMIT] DIR|project.json

options:
  --json                       print the full report as JSON
  --nanite                     run UE5 Nanite readiness checks (7 preparation rules + foliage checks)
  --asset-role ROLE            asset role for --nanite: hero, prop (default), architecture, foliage
  --triangle-budget N          LOD0 triangle budget
  --texture-size PIXELS        square texture side in pixels for texel density
  --uv-stretch LIMIT           UV stretch p95 limit (default 2.0)
  --density-ratio LIMIT        max texel density ratio between faces (default 3.0)
  --pose-stretch LIMIT         stress-pose edge stretch limit (default 1.5)
  --pose-volume LIMIT          stress-pose volume retention limit (default 0.5)
  --pose-twist LIMIT           stress-pose candy-wrapper twist limit (default 2.0)
  -h, --help                   show this help message";

fn main() -> ExitCode {
    match execute(std::env::args().skip(1).collect()) {
        Ok(failed) => ExitCode::from(u8::from(failed)),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn number<T: std::str::FromStr>(
    args: &mut impl Iterator<Item = String>,
    name: &str,
) -> Result<T, String> {
    let text = args
        .next()
        .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))?;
    text.parse()
        .map_err(|_| format!("{name} is not a number: {text}\n{USAGE}"))
}

fn execute(args: Vec<String>) -> Result<bool, String> {
    let mut options = Options::default();
    let mut json = false;
    let mut path = None;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--nanite" => options.nanite = true,
            "--asset-role" => {
                let text = it
                    .next()
                    .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))?;
                options.asset_role = text
                    .parse::<AssetRole>()
                    .map_err(|err| format!("{err}\n{USAGE}"))?;
            }
            "--triangle-budget" => options.triangle_budget = Some(number(&mut it, &arg)?),
            "--texture-size" => options.texture_size = Some(number(&mut it, &arg)?),
            "--uv-stretch" => options.uv_stretch_limit = number(&mut it, &arg)?,
            "--density-ratio" => options.density_ratio_limit = number(&mut it, &arg)?,
            "--pose-stretch" => options.pose_stretch_limit = number(&mut it, &arg)?,
            "--pose-volume" => options.pose_volume_limit = number(&mut it, &arg)?,
            "--pose-twist" => options.pose_twist_limit = number(&mut it, &arg)?,
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(false);
            }
            flag if flag.starts_with("--") => {
                return Err(format!("unknown option {flag}\n{USAGE}"))
            }
            _ if path.is_none() => path = Some(arg),
            _ => return Err(USAGE.to_owned()),
        }
    }
    let path = path.ok_or_else(|| USAGE.to_owned())?;
    let report = run(&load(std::path::Path::new(&path))?, &options);
    if json {
        println!("{}", genos_json::encode(&report.to_json()));
    } else {
        println!("{}", report.summary());
    }
    Ok(!report.failures.is_empty())
}
