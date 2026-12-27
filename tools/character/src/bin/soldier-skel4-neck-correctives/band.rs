use super::{Mesh, Result, Value, Vec3};
use genos_character::{
    geometry::edges,
    layer_gaps::{vertex_normals, Vertices},
    skin::weights,
    Mat3,
};
use std::collections::{HashMap, HashSet};
type Edge = (usize, usize, f64);
pub struct Band {
    pub ids: Vertices,
    pub free: Vertices,
    pub measure: Vec<Edge>,
    links: Vec<Edge>,
}
impl Band {
    pub fn new(mesh: &Mesh, doc: &Value, part: &str) -> Result<Self> {
        let mut hidden = HashSet::new();
        for slot in doc["mesh"]["slots"].as_array().into_iter().flatten() {
            for option in slot["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|o| o["name"] == slot["default"])
            {
                hidden.extend(
                    option["hides"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str),
                );
            }
        }
        let mut all = Vertices::new();
        let mut todo = vec![part];
        while let Some(name) = todo.pop() {
            if hidden.contains(name) || !mesh.parts.contains_key(name) {
                continue;
            }
            all.extend(mesh.direct(name)?);
            todo.extend(
                mesh.parts
                    .iter()
                    .filter(|(_, p)| p["parent"] == name)
                    .map(|(k, _)| k.as_str()),
            );
        }
        let mut ids = Vertices::new();
        let mut tested = Vertices::new();
        for (id, w) in weights(doc)? {
            let i = mesh.index[&id];
            if !all.contains(&i) {
                continue;
            }
            let strength = w.get("neck_1").unwrap_or(&0.) + w.get("neck_2").unwrap_or(&0.);
            if strength > 0.02 {
                ids.insert(i);
            }
            if strength >= 0.3 {
                tested.insert(i);
            }
        }
        let mut free = ids.clone();
        let mut faces = vec![];
        for face in &mesh.faces {
            let inside = face.iter().all(|i| all.contains(i));
            if inside {
                faces.push(face.clone());
            }
            if (inside || part == "body")
                && face.iter().any(|i| all.contains(i) && !ids.contains(i))
            {
                for i in face {
                    free.remove(i);
                }
            }
        }
        let links: Vec<_> = edges(&faces)
            .into_iter()
            .filter(|(i, j)| ids.contains(i) && ids.contains(j))
            .map(|(i, j)| (i, j, mesh.pos[i].distance(mesh.pos[j])))
            .filter(|e| e.2 > 1e-6)
            .collect();
        let measure = links
            .iter()
            .filter(|(i, j, _)| tested.contains(i) && tested.contains(j))
            .copied()
            .collect();
        Ok(Self {
            ids,
            free,
            measure,
            links,
        })
    }
    pub fn stretch(&self, pos: &[Vec3]) -> f64 {
        self.measure
            .iter()
            .map(|&(i, j, len)| pos[i].distance(pos[j]) / len)
            .reduce(f64::max)
            .unwrap_or(1.)
    }
    // Block Gauss-Seidel with a line search for the strain, normal and motion residuals.
    fn relax(&self, pos: &mut [Vec3], normals: &HashMap<usize, Vec3>, target: f64) {
        let start = pos.to_vec();
        let mut adj = HashMap::<usize, Vec<(usize, f64)>>::new();
        for &(i, j, len) in &self.links {
            adj.entry(i).or_default().push((j, len));
            adj.entry(j).or_default().push((i, len));
        }
        for _ in 0..300 {
            let mut peak = 0_f64;
            for &i in &self.free {
                let Some(&normal) = normals.get(&i) else {
                    continue;
                };
                let Some(links) = adj.get(&i) else { continue };
                let offset = pos[i] - start[i];
                let mut grad = offset * 100. + normal * normal.dot(offset) * 62500.;
                let outer = |v: Vec3| Mat3::from_cols(v * v.x, v * v.y, v * v.z);
                let mut hess = Mat3::IDENTITY * 100. + outer(normal) * 62500.;
                for &(j, len) in links {
                    let diff = pos[i] - pos[j];
                    let ratio = diff.length() / len;
                    let over = ratio - ratio.clamp(target.recip(), target);
                    let jac = diff.normalize_or_zero() * (10. / len);
                    grad += jac * (over * 10.);
                    hess += outer(jac) * if over == 0. { 0.005 } else { 1. };
                }
                let step = hess.inverse() * grad;
                let energy = |p: Vec3| {
                    let d = p - start[i];
                    d.length_squared() * 100.
                        + d.dot(normal).powi(2) * 62500.
                        + links
                            .iter()
                            .map(|&(j, len)| {
                                let r = p.distance(pos[j]) / len;
                                100. * (r - r.clamp(target.recip(), target)).powi(2)
                            })
                            .sum::<f64>()
                };
                let cost = energy(pos[i]);
                let mut scale = 1.;
                while scale > 1e-6 {
                    let trial = pos[i] - step * scale;
                    if energy(trial) < cost {
                        pos[i] = trial;
                        peak = peak.max(step.length() * scale);
                        break;
                    }
                    scale *= 0.5;
                }
            }
            if peak < 1e-9 {
                break;
            }
        }
    }
}
pub fn solve(mesh: &Mesh, pos: &[Vec3], skin: &Band, top: &Band, target: f64) -> Vec<Vec3> {
    let keep = skin.ids.union(&top.ids).copied().collect::<Vertices>();
    let faces = mesh
        .faces
        .iter()
        .filter(|f| f.iter().all(|i| keep.contains(i)))
        .cloned()
        .collect::<Vec<_>>();
    let (keys, n) = vertex_normals(pos, &faces, &keep);
    let normals = keys
        .into_iter()
        .zip(n)
        .filter(|(_, v)| v.length_squared() > 0.)
        .collect();
    let mut out = pos.to_vec();
    skin.relax(&mut out, &normals, target);
    for &i in &top.ids {
        if let Some(&j) = skin.ids.iter().min_by(|&&a, &&b| {
            mesh.pos[i]
                .distance_squared(mesh.pos[a])
                .total_cmp(&mesh.pos[i].distance_squared(mesh.pos[b]))
        }) {
            out[i] = pos[i] + out[j] - pos[j];
        }
    }
    top.relax(&mut out, &normals, target);
    out
}
