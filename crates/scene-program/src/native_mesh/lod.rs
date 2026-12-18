//! Shared bind-pose geometry for native actors. A collapse always takes a
//! complete original corner, including the reference to its corrective data.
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
                SkinLod::Medium => self.reduced[0].get_or_init(|| full.cluster(0.014)),
                SkinLod::Low => self.reduced[1].get_or_init(|| full.cluster(0.028)),
                SkinLod::Distant => self.reduced[2].get_or_init(|| full.cluster(0.056)),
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

impl Geometry {
    fn cluster(&self, width: f32) -> Self {
        let n = self.vertices.len();
        if n < 96 {
            return self.clone();
        }
        let mut first = HashMap::with_capacity(n / 4);
        let mut pinned = vec![false; n];
        let mut ids = Vec::with_capacity(n);
        // Leave UV splits, hard edges and skin seams fixed. Adjacent faces
        // must agree on a single position even when their attributes differ.
        for (i, p) in self.vertices.iter().enumerate() {
            let j = *first.entry(p.map(f32::to_bits)).or_insert(i);
            pinned[j] |= self.texcoords.get(i) != self.texcoords.get(j)
                || self.colors.get(i) != self.colors.get(j)
                || self.joints[i] != self.joints[j]
                || self.weights[i].map(f32::to_bits) != self.weights[j].map(f32::to_bits)
                || self.normals[i]
                    .iter()
                    .zip(self.normals[j])
                    .map(|(a, b)| a * b)
                    .sum::<f32>()
                    < 0.95;
            ids.push(j);
        }
        // Only contract actual edges within the cell. Nearby disconnected
        // surfaces (a pouch and its contents, fingers, etc.) stay separate.
        let mut parent: Vec<_> = (0..n).collect();
        let cell = |i: usize| self.vertices[i].map(|x| (x / width).floor().to_bits());
        for t in ids.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                if !pinned[a] && !pinned[b] && cell(a) == cell(b) {
                    let a = root(&mut parent, a);
                    let b = root(&mut parent, b);
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
        let mut keep = Vec::with_capacity(n);
        for (k, t) in ids.chunks_exact(3).enumerate() {
            let [a, b, c] = [0, 1, 2].map(|i| {
                if pinned[t[i]] {
                    k * 3 + i
                } else {
                    root(&mut parent, t[i])
                }
            });
            if a != b && b != c && a != c {
                keep.extend([a, b, c]);
            }
        }
        if keep.len() < 24 || keep.len() == n {
            return self.clone();
        }
        Self {
            vertices: gather(&self.vertices, &keep),
            normals: gather(&self.normals, &keep),
            texcoords: gather(&self.texcoords, &keep),
            colors: gather(&self.colors, &keep),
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
            let small = full.cluster(width);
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
}
