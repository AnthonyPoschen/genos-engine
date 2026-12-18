//! Shared bind-pose geometry for native actors. Positions retain their original
//! skin bindings. UVs and normals follow their own side of each seam.
use genos_math::Vec3;
use genos_render::DrawKind;
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinLod {
    Full,
    Medium,
    Low,
    Distant,
}

pub(super) struct Chain {
    full: Option<Geometry>,
    reduced: [OnceLock<Geometry>; 3],
}

#[derive(Clone)]
struct Geometry {
    vertices: Arc<[[f32; 3]]>,
    normals: Arc<[[f32; 3]]>,
    texcoords: Arc<[[f32; 2]]>,
    colors: Arc<[[f32; 3]]>,
    joints: Arc<[[u16; 4]]>,
    weights: Arc<[[f32; 4]]>,
}

impl Chain {
    pub(super) fn new(draw: &DrawKind) -> Self {
        let full = match draw {
            DrawKind::SkinnedMesh {
                vertices,
                normals,
                texcoords,
                colors,
                joints,
                weights,
                ..
            } => Some(Geometry {
                vertices: vertices.clone(),
                normals: normals.clone(),
                texcoords: texcoords.clone(),
                colors: colors.clone(),
                joints: joints.clone(),
                weights: weights.clone(),
            }),
            _ => None,
        };
        Self {
            full,
            reduced: Default::default(),
        }
    }

