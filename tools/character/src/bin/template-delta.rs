use clap::Parser;
use genos_character::{
    template::{moves, vector, Template},
    Result,
};
use std::{collections::HashSet, fs, path::PathBuf};
/// Match changed template vertices to a body and retain local edits.
#[derive(Parser)]
struct Args {
    /// Original template JSON
    old: PathBuf,
    /// Updated template with the same vertex IDs
    new: PathBuf,
    /// Body mesh JSON
    body: PathBuf,
    /// Output command list
    out: Option<PathBuf>,
    /// Command list path (overrides the positional path)
    #[arg(long = "out")]
    output: Option<PathBuf>,
    /// Body part holding the template
    #[arg(long, default_value = "head")]
    part: String,
    /// Placement scale, XYZ
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["1.06","1","1"])]
    scale: Vec<f64>,
    /// Placement offset, metres
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["0","1.535","0.0599"])]
    offset: Vec<f64>,
    /// Maximum match distance, metres
    #[arg(long = "match", default_value_t = 0.006)]
    distance: f64,
}
fn main() -> Result<()> {
    let a = Args::parse();
    let old = Template::load(&a.old)?;
    let new = Template::load(&a.new)?;
    let body = Template::load(&a.body)?;
    let eligible: HashSet<_> = body.part(&a.part)?.into_iter().collect();
    let ids: Vec<_> = body
        .ids
        .iter()
        .filter(|v| eligible.contains(v))
        .copied()
        .collect();
    let mut used = HashSet::new();
    let mut skipped = 0;
    let mut commands = vec![];
    for id in &old.ids {
        let Some(&updated) = new.pos.get(id) else {
            continue;
        };
        let delta = (updated - old.pos[id]) * vector(&a.scale);
        if delta.length() < 1e-6 {
            continue;
        }
        let (key, d) = body.nearest(&ids, old.pos[id] * vector(&a.scale) + vector(&a.offset))?;
        if d > a.distance || !used.insert(key) {
            skipped += 1;
            continue;
        }
        commands.extend(moves(key, delta));
    }
    let path = a
        .output
        .or(a.out)
        .unwrap_or_else(|| "genos-debug/character/template-delta.json".into());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec(&commands)?)?;
    println!("moved {} body vertices, skipped {skipped}", used.len());
    Ok(())
}
