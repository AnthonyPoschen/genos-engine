use clap::Parser;
use genos_character::{
    template::{vector, Template},
    Result, Vec3,
};
use num_traits::ToPrimitive;
use serde_json::json;
use std::{fs, path::PathBuf};
/// Group limb vertices into rings and emit scale and displacement commands.
#[derive(Parser)]
struct Args {
    /// Mesh JSON
    document: PathBuf,
    /// Limb part
    #[arg(long)]
    part: String,
    /// Body half
    #[arg(long,default_value="+x",value_parser=["+x","-x"],allow_hyphen_values=true)]
    side: String,
    /// Axis start XYZ
    #[arg(long, num_args = 3, required = true, allow_negative_numbers = true)]
    start: Vec<f64>,
    /// Axis end XYZ
    #[arg(long, num_args = 3, required = true, allow_negative_numbers = true)]
    end: Vec<f64>,
    /// Front direction before orthogonalization
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["0","0","1"])]
    front: Vec<f64>,
    /// Maximum gap between ring members in metres
    #[arg(long, default_value_t = 0.006)]
    ring: f64,
    /// JSON rows [distance, side scale, front scale, side push, front push]
    #[arg(long)]
    profile: String,
    /// Group by ID in fixed-size chunks instead of distances
    #[arg(long, default_value_t = 0)]
    chunk: usize,
    /// Ignore vertices farther along the axis
    #[arg(long, default_value_t = 1e9)]
    max_t: f64,
    /// Command list JSON
    #[arg(long, default_value = "genos-debug/character/rings.json")]
    out: PathBuf,
}
fn at(rows: &[[f64; 5]], t: f64) -> [f64; 5] {
    let i = rows.partition_point(|r| r[0] < t);
    if i == 0 {
        return rows[0];
    }
    let a = rows[i - 1];
    let Some(b) = rows.get(i) else {
        return a;
    };
    let weight = (t - a[0]) / (b[0] - a[0]);
    std::array::from_fn(|k| a[k] + weight * (b[k] - a[k]))
}
fn main() -> Result<()> {
    let args = Args::parse();
    let mesh = Template::load(&args.document)?;
    let mut profile: Vec<[f64; 5]> = serde_json::from_str(&args.profile)?;
    if profile.is_empty() {
        return Err("empty profile".into());
    }
    profile.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let start = vector(&args.start);
    let axis = (vector(&args.end) - start)
        .try_normalize()
        .ok_or("zero length axis")?;
    let front = vector(&args.front)
        .reject_from_normalized(axis)
        .try_normalize()
        .ok_or("parallel front")?;
    let side = front.cross(axis);
    let sign = if args.side == "+x" { 1. } else { -1. };
    let mut vertices: Vec<_> = mesh
        .part(&args.part)?
        .into_iter()
        .filter(|i| mesh.pos[i].x * sign > 0.)
        .map(|i| ((mesh.pos[&i] - start).dot(axis), i))
        .collect();
    let count = vertices.len();
    vertices.retain(|v| v.0 <= args.max_t);
    let groups: Vec<_> = if args.chunk > 0 {
        vertices.sort_by_key(|v| v.1);
        vertices.chunks(args.chunk).collect()
    } else {
        vertices.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        vertices.chunk_by(|a, b| b.0 - a.0 <= args.ring).collect()
    };
    let mut cmds = vec![];
    for group in &groups {
        let n = group.len().to_f64().ok_or("ring too large")?;
        let t = group.iter().map(|v| v.0).sum::<f64>() / n;
        let ids: Vec<_> = group.iter().map(|v| v.1).collect();
        let pivot = ids.iter().map(|i| mesh.pos[i]).sum::<Vec3>() / n;
        let [_, sx, sz, dx, dz] = at(&profile, t);
        cmds.push(json!({"command":"select","mode":"vertex","by":"ids","vertices":ids}));
        if (sx - 1.).abs() > 1e-4 || (sz - 1.).abs() > 1e-4 {
            cmds.push(json!({"command":"select_scale","axes":[axis,side,front],"factor":[1,sx,sz],"pivot":pivot}));
        }
        if dx.abs() > 1e-6 || dz.abs() > 1e-6 {
            cmds.push(json!({"command":"select_move","delta":side*dx+front*dz}));
        }
    }
    if let Some(parent) = args.out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&args.out, serde_json::to_vec(&cmds)?)?;
    println!(
        "{} rings, {count} vertices, side axis {side:.3}, front {front:.3} -> {}",
        groups.len(),
        args.out.display()
    );
    Ok(())
}
