use super::{
    array, bind, json, mean, mirror, number, read, roots, rows, swap, text, write, BTreeSet,
    HashMap, Mesh, Path, PathBuf, Result, Subcommand, Value, Vec3, Weights,
};
use genos_character::{
    geometry::bounds,
    layer_gaps::{intersect, load, vertex_normals, Vertices},
    skin::{smooth, weights, Nearest},
    Mat3,
};
use num_traits::ToPrimitive;
use std::collections::BTreeMap;
mod close;
mod cover;
mod sight;
type Opening = (String, (String, Vec3, Vec<String>, bool, Option<u64>));
#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    mode: Mode,
}
#[derive(Subcommand)]
enum Mode {
    /// Taper the garment to its underlayer and add inner hem bands in place.
    Close { doc: PathBuf },
    /// Rebuild hidden regions in place, preserving visible skin inside openings.
    Cover {
        doc: PathBuf,
        #[arg(long, default_value = "assets/rigs/humanoid.skeleton")]
        skeleton: PathBuf,
        #[arg(long,default_value="all",value_parser=["all","skin","none"])]
        sight: String,
    },
    /// Check every outfit for rays that first meet hidden faces.
    Check {
        doc: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
}
pub fn execute(args: &Args) -> Result<()> {
    let specs: Vec<Opening> =
        serde_json::from_str(include_str!("../../../soldier_s3b/openings.json"))?;
    let path = match &args.mode {
        Mode::Close { doc } | Mode::Cover { doc, .. } | Mode::Check { doc, .. } => doc,
    };
    let mut doc = read(path)?;
    let mut mesh = load(path)?;
    let adj = bind::neighbours(&mesh);
    match &args.mode {
        Mode::Close { .. } => close::apply(&mut doc, &mut mesh, &specs, &adj)?,
        Mode::Cover {
            skeleton, sight, ..
        } => cover::apply(&mut doc, &mut mesh, &specs, &adj, &read(skeleton)?, sight)?,
        Mode::Check { out, .. } => return sight::check(&doc, &mesh, &specs, &adj, out.as_deref()),
    }
    write(path, &doc)
}
fn links(face: &[usize]) -> impl Iterator<Item = (usize, usize)> + '_ {
    face.iter()
        .copied()
        .zip(face.iter().copied().cycle().skip(1))
}
fn boundary(mesh: &Mesh, garment: &str, target: Vec3) -> Result<Vec<usize>> {
    let ids = mesh.tree(garment)?;
    let edges = mesh
        .faces
        .iter()
        .filter(|f| f.iter().all(|i| ids.contains(i)))
        .flat_map(|f| links(f))
        .collect::<BTreeSet<_>>();
    let next = edges
        .iter()
        .copied()
        .filter(|&(i, j)| !edges.contains(&(j, i)))
        .collect::<BTreeMap<_, _>>();
    let mut seen = Vertices::new();
    let mut best = 0.05;
    let mut selected = None;
    for &start in next.keys() {
        if seen.contains(&start) {
            continue;
        }
        let mut ring = vec![];
        let mut i = start;
        while let Some(&j) = next.get(&i) {
            if !seen.insert(i) {
                break;
            }
            ring.push(i);
            i = j;
        }
        let center = mean(&points(mesh, &ring));
        let dist = center.distance(target);
        if dist <= best {
            best = dist;
            selected = Some(ring);
        }
    }
    selected.ok_or_else(|| format!("no edge loop of {garment} near {target}").into())
}
fn points(m: &Mesh, ids: &[usize]) -> Vec<Vec3> {
    ids.iter().map(|&i| m.pos[i]).collect()
}
struct Rim {
    ring: Vec<usize>,
    band: Vertices,
    center: Vec3,
    axis: Vec3,
    dia: f64,
}
fn frame(
    mesh: &Mesh,
    adj: &[Vertices],
    (name, (garment, target, _, _, anchor)): &Opening,
) -> Result<Rim> {
    let hem = format!("hem_{name}");
    let band = if mesh.parts.contains_key(&hem) {
        mesh.tree(&hem)?
    } else {
        Vertices::new()
    };
    let inside = &mesh.tree(garment)? - &band;
    let mut ring = if band.is_empty() {
        boundary(mesh, garment, *target)?
    } else {
        let mut ring = band
            .iter()
            .flat_map(|&i| adj[i].intersection(&inside).copied())
            .collect::<Vertices>()
            .into_iter()
            .collect::<Vec<_>>();
        ring.sort_by_key(|&i| mesh.ids[i]);
        ring
    };
    // Keep the sight-line sampling phase fixed on the two unlined rims.
    if let Some(start) = anchor.and_then(|id| ring.iter().position(|&i| mesh.ids[i] == id)) {
        ring.rotate_left(start);
    }
    if ring.len() < 3 {
        return Err(format!("empty rim {name}").into());
    }
    let pts = points(mesh, &ring);
    let center = mean(&pts);
    let mut cov = Mat3::ZERO;
    let mut dia = 0.;
    for p in &pts {
        let v = *p - center;
        cov += Mat3::from_cols(v * v.x, v * v.y, v * v.z);
        dia += 2. * v.length();
    }
    dia /= pts.len().to_f64().ok_or("ring size")?;
    // Inverse iteration on the covariance gives the least-squares plane normal.
    let inverse = (cov + Mat3::IDENTITY * 1e-13).inverse();
    let mut axis = (0..3)
        .map(|i| inverse.col(i))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .ok_or("plane")?
        .normalize();
    for _ in 0..32 {
        axis = (inverse * axis).normalize();
    }
    let mut frontier = ring.iter().copied().collect::<Vertices>();
    let mut seen = frontier.clone();
    for _ in 0..3 {
        frontier = frontier
            .iter()
            .flat_map(|&i| adj[i].intersection(&inside).copied())
            .filter(|i| !seen.contains(i))
            .collect();
        seen.extend(&frontier);
    }
    let inner: Vec<_> = frontier.iter().map(|&i| mesh.pos[i]).collect();
    if (mean(&inner) - center).dot(axis) < 0. {
        axis = -axis;
    }
    Ok(Rim {
        ring,
        band,
        center,
        axis,
        dia,
    })
}
fn part_faces(m: &Mesh, key: &str) -> Result<Vertices> {
    if !m.parts.contains_key(key) {
        return Ok(Vertices::new());
    }
    let vs = m.tree(key)?;
    Ok(m.faces
        .iter()
        .enumerate()
        .filter_map(|(i, f)| f.iter().all(|v| vs.contains(v)).then_some(i))
        .collect())
}
struct Triangle {
    corners: [Vec3; 3],
    owner: usize,
}
fn triangles(m: &Mesh, ids: &Vertices) -> Vec<Triangle> {
    let mut out = vec![];
    for &i in ids {
        let f = &m.faces[i];
        for k in 2..f.len() {
            out.push(Triangle {
                corners: [f[0], f[k - 1], f[k]].map(|j| m.pos[j]),
                owner: i,
            });
        }
    }
    out
}
fn distances(tri: &[Triangle], p: Vec3, d: Vec3) -> impl Iterator<Item = f64> + '_ {
    tri.iter()
        .filter_map(move |t| intersect(p, d, t.corners))
        .filter(|&x| x > 1e-6)
}
fn active(slot: &Value) -> Result<usize> {
    let key = slot["active"].as_str().unwrap_or(text(&slot["default"])?);
    Ok(array(&slot["options"])?
        .iter()
        .position(|o| o["name"] == key)
        .ok_or("missing option")?)
}
fn list(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}
