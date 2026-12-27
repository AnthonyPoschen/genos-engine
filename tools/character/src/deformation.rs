//! Bind-space patch topology shared by per-frame deformation measurements.
use crate::{Result, Vec3};
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
pub type Fields = BTreeMap<&'static str, Vec<f64>>;
pub type Limits = BTreeMap<String, f64>;
pub type Groups = BTreeMap<String, Vec<usize>>;
type Weights = HashMap<u64, Vec<(String, f64)>>;

/// Largest departure from the line segment joining the endpoints.
/// # Errors
/// Requires at least three finite points and distinct endpoints.
pub fn chord_deviation(profile: &[Vec3]) -> Result<f64> {
    if profile.len() < 3 || profile.iter().any(|p| !p.is_finite()) {
        return Err("Expected at least three finite 3D positions".into());
    }
    let chord = profile[profile.len() - 1] - profile[0];
    let norm = chord.length_squared();
    if norm <= 0. {
        return Err("Profile endpoints must be distinct".into());
    }
    Ok(profile
        .iter()
        .map(|p| {
            let off = *p - profile[0];
            off.distance(chord * (off.dot(chord) / norm).clamp(0., 1.))
        })
        .fold(0., f64::max))
}

#[expect(
    clippy::many_single_char_names,
    reason = "Opposite edges of the four ordered corners"
)]
fn roll(points: [Vec3; 4]) -> [f64; 2] {
    [0, 1].map(|i| {
        let [a, b, c, d] = [0, 1, 2, 3].map(|j| points[(i + j) % 4]);
        let axis = (c - b) + (d - a);
        let u = axis.cross(b - a);
        let v = axis.cross(c - d);
        axis.dot(u.cross(v)).atan2(u.dot(v) * axis.length())
    })
}
struct Geometry {
    u: Vec3,
    v: Vec3,
    area: f64,
    normal: Vec3,
    angles: Vec3,
}
#[expect(
    clippy::many_single_char_names,
    reason = "Triangle ABC and its local tangent basis U,V"
)]
fn geometry([a, b, c]: [Vec3; 3], face: u64) -> Result<Geometry> {
    let u = b - a;
    let v = c - a;
    let normal = u.cross(v);
    let area = normal.length();
    if !area.is_finite() || area <= 0. {
        return Err(format!("Collapsed or invalid triangle on face {face}").into());
    }
    let angles = Vec3::new(u.dot(v), (-u).dot(v - u), (-v).dot(u - v)).map(|d| area.atan2(d));
    Ok(Geometry {
        u,
        v,
        area,
        normal: normal / area,
        angles,
    })
}
fn incident(n: usize, tris: &[[usize; 3]], geo: &[Geometry]) -> Vec<f64> {
    let mut sums = vec![0.; n];
    for (tri, g) in tris.iter().zip(geo) {
        for &i in tri {
            sums[i] += g.area;
        }
    }
    sums
}
fn max_eigen(u: Vec3, v: Vec3) -> f64 {
    let a = u.length_squared();
    let b = v.length_squared();
    (a + b + (a - b).hypot(2. * u.dot(v))) * 0.5
}
fn degrees(a: Vec3, b: Vec3) -> f64 {
    a.dot(b).clamp(-1., 1.).acos().to_degrees()
}
#[derive(serde::Deserialize)]
struct Part {
    name: String,
    vertices: HashSet<u64>,
}
#[derive(serde::Deserialize)]
struct Mesh {
    vertices: Vec<(u64, f64, f64, f64)>,
    faces: Vec<(u64, Vec<u64>)>,
    #[serde(default)]
    weights: Vec<(u64, Vec<(String, f64)>)>,
    #[serde(default)]
    parts: Vec<Part>,
    #[serde(default)]
    bones: Vec<Value>,
}
struct Quad {
    first: usize,
    corners: [usize; 4],
    roll: [f64; 2],
}
pub struct DeformationScan {
    pub vertex_ids: Vec<u64>,
    pub rest: Vec<Vec3>,
    pub(crate) ids: Vec<u64>,
    pub(crate) triangles: Vec<[usize; 3]>,
    pub(crate) parents: Vec<usize>,
    loops: Vec<Vec<usize>>,
    geo: Vec<Geometry>,
    star: Vec<f64>,
    pairs: Vec<[usize; 2]>,
    quads: Vec<Quad>,
    dominant: Vec<Option<String>>,
    parts: Vec<Part>,
}
fn strongest(ids: &[u64], weights: &Weights) -> Option<String> {
    let mut sums = HashMap::new();
    let mut order = vec![];
    for id in ids {
        for (name, w) in weights.get(id).into_iter().flatten() {
            let sum = sums.entry(name).or_insert_with(|| {
                order.push(name);
                0.
            });
            *sum += w;
        }
    }
    order
        .into_iter()
        .rev()
        .max_by(|a, b| f64::total_cmp(&sums[a], &sums[b]))
        .cloned()
}
impl DeformationScan {
    /// Cache whole faces selected in the bind pose.
    /// # Errors
    /// Rejects bad IDs, invalid geometry, unknown filters and empty patches.
    #[expect(
        clippy::too_many_lines,
        reason = "Build the topology cache in selection and triangulation order"
    )]
    pub fn new(
        mesh: &Value,
        part: Option<&str>,
        bones: &[String],
        bounds: Option<[Vec3; 2]>,
    ) -> Result<Self> {
        let Mesh {
            vertices,
            faces,
            weights,
            parts,
            bones: rig,
        } = Mesh::deserialize(mesh)?;
        let weights: Weights = weights.into_iter().collect();
        let mut positions = HashMap::new();
        for (id, x, y, z) in vertices {
            if positions.insert(id, Vec3::new(x, y, z)).is_some() {
                return Err("Duplicate vertex IDs".into());
            }
        }
        let filter = part
            .map(|n| {
                parts
                    .iter()
                    .find(|p| p.name == n)
                    .ok_or_else(|| format!("Unknown part {n}"))
            })
            .transpose()?;
        for name in bones {
            if !rig.iter().any(|b| b["name"] == *name) {
                return Err(format!("Unknown bone {name}").into());
            }
        }
        if bounds.is_some_and(|[lo, hi]| !lo.is_finite() || !hi.is_finite() || lo.cmpgt(hi).any()) {
            return Err("Invalid bind-space bounds".into());
        }
        let keep = |id: &u64| {
            filter.is_none_or(|p| p.vertices.contains(id))
                && bounds.is_none_or(|[lo, hi]| {
                    positions[id].cmpge(lo).all() && positions[id].cmple(hi).all()
                })
                && (bones.is_empty()
                    || weights
                        .get(id)
                        .is_some_and(|row| row.iter().any(|(n, w)| bones.contains(n) && *w > 0.)))
        };
        let mut seen = HashSet::new();
        let mut chosen = vec![];
        let mut ids = vec![];
        let mut dominant = vec![];
        for (face, ring) in faces {
            if !seen.insert(face) {
                return Err(format!("Duplicate face ID {face}").into());
            }
            if !ring.iter().all(|id| positions.contains_key(id)) {
                return Err(format!("Missing bind vertex on face {face}").into());
            }
            if ring.iter().all(keep) {
                if ring.len() < 3 || ring.iter().collect::<HashSet<_>>().len() != ring.len() {
                    return Err(format!("Invalid loop on face {face}").into());
                }
                dominant.push(strongest(&ring, &weights));
                ids.push(face);
                chosen.push(ring);
            }
        }
        if chosen.is_empty() {
            return Err("No complete faces in selection".into());
        }
        let vertex_ids: Vec<_> = chosen
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let index: HashMap<_, _> = vertex_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        let rest: Vec<_> = vertex_ids.iter().map(|id| positions[id]).collect();
        let loops: Vec<Vec<_>> = chosen
            .iter()
            .map(|r| r.iter().map(|id| index[id]).collect())
            .collect();
        let mut triangles = vec![];
        let mut parents = vec![];
        let mut geo = vec![];
        let mut quads = vec![];
        let mut edges: HashMap<_, Vec<_>> = HashMap::new();
        for (i, ring) in loops.iter().enumerate() {
            if let Ok(corners) = <[usize; 4]>::try_from(ring.as_slice()) {
                quads.push(Quad {
                    first: triangles.len(),
                    corners,
                    roll: roll(corners.map(|j| rest[j])),
                });
            }
            for pair in ring[1..].windows(2) {
                let tri = [ring[0], pair[0], pair[1]];
                for j in 0..3 {
                    let mut edge = [tri[j], tri[(j + 1) % 3]];
                    edge.sort_unstable();
                    edges.entry(edge).or_default().push(triangles.len());
                }
                geo.push(geometry(tri.map(|k| rest[k]), ids[i])?);
                triangles.push(tri);
                parents.push(i);
            }
        }
        let mut pairs = vec![];
        for edge in edges.values() {
            match edge.as_slice() {
                [a, b] => pairs.push([*a, *b]),
                [_] => {}
                _ => return Err("Non-manifold edge in selected patch".into()),
            }
        }
        let star = incident(rest.len(), &triangles, &geo);
        Ok(Self {
            vertex_ids,
            rest,
            ids,
            triangles,
            parents,
            loops,
            geo,
            star,
            pairs,
            quads,
            dominant,
            parts,
        })
    }
    #[must_use]
    pub fn has_quads(&self) -> bool {
        !self.quads.is_empty()
    }
    /// Reorder native sample positions by selected vertex ID.
    /// # Errors
    /// Returns missing or duplicated IDs and malformed positions.
    pub fn points(&self, sample: &Value) -> Result<Vec<Vec3>> {
        let mut points = HashMap::new();
        for v in sample["vertices"].as_array().ok_or("No posed vertices")? {
            let id = v["id"].as_u64().ok_or("Missing posed vertex ID")?;
            if points
                .insert(id, Vec3::deserialize(&v["position"])?)
                .is_some()
            {
                return Err("Duplicate posed vertex IDs".into());
            }
        }
        self.vertex_ids
            .iter()
            .map(|id| {
                points
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("Missing posed vertex {id}").into())
            })
            .collect()
    }
    /// Evaluate one entry per fan triangle. Unsupported measurements use NaN.
    /// # Errors
    /// Fails on missing points or collapsed faces.
    pub fn fields(&self, points: &[Vec3]) -> Result<Fields> {
        if points.len() != self.rest.len() {
            return Err("Wrong number of posed vertices".into());
        }
        let posed = self
            .triangles
            .iter()
            .enumerate()
            .map(|(i, tri)| geometry(tri.map(|j| points[j]), self.ids[self.parents[i]]))
            .collect::<Result<Vec<_>>>()?;
        let star = incident(points.len(), &self.triangles, &posed);
        let mut fields = Fields::new();
        for (i, (bind, g)) in self.geo.iter().zip(&posed).enumerate() {
            // Singular values of the tangent map in an orthonormal rest basis.
            let len = bind.u.length();
            let factor = bind.u.dot(bind.v) / len.powi(2);
            let stretch = max_eigen(g.u / len, (g.v - g.u * factor) * (len / bind.area)).sqrt();
            let gain = g.area / bind.area;
            let crowd = self.triangles[i]
                .map(|j| self.star[j] / star[j])
                .into_iter()
                .fold(0., f64::max);
            for (name, value) in [
                ("stretch", stretch),
                ("compression", stretch / gain),
                ("area_loss", 1. / gain),
                ("area_gain", gain),
                ("crowding", crowd),
                (
                    "shear_deg",
                    (g.angles - bind.angles).abs().max_element().to_degrees(),
                ),
            ] {
                fields.entry(name).or_default().push(value);
            }
        }
        let mut folds = vec![f64::NAN; posed.len()];
        for &[i, j] in &self.pairs {
            let angle = degrees(posed[i].normal, posed[j].normal);
            folds[i] = folds[i].max(angle);
            folds[j] = folds[j].max(angle);
        }
        fields.insert("fold_deg", folds);
        for name in ["twist_deg", "aspect", "corner_deg", "bend_deg"] {
            fields.insert(name, vec![f64::NAN; posed.len()]);
        }
        for q in &self.quads {
            let i = q.first;
            let corners = q.corners.map(|k| points[k]);
            let twist = roll(corners)
                .into_iter()
                .zip(q.roll)
                .map(|(a, b)| {
                    let delta = a - b;
                    delta.sin().atan2(delta.cos()).abs().to_degrees()
                })
                .fold(0., f64::max);
            let bend = degrees(posed[i].normal, posed[i + 1].normal);
            let d = corners[2] - corners[0];
            let e = corners[3] - corners[1];
            let area = d.cross(e).length();
            if area <= 0. {
                return Err(format!("Collapsed quad on face {}", self.ids[self.parents[i]]).into());
            }
            let sides = [0, 1, 2, 3].map(|j| (corners[(j + 1) % 4] - corners[j]).normalize());
            let corner = (0..4)
                .map(|j| -sides[j].dot(sides[(j + 1) % 4]))
                .fold(0., f64::max)
                .min(1.)
                .asin()
                .to_degrees();
            for (name, value) in [
                ("twist_deg", twist),
                ("aspect", max_eigen(d, e) / area),
                ("corner_deg", corner),
                ("bend_deg", bend),
            ] {
                fields.entry(name).or_default()[i..i + 2].fill(value);
            }
        }
        Ok(fields)
    }

    /// Partition triangles after computing topology, preserving seam adjacency.
    /// # Errors
    /// Rejects grouping modes other than bone and part.
    pub fn groups(&self, by: &str) -> Result<Groups> {
        let mut labels = vec![];
        for (i, ring) in self.loops.iter().enumerate() {
            labels.push(match by {
                "bone" => self.dominant[i].as_deref().unwrap_or("(unweighted)"),
                "part" => {
                    let mut matches = self.parts.iter().filter(|p| {
                        ring.iter()
                            .all(|&j| p.vertices.contains(&self.vertex_ids[j]))
                    });
                    match (matches.next(), matches.next()) {
                        (Some(p), None) => &p.name,
                        (None, _) => "(unassigned)",
                        _ => "(overlap)",
                    }
                }
                _ => return Err(format!("Unknown grouping {by}").into()),
            });
        }
        let mut groups = Groups::new();
        for (i, &p) in self.parents.iter().enumerate() {
            groups.entry(labels[p].into()).or_default().push(i);
        }
        Ok(groups)
    }
    fn above(&self, idx: &[usize], values: &[f64], limit: f64) -> HashSet<usize> {
        idx.iter()
            .filter(|&&i| values[i] > limit)
            .map(|&i| self.parents[i])
            .collect()
    }
    /// Measure a native sample and return its worst locations.
    /// # Errors
    /// Rejects missing samples and invalid geometry.
    pub fn measure(&self, sample: &Value, limits: &Limits) -> Result<Value> {
        Ok(self.findings(&self.fields(&self.points(sample)?)?, limits))
    }
    #[must_use]
    pub fn findings(&self, fields: &Fields, limits: &Limits) -> Value {
        let mut report = json!({});
        let indices: Vec<_> = (0..self.parents.len()).collect();
        for (&name, values) in fields {
            let Some(index) = winner(&indices, values) else {
                report[name] = json!({"value":null});
                continue;
            };
            let parent = self.parents[index];
            let ring = &self.loops[parent];
            let vertices: Vec<_> = ring.iter().map(|&i| self.vertex_ids[i]).collect();
            let center = ring.iter().map(|&i| self.rest[i]).sum::<Vec3>()
                / ring.len().to_f64().unwrap_or(1.);
            let mut valid: Vec<_> = values.iter().copied().filter(|v| v.is_finite()).collect();
            valid.sort_by(f64::total_cmp);
            let fraction = (valid.len() - 1) * 95;
            let lo = fraction / 100;
            let p95 = valid[lo]
                + (valid[fraction.div_ceil(100)] - valid[lo])
                    * (fraction % 100).to_f64().unwrap_or_default()
                    / 100.;
            let mut row = json!({"value":values[index],"p95":p95,"face":self.ids[parent],"vertices":vertices,"bone":self.dominant[parent],"rest_center":center});
            if let Some(&limit) = limits.get(name) {
                row["faces_over_limit"] = json!(self.above(&indices, values, limit).len());
            }
            report[name] = row;
        }
        report
    }
    /// Summarize independent regional peaks and compare with the bind pose.
    /// # Errors
    /// Rejects invalid geometry in the reference pose.
    pub fn group_report(&self, groups: &Groups, peaks: &Peaks, limits: &Limits) -> Result<Value> {
        let bind = self.fields(&self.rest)?;
        let mut report = json!({});
        for (group, idx) in groups {
            let faces = idx
                .iter()
                .map(|&i| self.parents[i])
                .collect::<HashSet<_>>()
                .len();
            let mut metrics = json!({});
            for (&name, values) in &peaks.values {
                let Some(k) = winner(idx, values) else {
                    metrics[name] = json!({"value":null});
                    continue;
                };
                let mut row = json!({"value":values[k],"face":self.ids[self.parents[k]],"time":peaks.times[name][k],"bind":bind[name][k]});
                if let Some(&limit) = limits.get(name) {
                    let over = self.above(idx, values, limit);
                    row["faces_over_limit"] = json!(over.len());
                    row["new_faces"] = json!(over
                        .difference(&self.above(idx, &bind[name], limit))
                        .count());
                }
                metrics[name] = row;
            }
            report[group] = json!({"faces":faces,"metrics":metrics});
        }
        Ok(report)
    }
}
fn winner(idx: &[usize], values: &[f64]) -> Option<usize> {
    idx.iter()
        .rev()
        .copied()
        .filter(|&i| values[i].is_finite())
        .max_by(|&i, &j| values[i].total_cmp(&values[j]))
}
#[derive(Default)]
pub struct Peaks {
    pub values: Fields,
    times: BTreeMap<&'static str, Vec<Option<f64>>>,
}
impl Peaks {
    pub fn update(&mut self, fields: &Fields, time: Option<f64>) {
        for (&name, field) in fields {
            let values = self
                .values
                .entry(name)
                .or_insert_with(|| vec![f64::NAN; field.len()]);
            let times = self
                .times
                .entry(name)
                .or_insert_with(|| vec![time; field.len()]);
            for (i, &v) in field.iter().enumerate() {
                if values[i].is_nan() || v > values[i] {
                    values[i] = v;
                    times[i] = time;
                }
            }
        }
    }
}
use serde::Deserialize;

