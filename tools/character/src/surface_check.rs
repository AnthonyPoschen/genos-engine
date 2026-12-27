//! Check clothed character poses for disconnected or flipped patches and exposed skin.
mod cover;
mod rotation;
use crate::{
    author,
    geometry::{bounds, edges, mean},
    layer_gaps::Mesh,
    Mat3, Result, Vec3,
};
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
fn round(value: f64, scale: f64) -> f64 {
    (value * scale).round_ties_even() / scale
}
fn center(points: &[Vec3], face: &[usize]) -> Vec3 {
    face.iter().map(|&i| points[i]).sum::<Vec3>() / face.len().to_f64().unwrap_or_default()
}
fn normal(points: &[Vec3], face: &[usize]) -> Vec3 {
    let c = center(points, face);
    face.iter()
        .zip(face.iter().cycle().skip(1))
        .map(|(&i, &j)| (points[i] - c).cross(points[j] - c))
        .sum()
}
struct Region {
    name: String,
    hiders: BTreeSet<String>,
    hidden: Vec<usize>,
    own: Vec<bool>,
}
struct Inspection<'a> {
    mesh: &'a Mesh,
    drawn: Vec<usize>,
    kit: Vec<usize>,
    regions: Vec<Region>,
    leaf: Vec<String>,
    garment_edges: BTreeSet<(usize, usize)>,
    all_edges: BTreeSet<(usize, usize)>,
    touch: Vec<Vec<usize>>,
}
type Hiders = BTreeMap<String, BTreeSet<String>>;
fn options(doc: &Value, mesh: &Mesh) -> Result<(BTreeSet<usize>, Hiders)> {
    let mut active = BTreeSet::new();
    let mut hiders = BTreeMap::new();
    for slot in doc["mesh"]["slots"].as_array().ok_or("missing slots")? {
        for option in slot["options"].as_array().ok_or("slot options")? {
            let parts = option["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str);
            if option["name"] == *slot.get("active").unwrap_or(&slot["default"]) {
                for name in parts.clone() {
                    active.extend(mesh.tree(name)?);
                }
            }
            if option["name"] == slot["default"] {
                for name in option["hides"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    hiders
                        .entry(name.to_owned())
                        .or_insert_with(BTreeSet::new)
                        .extend(parts.clone().map(str::to_owned));
                }
            }
        }
    }
    Ok((active, hiders))
}
impl<'a> Inspection<'a> {
    fn new(mesh: &'a Mesh, doc: &Value, worn: &Value, only_worn: bool) -> Result<Self> {
        let body = mesh.tree("body")?;
        let mut leaf = vec!["?".to_owned(); mesh.pos.len()];
        let mut parts: Vec<_> = doc["mesh"]["parts"]
            .as_array()
            .ok_or("parts")?
            .iter()
            .collect();
        parts.sort_by_key(|v| std::cmp::Reverse(v["vertices"].as_array().map_or(0, Vec::len)));
        for p in parts {
            let name = p["name"].as_str().ok_or("part name")?;
            for i in mesh.direct(name)? {
                name.clone_into(&mut leaf[i]);
            }
        }
        let (active, mut hiders) = options(doc, mesh)?;
        let mut omitted = vec![false; mesh.faces.len()];
        let mut regions = vec![];
        for name in worn["regions"]
            .as_object()
            .into_iter()
            .flat_map(|v| v.keys())
        {
            let part = mesh.tree(name)?;
            let mut hidden = vec![];
            for (i, face) in mesh.faces.iter().enumerate() {
                if face.iter().all(|id| part.contains(id)) {
                    hidden.push(i);
                    omitted[i] = true;
                }
            }
            if hidden.is_empty() {
                continue;
            }
            let mut parent = name.as_str();
            while let Some(next) = mesh.parts[parent]["parent"].as_str() {
                parent = next;
            }
            let mut vertices = mesh.tree(parent)?;
            vertices.extend(&body);
            let own = mesh
                .faces
                .iter()
                .map(|face| face.iter().all(|v| vertices.contains(v)))
                .collect();
            regions.push(Region {
                name: name.clone(),
                hiders: hiders.remove(name).unwrap_or_default(),
                hidden,
                own,
            });
        }
        let drawn: Vec<_> = (0..mesh.faces.len()).filter(|&i| !omitted[i]).collect();
        let kit: Vec<_> = drawn
            .iter()
            .copied()
            .filter(|&i| {
                mesh.faces[i]
                    .iter()
                    .all(|v| !body.contains(v) && (!only_worn || active.contains(v)))
            })
            .collect();
        let mut touch = vec![vec![]; mesh.pos.len()];
        for &i in &kit {
            for &v in &mesh.faces[i] {
                touch[v].push(i);
            }
        }
        let garment_edges = edges(
            &kit.iter()
                .map(|&i| mesh.faces[i].clone())
                .collect::<Vec<_>>(),
        );
        Ok(Self {
            mesh,
            drawn,
            kit,
            regions,
            leaf,
            garment_edges,
            all_edges: edges(&mesh.faces),
            touch,
        })
    }
    fn flipped(&self, points: &[Vec3]) -> Vec<usize> {
        let mut covariance = vec![Mat3::ZERO; points.len()];
        let rest = &self.mesh.pos;
        for &(i, j) in &self.all_edges {
            let start = rest[j] - rest[i];
            let end = points[j] - points[i];
            let update = Mat3::from_cols(end * start.x, end * start.y, end * start.z);
            covariance[i] += update;
            covariance[j] += update;
        }
        let mut turned = vec![];
        for &i in &self.kit {
            let face = &self.mesh.faces[i];
            let fit = face.iter().fold(Mat3::ZERO, |m, &v| m + covariance[v]);
            if (rotation::align(fit) * normal(rest, face)).dot(normal(points, face)) < 0. {
                turned.push(i);
            }
        }
        turned
    }
    fn patch(
        &self,
        points: &[Vec3],
        vertices: &BTreeSet<usize>,
        changes: &[(usize, f64)],
        turned: &[usize],
    ) -> Value {
        let rest: Vec<_> = vertices.iter().map(|&i| self.mesh.pos[i]).collect();
        let (lo, hi) = bounds(&rest);
        let mut names = BTreeMap::new();
        let mut contact = BTreeSet::new();
        for &v in vertices {
            let entry = names
                .entry(&self.leaf[v])
                .or_insert((0, std::cmp::Reverse(v)));
            entry.0 += 1;
            contact.extend(self.touch[v].iter().copied());
        }
        let part = names.into_iter().max_by_key(|v| v.1).map(|v| v.0);
        let area = contact
            .iter()
            .map(|&i| &self.mesh.faces[i])
            .filter(|face| face.iter().filter(|v| vertices.contains(v)).count() >= 2)
            .map(|face| normal(points, face).length() / 2.)
            .sum::<f64>();
        let errors: Vec<_> = changes
            .iter()
            .filter(|(v, _)| vertices.contains(v))
            .collect();
        let change = errors.iter().map(|e| e.1).fold(0., f64::max);
        let flipped = turned
            .iter()
            .filter(|&&i| vertices.contains(&self.mesh.faces[i][0]))
            .count();
        json!({"part":part,"edges":errors.len(),"flipped":flipped,"area_cm2":round(area*1e4,100.),"visible":area>=2e-4||errors.len()+flipped>=3,
      "change_mm":round(change*1000.,10.),"span_mm":round((hi-lo).length()*1000.,10.),"centre":mean(&rest).map(|v|round(v,1000.))})
    }
    fn tears(&self, points: &[Vec3]) -> Value {
        let mut bad = vec![];
        let mut links = BTreeMap::new();
        let mut link = |i, j| {
            links.entry(i).or_insert_with(Vec::new).push(j);
            links.entry(j).or_insert_with(Vec::new).push(i);
        };
        let (mut min, mut max) = (f64::INFINITY, 0_f64);
        for &(i, j) in &self.garment_edges {
            let before = self.mesh.pos[i].distance(self.mesh.pos[j]);
            let after = points[i].distance(points[j]);
            let ratio = after / before.max(1e-9);
            min = min.min(ratio);
            max = max.max(ratio);
            if !(0.5..=1.6).contains(&ratio) {
                link(i, j);
                bad.push((i, (after - before).abs()));
            }
        }
        let turned = self.flipped(points);
        for &i in &turned {
            let face = &self.mesh.faces[i];
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                link(a, b);
            }
        }
        let mut faults = vec![];
        while let Some((&i, _)) = links.first_key_value() {
            let mut stack = vec![i];
            let mut vertices = BTreeSet::new();
            while let Some(v) = stack.pop() {
                if let Some(adjacent) = links.remove(&v) {
                    stack.extend(adjacent);
                    vertices.insert(v);
                }
            }
            faults.push(self.patch(points, &vertices, &bad, &turned));
        }
        faults.sort_by_key(|v| {
            std::cmp::Reverse((
                v["visible"] == true,
                v["edges"].as_u64().unwrap_or_default() + v["flipped"].as_u64().unwrap_or_default(),
            ))
        });
        let visible = faults.iter().filter(|v| v["visible"] == true).count();
        json!({"visible":visible,"small":faults.len()-visible,"edges":bad.len(),"flipped":turned.len(),"max_ratio":max,"min_ratio":min,"faults":faults})
    }
}

