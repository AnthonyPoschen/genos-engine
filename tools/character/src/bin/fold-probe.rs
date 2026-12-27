//! Report the worst internal and edge turns within 15 mm of the ears.
use clap::Parser;
use genos_character::{
    geometry::mean,
    layer_gaps::{load, Mesh},
    Result, Vec3,
};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};
#[derive(Parser)]
#[command(about)]
/// Check folds on the ear and adjacent skin against the template's 160 degree limit.
struct Args {
    /// Character mesh document in JSON.
    doc: PathBuf,
    /// Report turns above this angle, in degrees.
    #[arg(default_value_t = 150.)]
    limit: f64,
    /// Template translation on the body, in metres.
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["0","0","0"])]
    offset: Vec<f64>,
}

fn landmarks() -> Result<Vec<(String, Vec3)>> {
    let cage: Value = serde_json::from_str(include_str!(
        "../../../../crates/meshkernel/src/templates/head_cage.json"
    ))?;
    let mut points = Vec::new();
    let mut row = |values: &Value, name: &str, stride| {
        let ring = serde_json::from_value::<Vec<Vec3>>(values.clone())?;
        points.extend(
            ring.into_iter()
                .enumerate()
                .map(|(i, p)| (format!("{name}:{}", i * stride), p)),
        );
        Ok::<_, serde_json::Error>(())
    };
    for (i, name) in "B1 B2 H0 H1 H2 H3 O1 O2 O3 O4 O5 C0 C1 C2 C3"
        .split_whitespace()
        .enumerate()
    {
        row(&cage["ear_rings"][i], name, 1)?;
    }
    for (field, name) in [
        ("ear_attach", "A"),
        ("ear_skin_mid", "M"),
        ("ear_skin_fillet", "Fi"),
        ("ear_floor", "F"),
    ] {
        row(&cage[field], name, 2)?;
    }
    Ok(points)
}

fn turns(mesh: &Mesh) -> Result<Vec<(f64, &'static str, Vec3)>> {
    let mut ear = vec![];
    for name in ["ear_l", "ear_r"] {
        if let Some(part) = mesh.parts.get(name) {
            for id in serde_json::from_value::<Vec<u64>>(part["vertices"].clone())? {
                ear.push(mesh.pos[mesh.index[&id]]);
            }
        }
    }
    if ear.is_empty() {
        return Err("no ear vertices".into());
    }
    let zone: Vec<_> = mesh
        .pos
        .iter()
        .map(|p| {
            ear.iter()
                .any(|q| q.distance_squared(*p) < 0.015_f64.powi(2))
        })
        .collect();
    let mut edges = BTreeMap::new();
    let mut hits = vec![];
    for face in &mesh.faces {
        if !face.iter().any(|&i| zone[i]) {
            continue;
        }
        let points: Vec<_> = face.iter().map(|&i| mesh.pos[i]).collect();
        let fan: Vec<_> = points[1..]
            .windows(2)
            .map(|w| (w[0] - points[0]).cross(w[1] - points[0]))
            .filter(|v| v.length() > 1e-18)
            .collect();
        let normal = fan.iter().sum::<Vec3>().normalize_or_zero();
        let mut worst = 0_f64;
        for a in &fan {
            for b in &fan {
                worst = worst.max(a.angle_between(*b).to_degrees());
            }
        }
        hits.push((worst, "face", mean(&points)));
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            edges
                .entry((a.min(b), a.max(b)))
                .or_insert_with(Vec::new)
                .push(normal);
        }
    }
    for ((a, b), normals) in edges {
        if let [first, second] = normals.as_slice() {
            hits.push((
                first.angle_between(*second).to_degrees(),
                "edge",
                mesh.pos[a].midpoint(mesh.pos[b]),
            ));
        }
    }
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(hits)
}
fn main() -> Result<()> {
    let args = Args::parse();
    let off = Vec3::from_slice(&args.offset);
    let hits = turns(&load(&args.doc)?)?;
    let count = hits.iter().filter(|h| h.0 > 160.).count();
    let worst = hits.first().ok_or("empty ear zone")?.0;
    println!("ear zone: {count} past 160, worst {worst:.1}");
    let points = landmarks()?;
    for (angle, kind, point) in hits.into_iter().take_while(|h| h.0 > args.limit).take(12) {
        if point.x <= off.x {
            continue;
        }
        let local = point - off;
        let mut near: Vec<_> = points
            .iter()
            .map(|(name, p)| (p.distance(local) * 1000., name))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let names = near
            .iter()
            .take(3)
            .map(|(d, n)| format!("{n}({d:.1})"))
            .collect::<Vec<_>>()
            .join(" ");
        let [x, y, z] = (local * 1000.).to_array();
        println!("  {angle:6.1} {kind} x {x:.1} y {y:.1} z {z:.1} (template)  near {names}");
    }
    Ok(())
}