/// Keep the selected vertices in a private sampling document, preserving
/// all driving bones and corrective deltas. Leave the document intact when
/// slot shapes can affect the bind pose. The vertex IDs must be sorted.
pub fn sampling_copy(doc: &mut Value, ids: &[u64]) {
    let mesh = &mut doc["mesh"];
    // Active clothing shapes can change positions before skinning.
    if mesh["slots"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["options"].as_array().into_iter().flatten())
        .any(|o| o["shapes"].as_array().is_some_and(|v| !v.is_empty()))
    {
        return;
    }
    let keep = |v: &Value| {
        v[0].as_u64()
            .is_some_and(|id| ids.binary_search(&id).is_ok())
    };
    for k in ["vertices", "weights"] {
        if let Some(rows) = mesh[k].as_array_mut() {
            rows.retain(keep);
        }
    }
    if let Some(correctives) = mesh["correctives"].as_array_mut() {
        correctives.retain_mut(|c| {
            c["deltas"].as_array_mut().is_some_and(|d| {
                d.retain(keep);
                !d.is_empty()
            })
        });
    }
    for key in [
        "faces",
        "uvs",
        "objects",
        "seams",
        "parts",
        "slots",
        "references",
    ] {
        mesh[key] = json!([]);
    }
    mesh["selection"] = json!({"mode":"face","vertices":[],"edges":[],"faces":[]});
}
