use super::{Mesh, Result, Value, Vec3};
use genos_character::{geometry::edges, layer_gaps::Vertices, skin::weights};
use std::collections::HashSet;
type Edge = (usize, usize, f64);
pub struct Band {
    pub ids: Vertices,
    pub free: Vertices,
    pub measure: Vec<Edge>,
    pub links: Vec<Edge>,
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
            if strength >= 0.1 {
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
        free.extend(tested.iter().copied());
        let links: Vec<_> = edges(&faces)
            .into_iter()
            .filter(|(i, j)| ids.contains(i) && ids.contains(j))
            .map(|(i, j)| (i, j, mesh.pos[i].distance(mesh.pos[j])))
            .filter(|e| e.2 > 1e-6)
            .collect();
        let measure: Vec<Edge> = links
            .iter()
            .filter(|(i, j, _)| tested.contains(i) && tested.contains(j))
            .copied()
            .collect();
        if measure.is_empty() {
            return Err(format!("no measured neck edges on {part}").into());
        }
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
}

/// An edge in the parent frame of the corrective's joint.
pub struct Constraint {
    pub edge: (usize, usize),
    pub offset: Vec3,
    pub limit: f64,
    pub weight: f64,
    pub mobile: (bool, bool),
}

/// Project onto the edge length bounds in every sampled pose. The same
/// corrective delta is applied at different weights in each pose.
pub fn solve(size: usize, edges: &[Constraint]) -> Vec<Vec3> {
    let mut delta = vec![Vec3::ZERO; size];
    for _ in 0..300 {
        let mut peak = 0_f64;
        for c in edges {
            let (a, b) = c.edge;
            let posed = c.offset + (delta[a] - delta[b]) * c.weight;
            let excess = posed.length() - c.limit;
            if excess > 0. {
                let shift = posed.normalize()
                    * (excess * if c.mobile == (true, true) { 0.5 } else { 1. } / c.weight);
                if c.mobile.0 {
                    delta[a] -= shift;
                }
                if c.mobile.1 {
                    delta[b] += shift;
                }
                peak = peak.max(excess);
            }
        }
        if peak < 1e-7 {
            break;
        }
    }
    delta
}

#[test]
fn a_shared_shape_bounds_two_pose_directions_at_different_weights() {
    let edges = [Vec3::X, Vec3::Y].map(|direction| Constraint {
        edge: (0, 1),
        offset: direction * 1.2,
        limit: 1.1,
        weight: if direction == Vec3::X { 0.5 } else { 1. },
        mobile: (true, false),
    });
    let result = solve(2, &edges);
    assert_eq!(result[1], Vec3::ZERO);
    for edge in edges {
        let length = (edge.offset + result[0] * edge.weight).length();
        assert!(length <= edge.limit + 1e-6, "{length}");
    }
}
