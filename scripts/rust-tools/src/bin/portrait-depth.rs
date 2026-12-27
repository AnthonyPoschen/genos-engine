//! Compare the front and profile registrations with native mesh probe replies.
use genos_tools::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    env, fs,
    process::{Command, Stdio},
};
#[derive(Deserialize)]
struct Front {
    centre_u: f64,
    eye_v: f64,
    px_per_mm: f64,
}
#[derive(Deserialize)]
struct Side {
    ear_u: f64,
    eye_v: f64,
    px_per_mm: f64,
    facing: String,
}
#[derive(Deserialize)]
struct Registration {
    front: Front,
    side: Side,
    eye_height_mm: f64,
    ear_depth_mm: f64,
    landmarks: Vec<(String, f64, f64, f64, f64, String)>,
    #[serde(default)]
    expected_parts: BTreeMap<String, String>,
}
#[derive(Serialize)]
struct Row {
    name: String,
    kind: String,
    x: f64,
    y: f64,
    dy: f64,
    target: f64,
    z: Option<f64>,
    delta: Option<f64>,
    side_delta: Option<f64>,
    part: Option<String>,
}
impl Registration {
    fn targets(&self) -> Result<Vec<Row>> {
        let (f, s) = (&self.front, &self.side);
        let sign = match s.facing.as_str() {
            "left" => -1.,
            "right" => 1.,
            _ => return Err("expected left or right profile".into()),
        };
        if f.px_per_mm <= 0. || s.px_per_mm <= 0. {
            return Err("portrait scales must be positive".into());
        }
        if self.landmarks.is_empty() {
            return Err("no landmarks to probe".into());
        }
        let mut rows = vec![];
        for (name, u, v, su, sv, kind) in &self.landmarks {
            if !matches!(kind.as_str(), "outline" | "rear" | "paired" | "estimate") {
                return Err(format!("{name}: unknown type {kind}").into());
            }
            let x = (u - f.centre_u) / f.px_per_mm;
            let y = self.eye_height_mm + (f.eye_v - v) / f.px_per_mm;
            let dy = self.eye_height_mm + (s.eye_v - sv) / s.px_per_mm - y;
            let target = self.ear_depth_mm + sign * (su - s.ear_u) / s.px_per_mm;
            if ![x, y, dy, target].into_iter().all(f64::is_finite) {
                return Err(format!("{name}: invalid coordinates").into());
            }
            rows.push(Row {
                name: name.clone(),
                kind: kind.clone(),
                x,
                y,
                dy,
                target,
                z: None,
                delta: None,
                side_delta: None,
                part: None,
            });
        }
        for (key, part) in &self.expected_parts {
            if part.is_empty() || !rows.iter().any(|r| &r.name == key) {
                return Err(format!("invalid expected part for {key}").into());
            }
        }
        Ok(rows)
    }
}
fn measure(tool: &str, doc: &str, rows: &mut [Row]) -> Result<()> {
    let mut front = vec![];
    let mut side = vec![];
    let paired = |r: &Row| matches!(r.kind.as_str(), "paired" | "estimate");
    let probe = |yaw: i32, x: f64, y: f64| json!({"command":"probe","center":[0,0,0],"yaw":yaw,"at":[x/1000.,y/1000.]});
    for r in rows.iter() {
        front.push(if r.kind == "rear" {
            probe(180, -r.x, r.y)
        } else {
            probe(0, r.x, r.y)
        });
        if paired(r) {
            side.push(if r.x >= 0. {
                probe(90, -r.target, r.y)
            } else {
                probe(-90, r.target, r.y)
            });
        }
    }
    front.extend(side);
    let mut child = Command::new(tool)
        .args([doc, "-", "--no-save", "--full"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    serde_json::to_writer(child.stdin.take().ok_or("missing stdin")?, &front)?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stdout).into_owned().into());
    }
    let data: Value = serde_json::from_slice(&out.stdout)?;
    let replies = data["replies"]
        .as_array()
        .filter(|a| a.len() == front.len())
        .ok_or("incomplete probe results")?;
    let mut sides = replies[rows.len()..].iter();
    for (row, hit) in rows.iter_mut().zip(replies) {
        if hit["hit"] == true {
            row.z = hit["point"][2].as_f64().map(|z| z * 1000.);
            row.delta = row.z.map(|z| z - row.target);
        }
        row.part = hit["part"].as_str().map(String::from);
        if paired(row) {
            let other = sides.next().ok_or("missing profile hit")?;
            if other["hit"] == true {
                row.side_delta = other["point"][0]
                    .as_f64()
                    .map(|x| x.abs() * 1000. - row.x.abs());
            }
        }
    }
    Ok(())
}
fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let mut paths = vec![];
    let mut tool = "mesh_do".to_owned();
    let mut json = false;
    let mut limit = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("portrait-depth DOC REGISTRATION [--mesh-do PATH] [--json] [--limit MM]\nProbe a +Z-facing document in metres against the landmark JSON in skills/humanoid/HEAD.md. Use --mesh-do to select the mesh_do binary, --json for machine-readable millimetres, --limit for maximum observed depth or height error.");
                return Ok(());
            }
            "--mesh-do" => tool = args.next().ok_or("missing mesh_do path")?,
            "--json" => json = true,
            "--limit" => {
                let n: f64 = args.next().ok_or("missing limit")?.parse()?;
                if !n.is_finite() || n <= 0. {
                    return Err("expected a positive finite limit".into());
                }
                limit = Some(n);
            }
            _ if arg.starts_with('-') => return Err(format!("unexpected argument {arg}").into()),
            _ => paths.push(arg),
        }
    }
    let [doc, path] = paths.as_slice() else {
        return Err("expected DOC REGISTRATION".into());
    };
    let reg: Registration = serde_json::from_slice(&fs::read(path)?)?;
    let mut rows = reg.targets()?;
    measure(&tool, doc, &mut rows)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        println!("landmark            type            x       y      dy  target  actual   delta  sideDX  part (mm)");
        for r in &rows {
            print!("{:20}{:10}", r.name, r.kind);
            for v in [
                Some(r.x),
                Some(r.y),
                Some(r.dy),
                Some(r.target),
                r.z,
                r.delta,
            ] {
                if let Some(n) = v {
                    print!("{n:8.2}");
                } else {
                    print!("    MISS");
                }
            }
            let side = r
                .side_delta
                .map_or_else(|| "       -".into(), |n| format!("{n:8.2}"));
            println!("{side}  {}", r.part.as_deref().unwrap_or("None"));
        }
    }
    for r in rows {
        if let Some(name) = reg.expected_parts.get(&r.name) {
            if r.part.as_ref() != Some(name) {
                return Err(format!("{} hit {:?}, expected {name}", r.name, r.part).into());
            }
        }
        let delta = r
            .delta
            .filter(|d| d.is_finite())
            .ok_or_else(|| format!("{} missed", r.name))?;
        if r.kind != "estimate" && limit.is_some_and(|n| delta.abs().max(r.dy.abs()) > n) {
            return Err(format!("{} outside tolerance", r.name).into());
        }
    }
    Ok(())
}
