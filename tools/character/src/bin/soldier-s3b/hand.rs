mod probe;
use super::{
    array, export, fs, index, json, mean, mirror, number, positions, read, roots, rows, run, swap,
    text, write, BTreeSet, HashMap, Mesh, Path, PathBuf, Result, Subcommand, Value, Vec3, Weights,
};
use genos_character::{
    geometry::{bounds, edges},
    skin::weights,
    Mat3, Quat,
};
use std::process::Command;
#[derive(clap::Args)]
pub struct Args {
    #[arg(long, default_value = "genos-debug/soldier/s3b/posed/pose_clips.json")]
    clips: PathBuf,
    #[arg(long, default_value = "target/release/examples/mesh_do")]
    mesh_do: PathBuf,
    #[command(subcommand)]
    mode: Mode,
}
#[derive(Subcommand)]
enum Mode {
    Probe {
        doc: PathBuf,
        #[arg(required = true)]
        poses: Vec<String>,
        #[arg(long)]
        detail: bool,
    },
    Apply {
        doc: PathBuf,
        spec: PathBuf,
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
    },
    Check {
        doc: PathBuf,
        #[arg(long, default_value = "normal,extreme")]
        sets: String,
    },
}
struct Model<'a> {
    tool: &'a Path,
    path: &'a Path,
    doc: Value,
    m: Mesh,
    clips: Value,
    w: HashMap<u64, Weights>,
}
impl Model<'_> {
    fn clip(&self, name: &str) -> Result<Value> {
        Ok(["normal", "extreme", "production"]
            .iter()
            .filter_map(|s| self.clips[s].as_array())
            .flatten()
            .find(|v| v["name"] == name)
            .ok_or_else(|| format!("missing pose {name}"))?
            .clone())
    }
    fn rotation(&self, pose: &str, bone: &str) -> Result<Quat> {
        let b = array(&self.doc["mesh"]["bones"])?
            .iter()
            .find(|b| b["name"] == bone)
            .ok_or("missing driver bone")?;
        let Some(key) = b["parent"].as_str() else {
            return Ok(Quat::IDENTITY);
        };
        let mut ids = vec![];
        for threshold in [0.999, 0.9, 0.7, 0.5] {
            ids = self
                .m
                .ids
                .iter()
                .enumerate()
                .filter_map(|(i, id)| {
                    self.w
                        .get(id)?
                        .get(key)
                        .filter(|&&x| x > threshold)
                        .map(|_| i)
                })
                .collect();
            if ids.len() >= 20 {
                break;
            }
        }
        if ids.len() < 3 {
            println!("{key}: too few weighted vertices, using rest frame");
            return Ok(Quat::IDENTITY);
        }
        let result = run(
            self.tool,
            self.path,
            &[self.clip(pose)?, sample(pose)],
            false,
        )?;
        let posed = positions(&self.m, &result[1])?;
        let centered = |points: &[Vec3]| {
            let mut p = ids.iter().map(|&i| points[i]).collect::<Vec<_>>();
            let c = mean(&p);
            for x in &mut p {
                *x -= c;
            }
            p
        };
        let rest = centered(&self.m.pos);
        let target = centered(&posed);
        // Fit a proper rotation by iterating the polar factor on the covariance.
        let mut cov = Mat3::ZERO;
        for (a, b) in rest.iter().zip(target) {
            cov += Mat3::from_cols(b * a.x, b * a.y, b * a.z);
        }
        let mut q = Quat::IDENTITY;
        for _ in 0..1000 {
            let r = Mat3::from_quat(q);
            let torque = (0..3).map(|i| r.col(i).cross(cov.col(i))).sum::<Vec3>();
            let scale = (0..3).map(|i| r.col(i).dot(cov.col(i))).sum::<f64>().abs();
            let turn = torque / (scale + 1e-20);
            if turn.length() < 1e-13 {
                break;
            }
            q = (Quat::from_scaled_axis(turn) * q).normalize();
        }
        Ok(q)
    }
    fn mirror_command(&self, cmd: &mut Value, root: &[String]) -> Result<()> {
        if cmd["by"] == "ids" {
            for id in rows(&mut cmd["vertices"])? {
                let i = index(&self.m, id)?;
                let target = mirror(self.m.pos[i]);
                let closest = self
                    .m
                    .tree(&swap(&root[i]))?
                    .into_iter()
                    .min_by(|&a, &b| {
                        target
                            .distance_squared(self.m.pos[a])
                            .total_cmp(&target.distance_squared(self.m.pos[b]))
                    })
                    .ok_or("no twin")?;
                *id = json!(self.m.ids[closest]);
            }
        } else {
            if let Some(key) = cmd["name"].as_str() {
                cmd["name"] = json!(swap(key));
            }
            if cmd["center"].is_array() {
                cmd["center"][0] = json!(-number(&cmd["center"][0])?);
            }
        }
        Ok(())
    }
    fn stroke(&self, s: &Value, right: bool, root: &[String]) -> Result<Vec<Value>> {
        let driver = &s["driver"];
        let key = text(&driver["bone"])?;
        let bone = if right && key.ends_with("_l") {
            swap(key)
        } else {
            key.to_owned()
        };
        let name = format!("{}{}", text(&s["name"])?, if right { "_r" } else { "" });
        let base = format!("before_{name}");
        let rotation = self.rotation(text(&s["pose"])?, &bone)?;
        let mut cmds = vec![json!({"command":"checkpoint","name":base})];
        for st in array(&s["strokes"])? {
            let delta: Vec3 = serde_json::from_value(st["delta"].clone())?;
            let local = rotation.inverse() * if right { mirror(delta) } else { delta };
            for mut cmd in array(&st["select"])?.iter().cloned() {
                if right {
                    self.mirror_command(&mut cmd, root)?;
                }
                cmds.push(cmd);
            }
            let mut mv = json!({"command":"select_move","delta":local.map(|x|(x*1e7).round_ties_even()/1e7)});
            if st["radius"].as_f64().is_some_and(|v| v > 0.) {
                mv["proportional"] = json!({"radius":st["radius"],"falloff":st["falloff"].as_str().unwrap_or("smooth"),"connected":st["connected"].as_bool().unwrap_or(true)});
            }
            cmds.push(mv);
        }
        let axis: Vec3 = serde_json::from_value(driver["axis"].clone())?;
        let trigger = number(&driver["trigger_deg"])?;
        cmds.push(json!({"command":"add_corrective_shape","name":name,"bone":bone,"axis":if right{-mirror(axis)}else{axis},"trigger_deg":trigger,"falloff_deg":driver["falloff_deg"].as_f64().unwrap_or(trigger.abs()*0.5),"base":base}));
        Ok(cmds)
    }
    fn apply(&self, spec: &Value, only: &[String]) -> Result<()> {
        let root = roots(&self.m, &self.doc)?;
        let dir = tempfile::tempdir_in(self.path.parent().ok_or("missing directory")?)?;
        let path = dir
            .path()
            .join(self.path.file_name().ok_or("missing filename")?);
        fs::copy(self.path, &path)?;
        let mut recorded = BTreeSet::new();
        for s in array(spec)? {
            if (!only.is_empty() && !only.iter().any(|n| s["name"] == *n))
                || array(&s["strokes"])?.is_empty()
            {
                continue;
            }
            for right in [false, true] {
                if right && s["mirror"] != true {
                    continue;
                }
                let cmds = self.stroke(s, right, &root)?;
                let replies = run(self.tool, &path, &cmds, true)?;
                let reply = replies.last().ok_or("missing shape")?;
                println!(
                    "{}: {} vertices, largest offset {:.1} mm",
                    cmds[cmds.len() - 1]["name"],
                    reply["vertices"],
                    1000. * number(&reply["max_offset"])?
                );
                recorded.insert(text(&cmds[0]["name"])?.to_owned());
            }
        }
        clean(self.tool, &path, &recorded)?;
        fs::rename(path, self.path)?;
        let history = self.path.with_extension("gmesh.history.json");
        if history.exists() {
            fs::remove_file(history)?;
        }
        Ok(())
    }
}
pub(super) fn clean(tool: &Path, path: &Path, recorded: &BTreeSet<String>) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir
        .path()
        .join(path.file_name().ok_or("missing filename")?)
        .with_extension("json");
    run(tool, path, &[json!({"command":"save","path":file})], false)?;
    let mut doc = read(&file)?;
    let mesh = &mut doc["mesh"];
    rows(&mut mesh["checkpoints"])?
        .retain(|c| !c["name"].as_str().is_some_and(|n| recorded.contains(n)));
    if mesh["current_checkpoint"]
        .as_str()
        .is_some_and(|n| recorded.contains(n))
    {
        mesh["current_checkpoint"] = Value::Null;
    }
    write(&file, &doc)?;
    run(tool, &file, &[json!({"command":"save","path":path})], false)?;
    Ok(())
}
fn sample(name: &str) -> Value {
    json!({"command":"sample_clip","name":name,"time":0})
}
pub fn execute(args: &Args) -> Result<()> {
    let path = match &args.mode {
        Mode::Check { doc, sets } => {
            let out = doc.with_file_name("posed");
            let status = Command::new("cargo")
                .args([
                    "run",
                    "-q",
                    "--release",
                    "-p",
                    "genos-character-animation",
                    "--bin",
                    "posed-check",
                    "--",
                ])
                .arg(doc)
                .args(["--sets", sets, "--out"])
                .arg(out)
                .arg("--mesh-do")
                .arg(&args.mesh_do)
                .status()?;
            return if status.success() {
                Ok(())
            } else {
                Err("posed check failed".into())
            };
        }
        Mode::Probe { doc, .. } | Mode::Apply { doc, .. } => doc,
    };
    let (doc, m) = export(&args.mesh_do, path)?;
    let w = weights(&doc)?.into_iter().collect();
    let model = Model {
        tool: &args.mesh_do,
        path,
        doc,
        m,
        w,
        clips: read(&args.clips)?,
    };
    match &args.mode {
        Mode::Apply { spec, only, .. } => model.apply(&read(spec)?, only),
        Mode::Probe { poses, detail, .. } => model.probe(poses, *detail),
        Mode::Check { .. } => Ok(()),
    }
}