fn print_faults(
    report: &Value,
    list: usize,
    only_worn: bool,
    counts: &mut BTreeMap<String, usize>,
) {
    let mut remaining = list;
    for fault in report["tears"]["faults"].as_array().into_iter().flatten() {
        let visible = fault["visible"] == true;
        let name = fault["part"].as_str().unwrap_or("?");
        if visible {
            *counts.entry(name.into()).or_default() += 1;
        } else if only_worn {
            continue;
        }
        if remaining > 0 {
            let tag = if visible { "tear" } else { "info" };
            println!(
                "       {tag} {name}: {} edges, {} flipped, {} cm2, change {} mm, span {} mm at {}",
                fault["edges"],
                fault["flipped"],
                fault["area_cm2"],
                fault["change_mm"],
                fault["span_mm"],
                fault["centre"]
            );
            remaining -= 1;
        }
    }
    let mut missed: Vec<_> = report["exposed"]
        .as_object()
        .into_iter()
        .flatten()
        .collect();
    missed.sort_by_key(|(_, v)| std::cmp::Reverse(v["faces"].as_u64()));
    if !only_worn || list > 0 {
        for (name, v) in missed.iter().take(3) {
            println!(
                "       exposed {name}: {} of {} near {}",
                v["faces"], v["of"], v["centre"]
            );
        }
    }
}
pub type Totals = BTreeMap<String, (usize, usize, usize)>;
/// Sample clips in bounded batches to avoid retaining the whole posed vertex table.
/// # Errors
/// Returns mesh, pose, command and file errors.
pub fn inspect(
    tool: &Path,
    doc: &Path,
    groups: &[(&str, Vec<Value>)],
    out: &Path,
    list: usize,
    only_worn: bool,
) -> Result<Totals> {
    let (source, mesh) = author::export(tool, doc)?;
    let worn = author::run(tool, doc, &[json!({"command":"worn"})], false)?;
    let model = Inspection::new(&mesh, &source, &worn[0], only_worn)?;
    let mut report = json!({});
    let mut totals = Totals::new();
    if only_worn {
        println!(
            "worn kit faces {}, regions {}",
            model.kit.len(),
            model.regions.len()
        );
    } else {
        let (count, rest) = model.exposed(&mesh.pos);
        println!("surface: {} drawn kit faces, {} edges, {} hidden faces in {} regions, rest exposed {count}",model.kit.len(),model.garment_edges.len(),mesh.faces.len()-model.drawn.len(),model.regions.len());
        report["rest_exposed"] = rest;
    }
    let mut counts = BTreeMap::new();
    let mut worst = 0;
    for (group, clips) in groups {
        let mut sum = (0, 0, 0);
        for chunk in clips.chunks(4) {
            let mut commands = chunk.to_vec();
            commands.extend(
                chunk
                    .iter()
                    .map(|c| json!({"command":"sample_clip","name":c["name"],"time":0})),
            );
            let replies = author::run(tool, doc, &commands, false)?;
            for (clip, reply) in chunk.iter().zip(&replies[chunk.len()..]) {
                let name = clip["name"].as_str().ok_or("clip name")?;
                let points = author::positions(&mesh, reply)?;
                let tears = model.tears(&points);
                let (count, miss) = model.exposed(&points);
                let visible: usize = serde_json::from_value(tears["visible"].clone())?;
                let small: usize = serde_json::from_value(tears["small"].clone())?;
                sum.0 += visible;
                sum.1 += count;
                sum.2 += small;
                worst = worst.max(visible);
                let flag = if visible + count == 0 { "ok" } else { "FAIL" };
                println!("  {group:8} {name:28} {flag:4} tear patches {visible:3} (small {small:3}, edges {}, flipped {}, stretch {:.2}-{:.2}) exposed {count}",tears["edges"],tears["flipped"],tears["min_ratio"].as_f64().unwrap_or_default(),tears["max_ratio"].as_f64().unwrap_or_default());
                report[name] = json!({"tears":tears,"exposed":miss});
                print_faults(&report[name], list, only_worn, &mut counts);
            }
        }
        if only_worn {
            println!(
                "total tears {} exposed {}, worst pose tears {worst}",
                sum.0, sum.1
            );
        }
        totals.insert((*group).into(), sum);
    }
    if only_worn {
        let mut names: Vec<_> = counts.into_iter().collect();
        names.sort_by_key(|v| std::cmp::Reverse(v.1));
        println!(
            "by part: {}",
            names
                .iter()
                .take(20)
                .map(|(name, count)| format!("{name} {count}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    fs::write(
        out.join(if only_worn {
            "wear_probe.json"
        } else {
            "surface.json"
        }),
        serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(totals)
}
