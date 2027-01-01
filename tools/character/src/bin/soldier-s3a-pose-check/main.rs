mod measure;
use clap::Parser;
use genos_character::poses as plan;
use genos_character::{
    geometry::mean,
    layer_gaps::{load, Mesh},
    skin::FINGERS,
    Result, Vec3,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    process::{Command, ExitCode},
};
#[derive(Parser)]
/// Sample the five S3a stress poses and check band volume and cross-sections.
struct Args {
    doc: PathBuf,
    skeleton: PathBuf,
    #[arg(long, default_value = "target/release/examples/mesh_do")]
    mesh_do: PathBuf,
    #[arg(long, default_value = "genos-debug/soldier/s3a/poses")]
    out: PathBuf,
    #[arg(long, default_value_t = 0.05)]
    limit: f64,
    #[arg(long)]
    no_renders: bool,
}
fn run(args: &Args, commands: &[Value], save: bool) -> Result<Vec<Value>> {
    let path = args.out.join(if save {
        "pose_commands.json"
    } else {
        "pose_renders.json"
    });
    fs::write(&path, serde_json::to_vec(commands)?)?;
    let output = Command::new(&args.mesh_do)
        .arg(args.out.join("posed.gmesh"))
        .arg(path)
        .arg(if save { "--full" } else { "--no-save" })
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string().into());
    }
    if !save {
        return Ok(vec![]);
    }
    let doc = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter::<Value>()
        .next()
        .ok_or("empty reply")??;
    Ok(doc["replies"]
        .as_array()
        .ok_or("missing replies")?
        .iter()
        .filter(|r| r["vertices"].is_array())
        .cloned()
        .collect())
}
fn render(args: &Args, bones: &[Value], names: &[String], samples: &[Value]) -> Result<()> {
    let views: Value = serde_json::from_str(include_str!("../../../soldier_s3a/pose_views.json"))?;
    let mut commands = vec![];
    for (name, sample) in names.iter().zip(samples) {
        for view in views[name].as_array().ok_or("missing view")? {
            let (tag, yaw, at, extent): (String, i32, Vec<String>, f64) =
                serde_json::from_value(view.clone())?;
            let mut points = vec![];
            for bone in at {
                let found = sample["bones"]
                    .as_array()
                    .ok_or("missing joints")?
                    .iter()
                    .find(|v| v["name"] == bone)
                    .ok_or("missing bone")?;
                points.push(serde_json::from_value(found["position"].clone())?);
            }
            let mut cmd = json!({"command":"render_view","clip":name,"time":0,"size":900,"center":mean(&points),"extent":extent,"bones":true,"png":args.out.join(format!("{name}_{tag}.png")),"yaw":yaw});
            if yaw == -1 {
                cmd["yaw"] = json!(0);
                cmd["pitch"] = json!(89);
            }
            if name == "pose_fist" || tag.starts_with("forearm") {
                cmd["part"] = if name == "pose_fist" {
                    json!("hand_l")
                } else {
                    json!(["arm_l", "hand_l"])
                };
                cmd["bones"] = json!(bones
                    .iter()
                    .filter_map(|b| b["name"].as_str())
                    .filter(|n| n.ends_with("_l")
                        && (n.starts_with("hand")
                            || n.starts_with("forearm")
                            || FINGERS.iter().any(|f| n.starts_with(f))))
                    .collect::<Vec<_>>());
            }
            commands.push(cmd);
        }
    }
    run(args, &commands, false)?;
    Ok(())
}
fn check(mesh: &Mesh, name: &str, sample: &Value, limit: f64, report: &mut Value) -> Result<bool> {
    let mut posed = mesh.pos.clone();
    for row in sample["vertices"].as_array().ok_or("missing vertices")? {
        let (id, point) = if row.is_object() {
            (&row["id"], row["position"].clone())
        } else {
            (&row[0], json!([row[1], row[2], row[3]]))
        };
        posed[mesh.index[&id.as_u64().ok_or("vertex id")?]] = serde_json::from_value(point)?;
    }
    let mut ok = true;
    for band in measure::bands(name) {
        for side in ["l", "r"] {
            let rings = measure::rings(mesh, band.part, side)?;
            let keep = rings
                .get(band.span.0..=band.span.1)
                .ok_or("short band")?
                .iter()
                .flatten()
                .copied()
                .collect();
            let volume = measure::volume(&mesh.faces, &posed, &keep)?
                / measure::volume(&mesh.faces, &mesh.pos, &keep)?;
            let areas: Vec<_> = band
                .checked
                .iter()
                .map(|&k| {
                    let area =
                        |pts: &[Vec3]| measure::area(&mesh.faces, pts, &rings[k], &rings[k + 1]);
                    area(&posed) / area(&mesh.pos)
                })
                .collect();
            let worst = areas.iter().copied().fold(f64::INFINITY, f64::min);
            let best = areas.iter().copied().fold(0., f64::max);
            let good = volume >= 1. - limit && worst >= 1. - limit;
            ok &= good;
            let label = band.label;
            report[format!("{name}/{label}_{side}")] = json!({"volume":volume,"areas":areas});
            println!(
                "{} {name} {label}_{side}: volume {:.1} %, cross-sections {:.1} to {:.1} % of rest",
                if good { "PASS" } else { "FAIL" },
                volume * 100.,
                worst * 100.,
                best * 100.
            );
        }
    }
    Ok(ok)
}
fn main() -> Result<ExitCode> {
    let args = Args::parse();
    fs::create_dir_all(&args.out)?;
    let skeleton: Value = serde_json::from_slice(&fs::read(&args.skeleton)?)?;
    let bones = skeleton["bones"].as_array().ok_or("missing bones")?;
    fs::copy(&args.doc, args.out.join("posed.gmesh"))?;
    let mut commands = plan::commands(bones)?;
    let names: Vec<_> = commands
        .iter()
        .filter_map(|c| c["name"].as_str().map(str::to_owned))
        .collect();
    let path = args.out.join("posed.json");
    commands.push(json!({"command":"save","path":path}));
    commands.extend(
        names
            .iter()
            .map(|name| json!({"command":"sample_clip","name":name,"time":0})),
    );
    let samples = run(&args, &commands, true)?;
    let mesh = load(&path);
    fs::remove_file(path)?;
    let mesh = mesh?;
    if samples.len() != names.len() {
        return Err("missing pose samples".into());
    }
    if !args.no_renders {
        render(&args, bones, &names, &samples)?;
    }
    let mut report = json!({});
    let mut ok = true;
    for (name, sample) in names.iter().zip(&samples) {
        ok &= check(&mesh, name, sample, args.limit, &mut report)?;
    }
    fs::write(
        args.out.join("pose_check.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    println!("renders and report: {}", args.out.display());
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
