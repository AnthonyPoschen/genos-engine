//! A layer laid along a path (clay strips with a flat top: a lip's rolled
//! border, a brow ridge, a weld bead, a raised panel strip) and sliding
//! vertices along their edges (place a crease or a border without changing
//! the form).

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, dot, length, lerp, scale, sub, unit, V3};
use crate::Mesh;

/// A layer along a path: `height` along the surface normal, a flat top
/// `width` wide on each side of the path, easing to nothing over `soft` of
/// the width beyond it.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub height: f64,
    pub width: f64,
    pub soft: f64,
}

fn distance_to_polyline(p: V3, line: &[V3]) -> (f64, usize) {
    let mut best = (f64::MAX, 0);
    for (i, pair) in line.windows(2).enumerate() {
        let along = sub(pair[1], pair[0]);
        let t = (dot(sub(p, pair[0]), along) / dot(along, along).max(1e-24)).clamp(0.0, 1.0);
        let gap = length(sub(p, lerp(pair[0], pair[1], t)));
        if gap < best.0 {
            best = (gap, i);
        }
    }
    best
}

impl Mesh {
    /// Raise (or with a negative height, lower) the surface along `points`.
    /// Each vertex moves once, by its distance from the path, so passes do
    /// not stack into ridges; vertices facing away from the surface at the
    /// path (an inner wall, the far side) stay put. Returns how many moved.
    ///
    /// # Errors
    /// Fewer than two points, or a width that is not positive.
    pub fn layer_along(&mut self, points: &[V3], layer: Layer) -> Result<usize, String> {
        if points.len() < 2 {
            return Err("a layer needs at least two points".into());
        }
        if !(layer.width.is_finite() && layer.width > 0.0) {
            return Err("width is above zero".into());
        }
        let normals: Vec<V3> = points
            .iter()
            .map(|p| {
                self.vertex_nearest(*p)
                    .map_or([0.0, 0.0, 1.0], |v| self.vertex_normal(v))
            })
            .collect();
        let reach = layer.width * (1.0 + layer.soft.max(0.0));
        let moves: Vec<(u64, V3)> = self
            .model
            .vertices
            .iter()
            .filter_map(|(v, p)| {
                let (gap, leg) = distance_to_polyline(*p, points);
                if gap > reach {
                    return None;
                }
                let facing = unit(add(normals[leg], normals[leg + 1])).unwrap_or([0.0, 0.0, 1.0]);
                let n = self.vertex_normal(*v);
                if dot(n, facing) < 0.17 {
                    return None;
                }
                let weight = if gap <= layer.width {
                    1.0
                } else {
                    let x = 1.0 - (gap - layer.width) / (reach - layer.width).max(1e-12);
                    x * x * (3.0 - 2.0 * x)
                };
                Some((*v, add(*p, scale(n, layer.height * weight))))
            })
            .collect();
        let count = moves.len();
        for (v, p) in moves {
            self.model.vertices.insert(v, p);
        }
        Ok(count)
    }

    /// Slide each selected vertex along one of its edges: the edge to an
    /// unselected neighbour that points most along `direction`, by `amount`
    /// of its length (0 to 0.9). With an edge loop selected this is edge
    /// slide; with single vertices, vertex slide. The surface keeps its
    /// shape, because vertices move along existing edges. Returns how many
    /// moved.
    ///
    /// # Errors
    /// Nothing selected, a direction without length, or an amount outside
    /// 0 to 0.9.
    pub fn slide_selection(&mut self, direction: V3, amount: f64) -> Result<usize, String> {
        let dir = unit(direction).ok_or("direction has no length")?;
        if !(0.0..=0.9).contains(&amount) {
            return Err("amount is a fraction of the edge, 0 to 0.9".into());
        }
        let chosen: BTreeSet<u64> = self.selection.vertices.clone();
        if chosen.is_empty() {
            return Err("nothing is selected".into());
        }
        let mut around: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                around.entry(a).or_default().insert(b);
                around.entry(b).or_default().insert(a);
            }
        }
        let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        let moves: Vec<(u64, V3)> = chosen
            .iter()
            .filter_map(|v| {
                let here = at(*v);
                let best = around
                    .get(v)?
                    .iter()
                    .filter(|w| !chosen.contains(w))
                    .map(|w| (dot(unit(sub(at(*w), here)).unwrap_or([0.0; 3]), dir), *w))
                    .max_by(|x, y| x.0.total_cmp(&y.0))?;
                (best.0 > 0.0).then(|| (*v, lerp(here, at(best.1), amount)))
            })
            .collect();
        let count = moves.len();
        for (v, p) in moves {
            self.model.vertices.insert(v, p);
        }
        Ok(count)
    }
}
