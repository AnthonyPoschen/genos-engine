mod band;
use band::Band;
use clap::Parser;
use genos_character::{
    author::{angle, export, parent, positions, rotations, run},
    layer_gaps::Mesh,
    Quat, Result, Vec3,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[derive(Parser)]
/// Try neck corrective shapes. Keep improvements only after resampling every selected pose.
struct Args {
    doc: PathBuf,
    clips: PathBuf,
    out: PathBuf,
    #[arg(long, value_delimiter = ',')]
    poses: Vec<String>,
    #[arg(long, default_value_t = 1.12)]
    max: f64,
    #[arg(long, default_value_t = 6)]
    rounds: usize,
    #[arg(long, default_value = "target/release/examples/mesh_do")]
    mesh_do: PathBuf,
    #[arg(long, default_value = "combat_shirt")]
    top: String,
}
struct Judge {
    mesh: Mesh,
    skin: Band,
    top: Band,
    clips: Vec<Value>,
    bones: Vec<Value>,
}
struct Score {
    skin: f64,
    top: f64,
}
impl Score {
    fn worst(&self) -> f64 {
        self.skin.max(self.top)
    }
}
fn worst(scores: &[Score]) -> f64 {
    scores.iter().map(Score::worst).fold(0., f64::max)
}
impl Judge {
    fn pose(&self, doc: &Path, tool: &Path, clip: &Value) -> Result<Vec<Vec3>> {
        let mut c = clip.clone();
        c["command"] = json!("set_clip");
        let replies = run(
            tool,
            doc,
            &[
                c,
                json!({"command":"sample_clip","name":clip["name"],"time":0}),
            ],
            false,
        )?;
        positions(&self.mesh, &replies[1])
    }
    fn scores(&self, doc: &Path, tool: &Path) -> Result<Vec<Score>> {
        self.clips
            .iter()
            .map(|c| {
                let p = self.pose(doc, tool, c)?;
                Ok(Score {
                    skin: self.skin.stretch(&p),
                    top: self.top.stretch(&p),
                })
            })
            .collect()
    }
    fn family(&self, scores: &[Score]) -> String {
        let mut families = BTreeMap::new();
        for (clip, score) in self.clips.iter().zip(scores) {
            let name = clip["name"]
                .as_str()
                .unwrap_or_default()
                .split('@')
                .next()
                .unwrap_or_default();
            let pair = families.entry(name).or_insert((0.0_f64, 0.0_f64));
            pair.0 = pair.0.max(score.skin);
            pair.1 = pair.1.max(score.top);
        }
        families
            .iter()
            .map(|(name, (s, t))| format!("{name} {s:.3}/{t:.3}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
    fn shape(&self, doc: &Path, tool: &Path, driver: &Driver, max: f64) -> Result<Value> {
        let mut edges = vec![];
        for clip in &self.clips {
            let local = rotations(clip)?;
            let turn = local.get(driver.bone).copied().unwrap_or(Quat::IDENTITY);
            let u = (angle(turn, driver.axis) / driver.angle).clamp(0., 1.);
            let weight = u * u * (3. - 2. * u);
            if weight < 0.05 {
                continue;
            }
            let inverse = parent(&self.bones, &local, driver.bone)?.inverse();
            let pos = self.pose(doc, tool, clip)?;
            for band in [&self.skin, &self.top] {
                for &(a, b, length) in &band.links {
                    let mobile = (band.free.contains(&a), band.free.contains(&b));
                    if mobile != (false, false) {
                        edges.push(band::Constraint {
                            edge: (a, b),
                            offset: inverse * (pos[a] - pos[b]),
                            limit: length * max,
                            weight,
                            mobile,
                        });
                    }
                }
            }
        }
        let adjusted = band::solve(self.mesh.pos.len(), &edges);
        let mut deltas = json!({});
        for i in self.skin.ids.union(&self.top.ids).copied() {
            let delta = adjusted[i];
            if delta.length() > 5e-7 {
                deltas[self.mesh.ids[i].to_string()] =
                    json!(delta.map(|x| (x * 1e6).round_ties_even() / 1e6));
            }
        }
        let trigger = (driver.angle * 1000.).round_ties_even() / 1000.;
        let name = format!("skel4_neck_{}{:.0}", driver.key, driver.angle.abs());
        Ok(
            json!({"command":"add_corrective_shape","name":name,"bone":driver.bone,"axis":driver.axis,"trigger_deg":trigger,"falloff_deg":trigger.abs(),"deltas":deltas}),
        )
    }
}
struct Driver {
    bone: &'static str,
    axis: Vec3,
    angle: f64,
    key: String,
}
fn choose(local: &HashMap<String, Quat>, previous: &HashMap<String, f64>) -> Option<Driver> {
    let mut choices = vec![];
    for bone in ["neck_1", "neck_2", "head"] {
        let Some(&rotation) = local.get(bone) else {
            continue;
        };
        for (kind, axis) in [("side", Vec3::Z), ("twist", Vec3::Y), ("flex", Vec3::X)] {
            let angle = angle(rotation, axis);
            let key = format!("{bone}_{kind}_{}", if angle > 0. { "p" } else { "n" });
            if angle.abs() >= 3. && angle.abs() >= 1.25 * previous.get(&key).unwrap_or(&0.) {
                choices.push(Driver {
                    bone,
                    axis,
                    angle,
                    key,
                });
            }
        }
    }
    choices.into_iter().max_by(|a, b| {
        a.angle
            .abs()
            .total_cmp(&b.angle.abs())
            .then(a.key.cmp(&b.key))
    })
}
fn selected(args: &Args) -> Result<Vec<Value>> {
    let table: Value = serde_json::from_slice(&fs::read(&args.clips)?)?;
    let clips: Vec<_> = ["production", "look", "clips"]
        .iter()
        .filter_map(|k| table[k].as_array())
        .flatten()
        .filter(|c| {
            args.poses.is_empty()
                || args
                    .poses
                    .iter()
                    .any(|p| c["name"].as_str().is_some_and(|n| n.starts_with(p)))
        })
        .cloned()
        .collect();
    Ok(clips)
}
fn workspace(args: &Args) -> Result<PathBuf> {
    let work = args.out.with_file_name(format!(
        "{}_work",
        args.out.file_stem().ok_or("output")?.to_string_lossy()
    ));
    fs::create_dir_all(&work)?;
    Ok(work)
}
fn main() -> Result<()> {
    let args = Args::parse();
    if args.max < 1. {
        return Err("max stretch must be at least one".into());
    }
    let work = workspace(&args)?;
    let mut log = fs::File::create(args.out.with_extension("log"))?;
    macro_rules! say{($($t:tt)*)=>{{let s=format!($($t)*);println!("{s}");writeln!(log,"{s}")?;}}}
    let tool = &args.mesh_do;
    let (doc, mesh) = export(tool, &args.doc)?;
    let skin = Band::new(&mesh, &doc, "body")?;
    let top = Band::new(&mesh, &doc, &args.top)?;
    say!(
        "neck: {} skin and {} top edges; band {} skin vertices ({} free), {} top vertices",
        skin.measure.len(),
        top.measure.len(),
        skin.ids.len(),
        skin.free.len(),
        top.ids.len()
    );
    let clips = selected(&args)?;
    say!("{} poses", clips.len());
    if clips.is_empty() {
        return Err("no matching poses".into());
    }
    let judge = Judge {
        mesh,
        skin,
        top,
        clips,
        bones: doc["mesh"]["bones"].as_array().ok_or("bones")?.clone(),
    };
    let current = work.join("cur.gmesh");
    fs::copy(&args.doc, &current)?;
    let mut scores = judge.scores(&current, tool)?;
    say!(
        "before: worst {:.3}; {}",
        worst(&scores),
        judge.family(&scores)
    );
    let mut rejected = HashSet::new();
    let mut previous = HashMap::new();
    let mut names = vec![];
    for round in 0..args.rounds {
        let Some(i) = (0..scores.len())
            .filter(|i| !rejected.contains(i))
            .max_by(|&a, &b| {
                scores[a]
                    .worst()
                    .total_cmp(&scores[b].worst())
                    .then(b.cmp(&a))
            })
        else {
            break;
        };
        if scores[i].worst() <= args.max {
            say!("round {round}: every pose within {}", args.max);
            break;
        }
        let clip = &judge.clips[i];
        let local = rotations(clip)?;
        let Some(driver) = choose(&local, &previous) else {
            rejected.insert(i);
            say!("round {round}: {} has no free driver", clip["name"]);
            continue;
        };
        let shape = judge.shape(&current, tool, &driver, args.max)?;
        let trial = work.join(format!("trial_{round}.gmesh"));
        fs::copy(&current, &trial)?;
        run(tool, &trial, std::slice::from_ref(&shape), true)?;
        let candidate = judge.scores(&trial, tool)?;
        say!(
            "round {round}: {} -> shape {}, {} vertices; worst {:.3} -> {:.3}",
            clip["name"],
            shape["name"],
            shape["deltas"].as_object().map_or(0, serde_json::Map::len),
            worst(&scores),
            worst(&candidate)
        );
        if worst(&candidate) > worst(&scores) + 1e-4
            || candidate[i].worst() >= scores[i].worst() - 1e-3
        {
            rejected.insert(i);
            say!("  not kept");
            continue;
        }
        previous.insert(driver.key, driver.angle.abs());
        names.push(shape["name"].clone());
        fs::rename(trial, &current)?;
        scores = candidate;
    }
    say!(
        "after: worst {:.3}; {}",
        worst(&scores),
        judge.family(&scores)
    );
    say!("shapes: {}", json!(names));
    fs::copy(current, args.out)?;
    Ok(())
}
