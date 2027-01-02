//! Use the same placement revisions, shared meshes and rest poses as the
//! software shadow trees. Only the hardware representation is optional.
use super::{inverse_rows, Caster, InstanceTrees, Tree, NODE_WORDS};
use std::{collections::HashMap, ops::Range, sync::Arc};

pub(crate) type Placement = ([f32; 12], usize, u8, u16);
type MeshIndices = Arc<HashMap<usize, usize>>;

pub(crate) struct RayScene {
    pub(crate) geometry: u64,
    pub(crate) indices: MeshIndices,
    pub(crate) meshes: Vec<Range<u32>>,
    pub(crate) vertices: Vec<[f32; 3]>,
    pub(crate) placements: Vec<Placement>,
    pub(crate) anchor: [f32; 3],
}

impl Caster {
    // The fine grid reserves zero for surfaces without a unique mesh owner.
    pub(crate) fn surface_owner(&self) -> u16 {
        if self.plant.is_some() || self.branch.is_some() {
            return 0;
        }
        u16::try_from(self.object)
            .ok()
            .and_then(|i| i.checked_add(1))
            .unwrap_or(0)
    }
}

impl InstanceTrees {
    pub(crate) fn ray_revision(&self) -> (u64, u64) {
        (self.geometry, self.changes.placement_key())
    }

    // Preserve a single copy of every local mesh. The worker owns references
    // to the mapped pages until vertex unpacking finishes.
    pub(crate) fn ray_input(
        &self,
        anchor: [f32; 3],
        resident: Option<(u64, MeshIndices)>,
    ) -> impl FnOnce() -> Option<RayScene> + use<> {
        let geometry = self.geometry;
        let cached = resident.filter(|(key, _)| *key == geometry);
        let trees = if cached.is_some() {
            Vec::new()
        } else {
            self.triangles.clone()
        };
        let poses = self.changes.ray_poses(&self.roots_at);
        let base = self.capacity;
        move || {
            let mut vertices = Vec::new();
            let mut meshes = Vec::new();
            let indices = match cached {
                Some((_, ids)) => ids,
                None => Arc::new(unpack(trees, base, &mut vertices, &mut meshes)?),
            };
            let mut placements = Vec::with_capacity(poses.len());
            for (pose, root, trim, owner) in poses {
                let Some(&index) = indices.get(&root) else {
                    continue;
                };
                if inverse_rows(&pose).is_none() {
                    continue;
                }
                let rows: [f32; 12] = std::array::from_fn(|i| {
                    let (r, c) = (i / 4, i % 4);
                    if c == 3 {
                        pose[12 + r] - anchor[r]
                    } else {
                        pose[4 * c + r]
                    }
                });
                if rows.iter().any(|x| !x.is_finite()) {
                    return None;
                }
                placements.push((rows, index, if trim { 2 } else { 1 }, owner));
            }
            (!placements.is_empty()).then_some(RayScene {
                geometry,
                indices,
                meshes,
                vertices,
                placements,
                anchor,
            })
        }
    }
}

fn unpack(
    trees: Vec<Arc<Tree>>,
    mut offset: usize,
    vertices: &mut Vec<[f32; 3]>,
    meshes: &mut Vec<Range<u32>>,
) -> Option<HashMap<usize, usize>> {
    let mut ids = HashMap::new();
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
    vertices
        .iter()
        .flatten()
        .all(|x| x.is_finite())
        .then_some(ids)
}
