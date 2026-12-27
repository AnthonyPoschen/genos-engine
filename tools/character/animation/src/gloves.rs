use crate::{
    check::free,
    read,
    rig::{Rig, Set, World},
    Result, SKEL,
};
use genos_character::{
    document::execute,
    layer_gaps::{load, tris},
    Vec3,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
const MESH: &str = "assets/source/soldier/dressed_cage.gmesh";
const PARTS: [&str; 10] = [
    "gloves",
    "trousers",
    "holster",
    "pouch_dump",
    "pouch_side_l",
    "pouch_side_r",
    "belt",
    "pouch_front_l",
    "pouch_front_c",
    "pouch_front_r",
];
#[derive(clap::Args)]
pub struct Options {
    /// Clip sets, default installed locomotion and directional.
    #[arg(default_values=["assets/anims/humanoid_locomotion.clips","assets/anims/humanoid_directional.clips"])]
    clips: Vec<String>,
    /// Free-hand clip names to check (default all).
    #[arg(long,num_args=1..)]
    only: Vec<String>,
    /// Phases per cycle.
    #[arg(long,default_value_t=24,value_parser=clap::value_parser!(u32).range(1..))]
    samples: u32,
}
#[derive(Deserialize)]
struct Document {
    mesh: Weights,
}
#[derive(Deserialize)]
struct Weights {
    weights: Vec<(u64, Vec<(String, f64)>)>,
}
struct Skin {
    vertices: Vec<(Vec3, Vec<(String, f64)>)>,
    faces: Vec<Vec<[usize; 3]>>,
}
struct Triangle {
    p: [Vec3; 3],
    low: Vec3,
    high: Vec3,
}
impl Triangle {
    fn new(p: [Vec3; 3]) -> Self {
        Self {
            low: p[0].min(p[1]).min(p[2]),
            high: p[0].max(p[1]).max(p[2]),
            p,
        }
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    fn pierces(&self, other: &Self) -> bool {
        let [a, b, c] = other.p;
        let edge = b - a;
        let second = c - a;
        (0..3).any(|i| {
            let origin = self.p[i] - a;
            let dir = self.p[(i + 2) % 3] - self.p[i];
            let h = dir.cross(second);
            let det = h.dot(edge);
            if det.abs() <= 1e-13 {
                return false;
            }
            let u = origin.dot(h) / det;
            let q = origin.cross(edge);
            let v = dir.dot(q) / det;
            let t = q.dot(second) / det;
            u >= 0. && v >= 0. && u + v <= 1. && t > 0. && t < 1.
        })
    }
}
impl Skin {
    fn load(sk: &Rig) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("dressed_cage.json");
        execute(
            Path::new(MESH),
            &json!([{"command":"save","path":path}]),
            None,
        )?;
        let mesh = load(&path)?;
        let doc: Document = read(path)?;
        let mut weights: BTreeMap<_, _> = doc.mesh.weights.into_iter().collect();
        let mut vertices = vec![];
        let mut faces = vec![];
        let mut index = BTreeMap::new();
        for name in PARTS {
            let mut group = tris(&mesh.part_faces(name)?.0);
            if group.is_empty() {
                return Err(format!("no triangles for {name}").into());
            }
            for i in group.iter_mut().flatten() {
                if let Some(&local) = index.get(i) {
                    *i = local;
                    continue;
                }
                let ws = weights
                    .remove(&mesh.ids[*i])
                    .ok_or("missing skin weights")?;
                if (ws.iter().map(|v| v.1).sum::<f64>() - 1.).abs() > 0.00101
                    || ws.iter().any(|(b, _)| !sk.bones.contains_key(b))
                {
                    return Err(format!("expected normalized skin weights on {name}").into());
                }
                let local = vertices.len();
                vertices.push((mesh.pos[*i], ws));
                index.insert(*i, local);
                *i = local;
            }
            faces.push(group);
        }
        Ok(Self { vertices, faces })
    }
    fn crossings(&self, w: &World) -> BTreeSet<&'static str> {
        let verts: Vec<Vec3> = self
            .vertices
            .iter()
            .map(|(p, weights)| weights.iter().map(|(b, t)| w[b].point(*p) * *t).sum())
            .collect();
        let triangle = |ids: &[usize; 3]| Triangle::new(ids.map(|i| verts[i]));
        let mut gloves: Vec<_> = self.faces[0].iter().map(triangle).collect();
        gloves.sort_by(|a, b| a.low.x.total_cmp(&b.low.x));
        let width = gloves.iter().map(|t| t.high.x - t.low.x).fold(0., f64::max);
        let mut hits = BTreeSet::new();
        for (group, name) in self.faces.iter().zip(PARTS).skip(1) {
            if group.iter().map(triangle).any(|kit| {
                let start = gloves.partition_point(|t| t.low.x + width < kit.low.x);
                gloves[start..]
                    .iter()
                    .take_while(|t| t.low.x <= kit.high.x)
                    .any(|t| {
                        t.high.cmpge(kit.low).all()
                            && kit.high.cmpge(t.low).all()
                            && (kit.pierces(t) || t.pierces(&kit))
                    })
            }) {
                hits.insert(name);
            }
        }
        hits
    }
}
pub fn run(args: &Options) -> Result {
    for path in [MESH, SKEL]
        .into_iter()
        .chain(args.clips.iter().map(String::as_str))
    {
        println!(
            "{path} mtime {}",
            std::fs::metadata(path)?
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs_f64()
        );
    }
    let mut clips = BTreeMap::new();
    for path in &args.clips {
        for c in read::<Set>(path)?.clips {
            if free(&c.name) {
                clips.insert(c.name.clone(), c);
            }
        }
    }
    if clips.is_empty() || args.only.iter().any(|n| !clips.contains_key(n)) {
        return Err("missing free-hand clips".into());
    }
    let mut sk = Rig::load(SKEL)?;
    sk.real_only();
    let skin = Skin::load(&sk)?;
    let mut failures = 0;
    let mut count = 0;
    for (name, c) in &clips {
        if !args.only.is_empty() && !args.only.contains(name) {
            continue;
        }
        count += 1;
        for i in 0..args.samples {
            let t = f64::from(i) * c.duration / f64::from(args.samples);
            let hits = skin.crossings(&sk.pose(&c.pose(t)));
            if !hits.is_empty() {
                println!(
                    "FAIL {name} {i}/{} at {t:0.4} s: {}",
                    args.samples,
                    hits.into_iter().collect::<Vec<_>>().join(", ")
                );
                failures += 1;
            }
        }
    }
    println!(
        "{failures} crossing samples in {count} clips at {} phases",
        args.samples
    );
    if failures > 0 {
        return Err("glove crossings detected".into());
    }
    Ok(())
}
