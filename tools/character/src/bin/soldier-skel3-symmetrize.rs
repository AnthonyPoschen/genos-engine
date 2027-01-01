use clap::Parser;
use genos_character::{
    skin::{mirror, Nearest},
    Result, Vec3,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};
#[derive(Parser)]
/// Make the body and matching dressed vertices mirror-exact in place.
struct Args {
    body: PathBuf,
    #[arg(long)]
    dressed: Option<PathBuf>,
    #[arg(long, default_value_t = 0.0005)]
    tol: f64,
}
fn read(path: &Path) -> Result<(Value, Vec<Vec3>)> {
    let doc: Value = serde_json::from_slice(&fs::read(path)?)?;
    let pts = doc["mesh"]["vertices"]
        .as_array()
        .ok_or("missing vertices")?
        .iter()
        .map(|v| serde_json::from_value(json!([v[1], v[2], v[3]])))
        .collect::<serde_json::Result<_>>()?;
    Ok((doc, pts))
}
fn set(doc: &mut Value, i: usize, p: Vec3) {
    let row = &mut doc["mesh"]["vertices"][i];
    *row = json!([row[0], p.x, p.y, p.z]);
}
fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let (mut doc, pos) = read(&args.body)?;
    let tree = Nearest::new(&pos);
    let mut moved = vec![];
    let mut worst = 0_f64;
    let mut lone = 0;
    let mut new = pos.clone();
    for (i, &p) in pos.iter().enumerate() {
        let (j, d) = tree.find(mirror(p));
        if d == 0. {
            continue;
        }
        if d > args.tol {
            lone += 1;
            if lone <= 10 {
                println!(
                    "FAIL vertex {}: mirror twin {:.3} mm off",
                    doc["mesh"]["vertices"][i][0],
                    d * 1000.
                );
            }
            if j != i || p.x.abs() >= args.tol {
                continue;
            }
        }
        new[i] = (p + mirror(pos[j])) * 0.5;
        set(&mut doc, i, new[i]);
        worst = worst.max(new[i].distance(p));
        moved.push(i);
    }
    let after = Nearest::new(&new);
    let miss = new
        .iter()
        .map(|&p| after.find(mirror(p)).1)
        .fold(0., f64::max);
    println!("body: {} vertices moved, worst {:.4} mm; {lone} without a twin\nbody: worst mirror miss after {miss:.3e} m",moved.len(),worst*1000.);
    if let Some(path) = args.dressed {
        let (mut dressed, points) = read(&path)?;
        let other = Nearest::new(&points);
        let mut count = 0;
        for &i in &moved {
            let (k, d) = other.find(pos[i]);
            if d < 1e-9 {
                set(&mut dressed, k, new[i]);
                count += 1;
            }
        }
        println!(
            "dressed: {count} of {} moved vertices found at the same place and moved",
            moved.len()
        );
        fs::write(path, serde_json::to_vec(&dressed)?)?;
    }
    fs::write(args.body, serde_json::to_vec(&doc)?)?;
    Ok(if lone == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
