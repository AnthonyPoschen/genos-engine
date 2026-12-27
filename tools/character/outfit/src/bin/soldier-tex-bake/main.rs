use genos_character_outfit::tex::{config, uv_islands, uvs, Ownership, UV};
use genos_character_outfit::tops::{array, fan_normals, strings};
use genos_character_outfit::{
    args, edges, flag, fs, id, json, list, num, option, read, save, Body, HashMap, HashSet, Path,
    PathBuf, Result, Value, Vec3,
};
use serde::Deserialize;
use std::process::Command;
mod atlas;
mod layers;
mod maps;
struct Job {
    out: PathBuf,
    binary: String,
    params: Vec<String>,
    size: usize,
    skip: bool,
}
#[derive(Deserialize)]
struct Run {
    name: String,
    atlas: String,
    low: Vec<String>,
    high: Value,
    #[serde(skip)]
    faces: Vec<usize>,
    #[serde(skip)]
    bare: bool,
}
struct Scene {
    body: Body,
    owners: Ownership,
    uv: UV,
    normals: Vec<Vec3>,
    island: Vec<usize>,
    groups: Vec<String>,
    spacing: Vec<f64>,
    bare: Vec<f64>,
}
fn subset(doc: &Value, body: &Body, keep: &[usize], uv: bool) -> Result<Value> {
    let ids: HashSet<_> = keep.iter().map(|&k| body.faces[k].0).collect();
    let mut result = json!({"format":doc["format"],"version":doc["version"],"mesh":{}});
    for (key, value) in doc["mesh"].as_object().ok_or("invalid mesh")? {
        result["mesh"][key] = match key.as_str() {
            "uvs" if !uv => json!([]),
            "faces" | "uvs" => json!(list(value)?
                .iter()
                .filter(|v| id(&v[0]).is_ok_and(|i| ids.contains(&i)))
                .collect::<Vec<_>>()),
            "checkpoints" | "correctives" | "seams" | "slots" | "references" | "clips"
            | "weights" | "bones" | "saved_selections" | "mask" | "regions" | "feature_lines"
            | "part_seams"
                if value.is_array() =>
            {
                json!([])
            }
            "current_checkpoint" => Value::Null,
            "groups" if value.is_object() => json!({"list":[],"active":[],"mirrors":[]}),
            _ => value.clone(),
        };
    }
    Ok(result)
}
impl Job {
    fn build(
        &self,
        doc: &Value,
        scene: &Scene,
        cfg: &Value,
        name: &str,
        low: &[usize],
        high: &[usize],
    ) -> Result {
        let dir = self.out.join("runs").join(name);
        fs::create_dir_all(&dir)?;
        if self.skip {
            return Ok(());
        }
        let out = dir.join("out");
        save(dir.join("cage.json"), &subset(doc, &scene.body, low, true)?)?;
        save(
            dir.join("master.json"),
            &subset(doc, &scene.body, high, false)?,
        )?;
        let mut cmd = Command::new(&self.binary);
        cmd.arg("--source").arg(&dir).arg("--out").arg(&out).args([
            "--name",
            name,
            "--size",
            &self.size.to_string(),
            "--format",
            "json",
        ]);
        for field in [
            "cage_offset",
            "max_distance",
            "ao_radius",
            "ao_samples",
            "padding",
        ] {
            cmd.arg(format!("--{}", field.replace('_', "-")))
                .arg(cfg["bake"][field].to_string());
        }
        let mut materials = HashMap::new();
        for p in list(&doc["mesh"]["parts"])? {
            if let Some(m) = p["material"].as_str().or_else(|| {
                p["material"]["path"]
                    .as_str()
                    .and_then(|s| Path::new(s).file_stem()?.to_str())
            }) {
                materials.insert(p["name"].as_str().ok_or("invalid part")?, m);
            }
        }
        let used: HashSet<_> = high
            .iter()
            .filter_map(|&i| {
                scene
                    .owners
                    .chain(i)
                    .iter()
                    .find_map(|s| materials.get(s.as_str()).copied())
            })
            .collect();
        for param in &self.params {
            if used.contains(param.split('.').next().unwrap_or("")) {
                cmd.arg("--param").arg(param);
            }
        }
        let output = cmd.output()?;
        if !output.status.success() {
            return Err(format!(
                "genos-mesh-build {name} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        fs::remove_file(dir.join("cage.json"))?;
        fs::remove_file(dir.join("master.json"))?;
        for f in fs::read_dir(out)? {
            let item = f?;
            let path = item.path();
            if path.extension().is_some_and(|e| e == "json")
                && !item
                    .file_name()
                    .to_string_lossy()
                    .ends_with("_materials.json")
            {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
    fn runs(&self, doc: &Value, scene: &Scene, cfg: &Value) -> Result<Vec<Run>> {
        let mut runs: Vec<Run> = serde_json::from_value(cfg["runs"].clone())?;
        let roots: Vec<_> = (0..scene.body.faces.len()).map(|i| scene.root(i)).collect();
        let select = |names: &Value| -> Vec<usize> {
            let parts: HashSet<_> = strings(names).collect();
            roots
                .iter()
                .enumerate()
                .filter(|(_, n)| parts.contains(**n))
                .map(|(i, _)| i)
                .collect()
        };
        for run in &mut runs {
            run.faces = select(&json!(run.low));
            let high = if let Some(top) = run.high.as_str().and_then(|s| s.strip_prefix("worn:")) {
                let others: HashSet<_> = strings(&cfg["tops"]).filter(|s| *s != top).collect();
                roots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| !others.contains(**s))
                    .map(|(i, _)| i)
                    .collect()
            } else {
                select(&run.high)
            };
            self.build(doc, scene, cfg, &run.name, &run.faces, &high)?;
            let mut bare = run.low.clone();
            bare.extend(strings(&cfg["bare_with"]).map(str::to_owned));
            let bare = select(&json!(bare));
            if run.faces.iter().any(|&k| scene.bare[k] > 0.) && bare.len() < high.len() {
                run.bare = true;
                self.build(
                    doc,
                    scene,
                    cfg,
                    &format!("{}_bare", run.name),
                    &run.faces,
                    &bare,
                )?;
            }
        }
        Ok(runs)
    }
}
impl Scene {
    fn root(&self, k: usize) -> &str {
        if self.owners.owners[k].is_none() {
            "body"
        } else {
            self.owners.root(k)
        }
    }
    fn new(doc: &Value, cfg: &Value, size: usize) -> Result<Self> {
        let body = Body::parse(doc)?;
        let owners = Ownership::new(&body)?;
        let uv = uvs(doc)?;
        let normals = fan_normals(
            &body.pos,
            &body.faces.iter().map(|(_, f)| f.clone()).collect(),
        );
        let mut island = vec![0; body.faces.len()];
        for (i, faces) in uv_islands(&body, &uv)?.into_iter().enumerate() {
            for k in faces {
                island[k] = i + 1;
            }
        }
        let mut groups = vec![];
        let mut spacing = vec![];
        let mut by_vertex = vec![vec![]; body.pos.len()];
        let mut ring = vec![99; body.faces.len()];
        let mut frontier = vec![];
        for (k, (fid, face)) in body.faces.iter().enumerate() {
            groups.push(owners.group(cfg, k));
            let p = body.pos[face[0]];
            let area = (1..face.len() - 1)
                .map(|j| {
                    0.5 * (body.pos[face[j]] - p)
                        .cross(body.pos[face[j + 1]] - p)
                        .length()
                })
                .sum::<f64>();
            let uv_area = 0.5
                * edges(face)
                    .map(|(i, j)| uv[&(*fid, i)].perp_dot(uv[&(*fid, j)]))
                    .sum::<f64>()
                    .abs();
            spacing.push((area / (uv_area * num(size) * num(size)).max(1e-18)).sqrt());
            for &v in face {
                by_vertex[v].push(k);
            }
            if owners.chain(k).iter().any(|s| s.contains("_under_")) {
                ring[k] = 0;
                frontier.push(k);
            }
        }
        let rings = id(&cfg["bare_rings"])?;
        for step in 1..=rings {
            let mut next = vec![];
            for k in frontier {
                for &v in &body.faces[k].1 {
                    for &j in &by_vertex[v] {
                        if ring[j] > step {
                            ring[j] = step;
                            next.push(j);
                        }
                    }
                }
            }
            frontier = next;
        }
        let bare = ring
            .into_iter()
            .map(|r| ((num(rings) + 1. - num(r)) / 2.).clamp(0., 1.))
            .collect();
        Ok(Self {
            body,
            owners,
            uv,
            normals,
            island,
            groups,
            spacing,
            bare,
        })
    }
}
fn main() -> Result {
    let Some(mut a)=args("soldier-tex-bake DOC [--config PATH] [--out genos-debug/soldier/tex/bake] [--param material.parameter=value ...] [--mesh-build PATH] [--size N] [--skip-build]")else{return Ok(())};
    let cfg = config(&mut a)?;
    let mut params = vec![];
    while a.iter().any(|v| v == "--param") {
        params.push(option(&mut a, "--param", String::new())?);
    }
    let job = Job {
        out: option(
            &mut a,
            "--out",
            PathBuf::from("genos-debug/soldier/tex/bake"),
        )?,
        binary: option(
            &mut a,
            "--mesh-build",
            String::from("target/release/genos-mesh-build"),
        )?,
        params,
        size: option(&mut a, "--size", id(&cfg["atlas_size"])?)?,
        skip: flag(&mut a, "--skip-build"),
    };
    let [path] = &a[..] else {
        return Err("expected doc".into());
    };
    let mut doc = read(path)?;
    for part in array(&mut doc["mesh"]["parts"])? {
        if let Some(m) = cfg["part_materials"].get(part["name"].as_str().ok_or("missing part")?) {
            part["material"] = m.clone();
        }
    }
    let scene = Scene::new(&doc, &cfg, job.size)?;
    let runs = job.runs(&doc, &scene, &cfg)?;
    drop(doc);
    let layers = serde_json::from_value(cfg["layers"].clone())?;
    let mut legend = json!({});
    for atlas in strings(&cfg["atlases"]) {
        job.atlas(&scene, &runs, &layers, atlas, &mut legend)?;
    }
    save(job.out.join("legend.json"), &legend)
}
