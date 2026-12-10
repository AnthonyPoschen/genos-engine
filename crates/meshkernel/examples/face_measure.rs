//! Measure a head against the adult male face norms (`face_measure::NORMS`).
//!
//! `cargo run -p genos-meshkernel --example face_measure -- (--template | DOC) [--offset X Y Z] [--scale X Y Z] [--json]`

use std::process::ExitCode;

use genos_meshkernel::face_measure::{failures, measure_with, Photos, NORMS};
use genos_meshkernel::templates::base_head;
use genos_meshkernel::Mesh;

const HELP: &str = "\
face_measure: measure a head's landmarks, sizes, depths and angles against adult male norms.

USAGE:
  face_measure --template [--json]
  face_measure DOC [--offset X Y Z] [--scale X Y Z] [--json]

  --template        measure the generated base_head template
  DOC               a mesh document (.json or .gmesh) holding a head
  --offset X Y Z    the head's placement offset in DOC (metres); it is taken off first
  --scale X Y Z     the head's placement scale in DOC; each axis is divided by it after the offset
  --photos SIDE FRONT  score the outlines against the primary photos (assets/source/head/profile_side.csv, outline_front.csv)
  --json            print one JSON object instead of the table

Measures are in mm and degrees in the head template's frame (+Y up, +Z forward,
X = 0 the midline). The exit code is 0 when every norm passes, 1 otherwise.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("face_measure: {e}");
            ExitCode::from(2)
        }
    }
}

fn triple(args: &[String], flag: &str, default: [f64; 3]) -> Result<[f64; 3], String> {
    let Some(i) = args.iter().position(|a| a == flag) else { return Ok(default) };
    let mut out = [0.0; 3];
    for (k, slot) in out.iter_mut().enumerate() {
        *slot = args.get(i + 1 + k).ok_or(format!("{flag} needs three numbers"))?.parse::<f64>().map_err(|e| format!("{flag}: {e}"))?;
    }
    Ok(out)
}

fn run(args: &[String]) -> Result<bool, String> {
    let mut mesh = if args.iter().any(|a| a == "--template") {
        base_head(false)?
    } else {
        let doc = args.iter().find(|a| !a.starts_with("--") && a.parse::<f64>().is_err() && !std::path::Path::new(a).extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"))).ok_or("give DOC or --template")?;
        Mesh::load_file(std::path::Path::new(doc))?
    };
    let offset = triple(args, "--offset", [0.0; 3])?;
    let scale = triple(args, "--scale", [1.0; 3])?;
    for p in mesh.model.vertices.values_mut() {
        for k in 0..3 {
            p[k] = (p[k] - offset[k]) / scale[k];
        }
    }
    let photos = match args.iter().position(|a| a == "--photos") {
        Some(i) => {
            let read = |k: usize| std::fs::read_to_string(args.get(i + k).ok_or("--photos needs SIDE and FRONT")?).map_err(|e| e.to_string());
            Some(Photos::parse(&read(1)?, &read(2)?)?)
        }
        None => None,
    };
    let m = measure_with(&mesh, photos.as_ref())?;
    let fails = failures(&m.values);
    if args.iter().any(|a| a == "--json") {
        let mut parts: Vec<String> = m.values.iter().map(|(k, v)| format!("\"{k}\":{v:.3}")).collect();
        parts.push(format!("\"failures\":{}", fails.len()));
        println!("{{{}}}", parts.join(","));
    } else {
        for n in NORMS {
            let v = m.values.get(n.name).copied().unwrap_or(f64::NAN);
            let ok = (n.min..=n.max).contains(&v);
            println!("{:<28} {:>8.2}  [{:>6.1} .. {:>6.1}]  {}  {}", n.name, v, n.min, n.max, if ok { "pass" } else { "FAIL" }, n.source);
        }
        for (k, v) in &m.values {
            if !NORMS.iter().any(|n| n.name == *k) {
                println!("{k:<28} {v:>8.2}  (not gated)");
            }
        }
        for (k, p) in &m.points {
            println!("point {k:<10} [{:.4}, {:.4}, {:.4}]", p[0], p[1], p[2]);
        }
        for n in &m.notes {
            println!("note {n}");
        }
        println!("{} of {} norms fail", fails.len(), NORMS.len());
    }
    Ok(fails.is_empty())
}
