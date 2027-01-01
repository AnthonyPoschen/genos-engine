//! Use the same placement revisions, shared meshes and rest poses as the
//! software shadow trees. Only the hardware representation is optional.
use super::{inverse_rows, InstanceTrees, Tree, NODE_WORDS};
use std::{ops::Range, sync::Arc};

pub(crate) type Placement = ([f32; 12], usize, u8);

pub(crate) struct RayScene {
    pub(crate) meshes: Vec<Range<u32>>,
    pub(crate) vertices: Vec<[f32; 3]>,
    pub(crate) placements: Vec<Placement>,
    pub(crate) anchor: [f32; 3],
}

impl InstanceTrees {
    pub(crate) fn ray_revision(&self) -> (u64, u64) {
        (self.geometry, self.changes.placement_key())
    }

    // Preserve a single copy of every local mesh. The worker owns references
    // to the mapped pages until vertex unpacking finishes.
    pub(crate) fn ray_input(&self, anchor: [f32; 3]) -> impl FnOnce() -> Option<RayScene> + use<> {
        let trees = self.triangles.clone();
        let placements = self.changes.ray_poses(&self.roots_at);
        let base = self.capacity;
        move || unpack(trees, placements, base, anchor)
    }
}

fn unpack(
    trees: Vec<Arc<Tree>>,
    poses: Vec<([f32; 16], usize, bool)>,
    mut offset: usize,
    anchor: [f32; 3],
) -> Option<RayScene> {
    let mut vertices = Vec::new();
    let mut meshes = Vec::new();
    let mut ids = std::collections::HashMap::new();
    for tree in trees {
        let words = tree.words();
        if !words.is_empty() {
            let first = u32::try_from(vertices.len()).ok()?;
            let mut cursor = 0;
            while cursor < words.len() {
                let count = usize::try_from(*words.get(cursor + 7)?).ok()?;
                cursor += NODE_WORDS;
                for _ in 0..count {
                    let triangle = words.get(cursor..cursor + 9)?;
                    let point = |i: usize| std::array::from_fn(|a| f32::from_bits(triangle[i + a]));
                    let a: [f32; 3] = point(0);
                    let e1: [f32; 3] = point(3);
                    let e2: [f32; 3] = point(6);
                    vertices.push(a);
                    vertices.push(std::array::from_fn(|i| a[i] + e1[i]));
                    vertices.push(std::array::from_fn(|i| a[i] + e2[i]));
                    cursor += 9;
                }
            }
            let end = u32::try_from(vertices.len()).ok()?;
            if end > first {
                ids.insert(offset, meshes.len());
                meshes.push(first..end);
            }
        }
        offset += words.len();
    }
    let mut placements = Vec::with_capacity(poses.len());
    for (pose, root, trim) in poses {
        let Some(&index) = ids.get(&root) else {
            continue;
        };
        if inverse_rows(&pose).is_none() {
            continue;
        }
        let rows = std::array::from_fn(|i| {
            let (r, c) = (i / 4, i % 4);
            if c == 3 {
                pose[12 + r] - anchor[r]
            } else {
                pose[4 * c + r]
            }
        });
        placements.push((rows, index, if trim { 2 } else { 1 }));
    }
    if placements.is_empty()
        || vertices.iter().flatten().any(|x| !x.is_finite())
        || placements
            .iter()
            .any(|(m, _, _)| m.iter().any(|x| !x.is_finite()))
    {
        return None;
    }
    Some(RayScene {
        meshes,
        vertices,
        placements,
        anchor,
    })
}