    pub(super) fn select(&self, draw: &mut DrawKind, level: SkinLod) {
        let Some(full) = &self.full else { return };
        let DrawKind::SkinnedMesh {
            vertices,
            normals,
            texcoords,
            colors,
            joints,
            weights,
            hidden,
            morph,
            ..
        } = draw
        else {
            return;
        };
        // Dynamic masks and per-corner morphs address the original topology.
        let g = if hidden.is_empty() && morph.is_empty() {
            match level {
                SkinLod::Full => full,
                SkinLod::Medium => self.reduced[0].get_or_init(|| full.cluster(0.014, true)),
                SkinLod::Low => self.reduced[1].get_or_init(|| full.cluster(0.028, true)),
                SkinLod::Distant => self.reduced[2].get_or_init(|| full.cluster(0.056, false)),
            }
        } else {
            full
        };
        *vertices = g.vertices.clone();
        *normals = g.normals.clone();
        *texcoords = g.texcoords.clone();
        *colors = g.colors.clone();
        *joints = g.joints.clone();
        *weights = g.weights.clone();
    }
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn gather<T: Copy>(values: &[T], indices: &[usize]) -> Arc<[T]> {
    if values.is_empty() {
        return Arc::default();
    }
    indices.iter().map(|&i| values[i]).collect()
}

fn join(parent: &mut [usize], a: usize, b: usize) {
    let (a, b) = (root(parent, a), root(parent, b));
    parent[a.max(b)] = a.min(b);
}

// Place a cell boundary through the middle of each connected component.
// Even a pouch smaller than one cell can retain its opposite sides.
fn cells(vertices: &[[f32; 3]], ids: &[usize], width: f32) -> (Vec<usize>, Vec<[u32; 3]>) {
    let mut components = ids.to_vec();
    for t in ids.chunks_exact(3) {
        join(&mut components, t[0], t[1]);
        join(&mut components, t[0], t[2]);
    }
    let mut bounds = HashMap::new();
    for (i, &v) in vertices.iter().enumerate() {
        let part = root(&mut components, i);
        let (lo, hi) = bounds.entry(part).or_insert((v, v));
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    let grid = vertices
        .iter()
        .zip(&components)
        .map(|(v, part)| {
            let (lo, hi) = bounds[part];
            std::array::from_fn(|k| ((v[k] - lo[k].midpoint(hi[k])) / width).floor().to_bits())
        })
        .collect();
    (components, grid)
}

impl Geometry {
    fn cluster(&self, width: f32, preserve_creases: bool) -> Self {
        let n = self.vertices.len();
        if n < 96 || !n.is_multiple_of(3) {
            return self.clone();
        }
        // A geometric vertex can occur in several UV islands. Collapse the
        // position and binding together, but keep each island's own attributes.
        let mut first = HashMap::with_capacity(n / 4);
        let mut charts = HashMap::with_capacity(n / 4);
        let mut ids = Vec::with_capacity(n);
        let mut creases = vec![false; n];
        let mut attributes = Vec::with_capacity(n);
        for (i, p) in self.vertices.iter().enumerate() {
            let key = (
                p.map(f32::to_bits),
                self.joints[i],
                self.weights[i].map(f32::to_bits),
            );
            let id = *first.entry(key).or_insert(i);
            ids.push(id);
            let uv = self.texcoords.get(i).map(|uv| uv.map(f32::to_bits));
            let color = self.colors.get(i).map(|c| c.map(f32::to_bits));
            let j = *charts.entry((id, uv, color)).or_insert(i);
            let smooth = self.normals[i]
                .iter()
                .zip(self.normals[id])
                .map(|(a, b)| a * b)
                .sum::<f32>()
                >= 0.95;
            // Preserve both sides of folded straps and thin shells while
            // they are still large enough to see their individual edges.
            creases[id] |= preserve_creases && !smooth;
            attributes.push(if smooth { j } else { i });
        }
        drop(first);
        drop(charts);
        let (parts, grid) = cells(&self.vertices, &ids, width);
        let mut positions = ids.clone();
        for i in (0..n).step_by(3) {
            for (a, b) in [(i, i + 1), (i + 1, i + 2), (i + 2, i)] {
                if grid[a] == grid[b] && !creases[ids[a]] && !creases[ids[b]] {
                    join(&mut positions, a, b);
                    join(&mut attributes, a, b);
                }
            }
        }
        let mut survives = vec![false; n];
        let mut keep = Vec::new();
        let mut surface = Vec::new();
        for i in (0..n).step_by(3) {
            let face = [i, i + 1, i + 2];
            let [a, b, c] = face.map(|k| root(&mut positions, k));
            if a != b && b != c && a != c {
                // Distinct representatives can still be collinear.
                let [origin, second, third] = [a, b, c].map(|index| {
                    let position = self.vertices[index];
                    Vec3::new(position[0], position[1], position[2])
                });
                if (second - origin).cross(third - origin).length_squared() <= 1.0e-18 {
                    continue;
                }
                survives[parts[i]] = true;
                keep.extend([a, b, c]);
                surface.extend(face.map(|k| root(&mut attributes, k)));
            }
        }
        // A thin, diagonal strip can still collapse to a line. Restore only
        // that component rather than discarding it or restoring the whole kit.
        for i in (0..n).step_by(3) {
            if !survives[parts[i]] {
                keep.extend(i..i + 3);
                surface.extend(i..i + 3);
            }
        }
        if keep.len() == n {
            return self.clone();
        }
        Self {
            vertices: gather(&self.vertices, &keep),
            normals: gather(&self.normals, &surface),
            texcoords: gather(&self.texcoords, &surface),
            colors: gather(&self.colors, &surface),
            joints: gather(&self.joints, &keep),
            weights: gather(&self.weights, &keep),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_coarser_grid_keeps_original_corner_bindings() {
        let mut vertices = Vec::new();
        let mut joints = Vec::new();
        for y in 0..32 {
            for x in 0..32 {
                for (i, j) in [
                    (x, y),
                    (x + 1, y),
                    (x, y + 1),
                    (x, y + 1),
                    (x + 1, y),
                    (x + 1, y + 1),
                ] {
                    vertices.push([f32::from(i) * 0.005, f32::from(j) * 0.005, 0.]);
                    joints.push([i + 33u16 * j, 0, 0, 0]);
                }
            }
        }
        let n = vertices.len();
        let full = Geometry {
            vertices: vertices.into(),
            normals: vec![[0., 0., 1.]; n].into(),
            texcoords: Arc::default(),
            colors: Arc::default(),
            joints: joints.into(),
            weights: vec![[1., 0., 0., 0.]; n].into(),
        };
        let mut count = n;
        for width in [0.014, 0.028, 0.056] {
            let small = full.cluster(width, true);
            assert!(small.vertices.len() < count);
            count = small.vertices.len();
            assert_eq!(count % 3, 0);
            assert_eq!(count, small.weights.len());
            for (v, j) in small.vertices.iter().zip(small.joints.iter()) {
                assert_eq!(
                    *v,
                    [
                        f32::from(j[0] % 33) * 0.005,
                        f32::from(j[0] / 33) * 0.005,
                        0.
                    ]
                );
            }
        }
    }

    #[test]
    fn seams_reduce_together_and_disconnected_gear_survives() {
        let mut vertices = Vec::new();
        let mut texcoords = Vec::new();
        // Two material strips meet along x = 0 with different atlas islands.
        for x in [-0.04, 0.] {
            let u = if x < 0. { 0. } else { 0.75 };
            for row in 0u16..32 {
                for (dx, dy) in [(0., 0.), (1., 0.), (0., 1.), (0., 1.), (1., 0.), (1., 1.)] {
                    let y = (f32::from(row) + dy) * 0.01;
                    vertices.push([x + dx * 0.04, y, 0.]);
                    texcoords.push([u + dx * 0.25, y]);
                }
            }
        }
        let tag = [[1., 1., 0.], [1.001, 1.002, 0.], [1.01, 1.01, 0.]];
        vertices.extend(tag);
        texcoords.extend([[0.5, 0.5]; 3]);
        let n = vertices.len();
        let full = Geometry {
            vertices: vertices.into(),
            normals: vec![[0., 0., 1.]; n].into(),
            texcoords: texcoords.into(),
            colors: Arc::default(),
            joints: vec![[0; 4]; n].into(),
            weights: vec![[1., 0., 0., 0.]; n].into(),
        };
        let reduced = full.cluster(0.028, true);
        assert!(reduced.vertices.len() < n / 2);
        assert!(reduced.vertices.chunks_exact(3).any(|t| t == tag));
        let mut sides = [false; 2];
        for (tri, uv) in reduced
            .vertices
            .chunks_exact(3)
            .zip(reduced.texcoords.chunks_exact(3))
        {
            if tri == tag {
                continue;
            }
            if tri.iter().any(|p| p[0] < 0.) {
                assert!(uv.iter().all(|p| p[0] <= 0.25));
                sides[0] = true;
            } else {
                assert!(uv.iter().all(|p| p[0] >= 0.75));
                sides[1] = true;
            }
        }
        assert_eq!(sides, [true, true]);
    }
}
