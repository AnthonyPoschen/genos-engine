use super::{
    array, fs, json, mean, mirror, read, roots, rows, swap, text, write, HashMap, Mesh, Path,
    PathBuf, Result, Subcommand, Value, Vec3, Weights,
};
use genos_character::{
    geometry::{bounds, edges},
    layer_gaps::{load, ray_hits, tris, vertex_normals, Vertices},
    skin::{smooth, weights, Nearest, FINGERS},
};
use serde::Deserialize;
use std::collections::BTreeMap;
mod layers;
mod prep;
mod rules;
#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    mode: Mode,
}
#[derive(Subcommand)]
enum Mode {
    /// Attach skeleton, copy body weights and emit transfer steps.
    Prep {
        doc: PathBuf,
        bound: PathBuf,
        skeleton: PathBuf,
        out: PathBuf,
    },
    /// Adjust clothing weights in place. Optional output writes a second copy.
    Rules {
        doc: PathBuf,
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 0.6)]
        rim_share: f64,
        #[arg(long,default_value="all",value_parser=["all","torso"])]
        chest_rule: String,
        /// Vertical fade LO,HI in metres, edge,FADE or none.
        #[arg(long, default_value = "1.06,1.16")]
        bend: String,
    },
    /// Audit weights, symmetry, rigid constraints and attachment points.
    Report { doc: PathBuf },
}
pub type Region = (String, [Vec<String>; 3]);
pub type Lock = (String, String, bool);
#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct Config {
    pub cover: Vec<Region>,
    pub locks: Vec<Lock>,
    pub s2_slot: BTreeMap<String, String>,
    pub old_cover: Vec<String>,
    cloth: Vec<String>,
    smooth_steps: usize,
    smooth_strength: f64,
    skeleton_path: String,
    socket_bones: BTreeMap<String, String>,
    weapon: [Vec3; 2],
    crease: [f64; 2],
    cover_reach: f64,
    straps: BTreeMap<String, Vec<String>>,
    carrier: (String, Vec<String>),
    arm_fade: [f64; 2],
    foot: f64,
    foot_fade: f64,
    edge_reach: f64,
    torso_below: Vec<String>,
    rim_reach: f64,
    rim_standoff: f64,
    waist: [f64; 3],
    waist_k: usize,
    waist_reach: f64,
    twin_tol: f64,
}
pub fn config() -> Result<Config> {
    Ok(serde_json::from_str(include_str!(
        "../../../soldier_s3b/binding.json"
    ))?)
}
pub fn execute(a: &Args) -> Result<()> {
    let cfg = config()?;
    match &a.mode {
        Mode::Prep {
            doc,
            bound,
            skeleton,
            out,
        } => prep::prepare(&cfg, doc, bound, skeleton, out),
        Mode::Rules {
            doc,
            out,
            rim_share,
            chest_rule,
            bend,
        } => {
            let mut session = rules::Fit::new(&cfg, doc)?;
            session.adjust(*rim_share, chest_rule == "torso", bend)?;
            write(doc, &session.doc)?;
            if let Some(copy) = out {
                write(copy, &session.doc)?;
            }
            Ok(())
        }
        Mode::Report { doc } => rules::Fit::new(&cfg, doc)?.report(),
    }
}
pub fn group(mesh: &Mesh, parts: &[String], direct: bool) -> Result<Vertices> {
    let mut group = Vertices::new();
    for p in parts {
        if p == "body" && direct {
            group.extend(mesh.direct(p)?);
        } else {
            group.extend(mesh.tree(p)?);
        }
    }
    Ok(group)
}
pub fn sorted(mesh: &Mesh, set: &Vertices) -> Vec<u64> {
    let mut ids: Vec<_> = set.iter().map(|&i| mesh.ids[i]).collect();
    ids.sort_unstable();
    ids
}
pub fn neighbours(mesh: &Mesh) -> Vec<Vertices> {
    let mut adj = vec![Vertices::new(); mesh.ids.len()];
    for (i, j) in edges(&mesh.faces) {
        adj[i].insert(j);
        adj[j].insert(i);
    }
    adj
}
pub fn part(mesh: &Mesh, name: &str, desc: bool) -> Result<Vertices> {
    if desc {
        mesh.tree(name)
    } else {
        Ok(mesh.direct(name)?.into_iter().collect())
    }
}
pub use prep::regions;
pub use rules::blend;
