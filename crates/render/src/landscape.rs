//! Opaque landscape meshes keep their local triangle trees when a draw
//! moves or disappears. Only the tree over visible draws changes.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use genos_mesh::{Aabb, Bvh};

use crate::{mesh_field::inverse_rows, DrawKind, World};

const NODE_WORDS: usize = 8;
const INSTANCE_WORDS: usize = 13;

#[derive(Clone, Debug)]
pub(crate) struct Caster {
    pub(crate) object: usize,
    pub(crate) key: u64,
    pub(crate) roof: std::sync::OnceLock<crate::cone_field::RoofArea>,
    pub(crate) detail: bool,
    tree_key: u64,
    triangles: Arc<[u32]>,
    roots: Arc<[(usize, Aabb)]>,
}

fn word(value: usize) -> u32 {
    let Ok(index) = u32::try_from(value) else {
        unreachable!("landscape exceeds the device address range")
    };
    index
}

// A node stores min.xyz, skip size, max.xyz, count. Its payload immediately
// follows it. The skip size is in words from this node.
fn node(words: &mut Vec<u32>, bounds: Aabb, skip: usize, count: usize) {
    words.extend(bounds.min.map(f32::to_bits));
    words.push(word(skip));
    words.extend(bounds.max.map(f32::to_bits));
    words.push(word(count));
}

fn encode(
    bounds: &[Aabb],
    tree: Option<Bvh>,
    mut roots: Option<&mut Vec<(usize, Aabb)>>,
    mut emit: impl FnMut(&mut Vec<u32>, usize),
) -> Vec<u32> {
    let tree = tree.unwrap_or_else(|| Bvh::from_bounds(bounds));
    let mut words = Vec::new();
    let mut ends = Vec::with_capacity(tree.node_count());
    let mut offsets = Vec::with_capacity(tree.node_count() + 1);
    let mut next_root = 0;
    for (box3, end, items) in tree.preorder() {
        // Large primitives span many unrelated props. Place their smaller
        // subtrees in the main hierarchy to skip empty space between props.
        const SUBTREE_NODES: usize = 32;
        if let Some(ref mut list) = roots {
            let i = offsets.len();
            if i >= next_root && end - i <= SUBTREE_NODES {
                list.push((words.len(), box3));
                next_root = end;
            }
        }
        offsets.push(words.len());
        // A static leaf hit would transform the ray for every instance.
        // Test each world box first. For a pair, testing the enclosing box
        // as well costs more than going straight to the two children.
        // Triangle trees keep their cooked topology and grouped payloads.
        let separate = roots.is_none() && items.len() > 1;
        if !separate || items.len() > 2 {
            ends.push((words.len(), end));
            node(&mut words, box3, 0, if separate { 0 } else { items.len() });
        }
        for &item in items {
            let Ok(at) = usize::try_from(item) else {
                unreachable!("32-bit item index")
            };
            if separate {
                node(&mut words, bounds[at], NODE_WORDS + INSTANCE_WORDS, 1);
            }
            emit(&mut words, at);
        }
    }
    offsets.push(words.len());
    for (at, end) in ends {
        words[at + 3] = word(offsets[end] - at);
    }
    words
}

#[test]
fn static_rays_only_enter_instances_under_the_ray() {
    // Trace along Z at fixed X through a row of disjoint boxes. The GPU
    // skips a missed subtree by its word count before reading any payload.
    for count in [2_u16, 3, 4, 5, 17, 65] {
        let boxes: Vec<_> = (0..count).map(|i| {
            let x = f32::from(i * 2);
            Aabb { min: [x, 0., 0.], max: [x + 1., 1., 1.] }
        }).collect();
        let words = encode(&boxes, None, None, |data, id| {
            data.extend([word(id + 1); INSTANCE_WORDS]);
        });
        assert!(words.len() <= usize::from(count) * (2 * NODE_WORDS + INSTANCE_WORDS));
        for step in 0..2 * count {
            let x = f32::from(step) + 0.5;
            let mut at = 0;
            let mut visited = Vec::new();
            while at < words.len() {
                if x < f32::from_bits(words[at]) || x > f32::from_bits(words[at + 4]) {
                    let skip = usize::try_from(words[at + 3]).unwrap_or(0);
                    assert!(skip >= NODE_WORDS);
                    at += skip;
                    continue;
                }
                let instances = words[at + 7];
                at += NODE_WORDS;
                for _ in 0..instances {
                    visited.push(words[at]);
                    at += INSTANCE_WORDS;
                }
            }
            assert_eq!(at, words.len());
            let expected = (step % 2 == 0).then_some(u32::from(step / 2 + 1));
            assert_eq!(visited, expected.as_slice(), "x={x} in a row of {count}");
        }
    }
}

// A cost-based split can change the node count as the objects rotate.
// Median splits keep the next layer at the same address for a fixed count.
fn moving_tree(
    bounds: &[Aabb],
    ids: &mut [usize],
    words: &mut Vec<u32>,
    emit: &impl Fn(&mut Vec<u32>, usize),
) {
    let at = words.len();
    let area = ids.iter().fold(Aabb::EMPTY, |b, &i| b.union(&bounds[i]));
    words.extend(area.min.map(f32::to_bits));
    words.push(0);
    words.extend(area.max.map(f32::to_bits));
    if ids.len() <= 4 {
        words.push(word(ids.len()));
        for &id in ids.iter() {
            emit(words, id);
        }
    } else {
        words.push(0);
        let width = |i: usize| area.max[i] - area.min[i];
        let axis = (0..3).max_by(|&a, &b| width(a).total_cmp(&width(b))).unwrap_or(0);
        let mid = ids.len() / 2;
        ids.select_nth_unstable_by(mid, |&a, &b| {
            bounds[a].centre()[axis].total_cmp(&bounds[b].centre()[axis])
        });
        let (left, right) = ids.split_at_mut(mid);
        moving_tree(bounds, left, words, emit);
        moving_tree(bounds, right, words, emit);
    }
    words[at + 3] = word(words.len() - at);
}

#[test]
fn animated_clusters_keep_the_next_layer_at_a_fixed_offset() {
    let mut bounds = vec![Aabb { min: [0.; 3], max: [1.; 3] }; 126];
    let mut ids: Vec<_> = (0..bounds.len()).collect();
    let mut words = Vec::new();
    let emit = |data: &mut Vec<u32>, id| data.push(word(id));
    moving_tree(&bounds, &mut ids, &mut words, &emit);
    let length = words.len();
    for (i, b) in (0_u16..).zip(&mut bounds) {
        b.min[0] += f32::from(i);
        b.max[0] += f32::from(i);
    }
    words.clear();
    moving_tree(&bounds, &mut ids, &mut words, &emit);
    assert_eq!(words.len(), length);
    assert_eq!(words[3], word(length));
    assert_eq!(words[4], 126_f32.to_bits());
}

impl World {
    #[cfg(test)]
    pub(crate) fn register_landscape(&mut self, object: usize) {
        if let Some(caster) = self.landscape_caster(object) {
            self.landscape.push(caster);
        }
    }

    pub(crate) fn landscape_caster(&self, object: usize) -> Option<Caster> {
        let DrawKind::Mesh {
            vertices, surface, texcoords, colors, ..
        } = &self.objects[object].kind
        else {
            return None;
        };
        // This tree has binary visibility. The glass pass clears the
        // alpha cutoff, so check transmission separately from collision.
        if surface.is_some_and(|s| {
            let material = &self.surfaces[s];
            material.cutoff > 0.0 || material.glass.is_some_and(|pane| pane.effective_opacity() < 0.5)
        }) {
            return None;
        }
        let faces = vertices.as_chunks::<3>().0;
        let boxes: Vec<_> = faces
            .iter()
            .map(|face| {
                let mut bounds = Aabb::EMPTY;
                for &point in face {
                    bounds.grow(point);
                }
                bounds
            })
            .collect();
        let mut roots = Vec::new();
        let tree = genos_load::runtime_scene::topology(faces).and_then(|words| Bvh::refit_topology(&boxes, &words));
        let triangles = encode(&boxes, tree, Some(&mut roots), |words, face| {
            let [a, b, c] = faces[face];
            words.extend(a.map(f32::to_bits));
            for p in [b, c] {
                words.extend((0..3).map(|i| (p[i] - a[i]).to_bits()));
            }
        });
        let mut hash = DefaultHasher::new();
        triangles.hash(&mut hash);
        let tree_key = hash.finish();
        // The tree may reorder faces. Snapshot UVs and tints follow source order.
        for vertex in vertices { vertex.map(f32::to_bits).hash(&mut hash); }
        for uv in texcoords { uv.map(f32::to_bits).hash(&mut hash); }
        for tint in colors { tint.map(f32::to_bits).hash(&mut hash); }
        Some(Caster {
            object,
            key: hash.finish(),
            roof: std::sync::OnceLock::new(),
            detail: false,
            tree_key,
            triangles: triangles.into(),
            roots: roots.into(),
        })
    }

    /// Move a terrain stream's draws, sun casters and material tables together.
    pub fn move_landscape_from(&mut self, old: &mut Self, range: std::ops::Range<usize>) {
        std::mem::swap(&mut self.surfaces, &mut old.surfaces);
        std::mem::swap(&mut self.color_atlas, &mut old.color_atlas);
        std::mem::swap(&mut self.normal_atlas, &mut old.normal_atlas);
        std::mem::swap(&mut self.occlusion, &mut old.occlusion);
        let start = self.objects.len();
        old.landscape.retain_mut(|caster| {
            if range.contains(&caster.object) {
                let mut moved = caster.clone();
                moved.object = start + caster.object - range.start;
                self.landscape.push(moved);
                return false;
            }
            if caster.object >= range.end {
                caster.object -= range.len();
            }
            true
        });
        self.objects.extend(old.objects.drain(range));
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Landscape<'a> {
    world: &'a World,
    parts: &'a [Caster],
}

impl<'a> Landscape<'a> {
    pub fn new(world: &'a World) -> Self {
        let enabled = !world.landscape.is_empty()
            && world.scene.lighting.cone.enabled
            && (world.scene.lighting.cone.bounce
                || (world.scene.lighting.cone.direct_lamps && world.scene.lights().any(|l| !genos_scene::is_sun(l)))
                || (world.scene.lighting.cone.sun
                    && (0..world.scene.light_len()).any(|i| genos_scene::is_sun(world.scene.light(i)))))
            && crate::gate::guard(crate::LANDSCAPE_SUN);
        Self {
            world,
            parts: if enabled { &world.landscape } else { &[] },
        }
    }

    pub(crate) fn caster_count(&self) -> usize {
        self.parts.len()
    }

    fn pose(&self, part: &Caster) -> Option<[f32; 16]> {
        let object = self.world.objects.get(part.object)?;
        let DrawKind::Mesh { pose, .. } = &object.kind else {
            return None;
        };
        (!object.hidden).then_some(*pose)
    }

    fn trees(
        &self,
        indices: impl Iterator<Item = usize>,
        roots_at: &[usize],
        mut owners: Option<&mut [Vec<(u32, u32)>; 2]>,
    ) -> [Vec<u32>; 2] {
        let dynamic = owners.is_none();
        let mut boxes = [Vec::new(), Vec::new()];
        let mut instances = [Vec::new(), Vec::new()];
        for index in indices {
            let part = &self.parts[index];
            let root = roots_at[index];
            let Some(ref pose) = self.pose(part) else {
                continue;
            };
            let Some(rows) = inverse_rows(pose) else {
                continue;
            };
            // A moving mesh already has a complete local tree. Keep one
            // instance for it instead of repacking its subtrees every frame.
            let whole;
            let roots = if dynamic && !part.roots.is_empty() {
                let bounds = part.roots.iter().fold(Aabb::EMPTY, |b, (_, r)| b.union(r));
                whole = [(0, bounds)];
                &whole[..]
            } else {
                &part.roots[..]
            };
            for &(node, bounds) in roots {
                let mut world = Aabb::EMPTY;
                for i in 0..8 {
                    let corner = std::array::from_fn(|j| {
                        if i & (1 << j) == 0 {
                            bounds.min[j]
                        } else {
                            bounds.max[j]
                        }
                    });
                    world.grow(crate::world::transform_pose(pose, corner));
                }
                let layer = usize::from(part.detail);
                boxes[layer].push(world);
                instances[layer].push((word(root + node), rows, word(index)));
            }
        }
        std::array::from_fn(|layer| {
            if boxes[layer].is_empty() {
                if let Some(entries) = owners.as_mut() { entries[layer].clear(); }
                return Vec::new();
            }
            let emit = |data: &mut Vec<u32>, i: usize| {
                let (root, rows, _) = instances[layer][i];
                data.push(root);
                data.extend(rows.into_iter().flatten().map(f32::to_bits));
            };
            if dynamic {
                let mut ids: Vec<_> = (0..boxes[layer].len()).collect();
                let mut words = Vec::new();
                moving_tree(&boxes[layer], &mut ids, &mut words, &emit);
                words
            } else {
                let entries = &mut owners.as_mut().expect("static tree owners")[layer];
                entries.clear();
                encode(&boxes[layer], None, None, |data, i| {
                    entries.push((word(data.len()), instances[layer][i].2));
                    emit(data, i);
                })
            }
        })
    }
}

/// Each layer is a forest in the existing stackless format. A draw leaves
/// the static tree once, on first motion, until the geometry changes.
mod changes;
pub(crate) use changes::{Prepared, Scan};

#[derive(Default)]
pub(crate) struct InstanceTrees {
    geometry: u64,
    changes: changes::Changes,
    capacity: usize,
    movers: Vec<usize>,
    dynamic: [Vec<u32>; 2],
    roots_at: Vec<usize>,
    pub(crate) triangles: Vec<Arc<[u32]>>,
    moving: Vec<bool>,
    fixed: [Vec<u32>; 2],
    // Word offset and owner of each static subtree instance.
    owners: [Vec<(u32, u32)>; 2],
    detail_start: usize,
}

impl InstanceTrees {
    pub(crate) fn keys(&mut self, landscape: Landscape<'_>, fields: u64) -> (u64, u64) {
        self.changes.keys(landscape, self.geometry, fields)
    }

    pub(crate) fn changed_count(&self) -> usize {
        self.changes.count()
    }

    // Only local triangle words are shared. The instance trees still own
    // each placement's transform, visibility, detail layer and motion.
    fn pack_triangles(&mut self, parts: &[Caster], mut offset: usize) {
        let mut seen = std::collections::HashMap::new();
        self.roots_at.clear();
        self.triangles.clear();
        for part in parts {
            if let Some(&(first, root)) = seen.get(&part.tree_key) {
                if first == &part.triangles {
                    self.roots_at.push(root);
                    continue;
                }
            }
            seen.insert(part.tree_key, (&part.triangles, offset));
            self.roots_at.push(offset);
            offset += part.triangles.len();
            self.triangles.push(part.triangles.clone());
        }
    }

    /// Emit word ranges relative to the landscape header. Triangle offsets
    /// stay fixed even when a draw is hidden or changes trees.
    pub fn update(
        &mut self,
        landscape: Landscape<'_>,
        geometry: u64,
        full: bool,
        mut write: impl FnMut(usize, &[u32]),
    ) -> usize {
        let parts = landscape.parts;
        let mut rebuild = self.geometry != geometry;
        let mut promoted = false;
        if rebuild {
            // Each internal node still has at least two children, so N
            // instance leaves need at most 2N - 1 nodes per nonempty tree.
            self.capacity = 2 + parts.iter().map(|p| p.roots.len()).sum::<usize>()
                * (2 * NODE_WORDS + INSTANCE_WORDS);
            self.pack_triangles(parts, self.capacity);
            self.geometry = geometry;
            self.changes.reset(landscape);
            self.movers.clear();
            self.moving = vec![false; parts.len()];
        } else {
            for index in self.changes.apply() {
                if !self.moving[index] {
                    self.moving[index] = true;
                    self.movers.push(index);
                    promoted = true;
                }
            }
        }
        if parts.is_empty() {
            return 0;
        }
        let capacity = self.capacity;
        let changed = rebuild || self.changes.count() != 0;
        if changed {
            self.dynamic = landscape.trees(self.movers.iter().copied(), &self.roots_at, None);
        }
        let dynamic = &self.dynamic;
        // A moving instance gets a new box in the dynamic tree. Invalidate its
        // old references in place. The unchanged boxes stay conservative for
        // every remaining caster. Compact if both forests no longer fit.
        let required = 2 + self.fixed.iter().chain(dynamic).map(Vec::len).sum::<usize>();
        rebuild |= required > capacity;
        if rebuild {
            self.fixed = landscape.trees(
                (0..parts.len()).filter(|&i| !self.moving[i]), &self.roots_at, Some(&mut self.owners),
            );
        }
        let mut ends = [0; 2];
        let mut at = 2;
        for layer in 0..2 {
            let whole = full || rebuild || (layer == 1 && self.detail_start != at);
            if promoted && !rebuild {
                for &(offset, owner) in &self.owners[layer] {
                    let root = &mut self.fixed[layer][offset as usize];
                    if self.moving[owner as usize] && *root != 0 {
                        *root = 0;
                        if !whole {
                            write(at + offset as usize, &[0]);
                        }
                    }
                }
            }
            if whole {
                write(at, &self.fixed[layer]);
            }
            if layer == 1 {
                self.detail_start = at;
            }
            at += self.fixed[layer].len();
            if changed || whole {
                write(at, &dynamic[layer]);
            }
            at += dynamic[layer].len();
            ends[layer] = word(at);
        }
        write(0, &ends);
        debug_assert!(at <= capacity);
        if crate::scene_delta_trace() {
            eprintln!("landscape sun: {} meshes, {} moving, static rebuild={rebuild}, {at} instance words",
                parts.len(), self.movers.len());
        }
        capacity
    }
}

#[test]
fn repeated_casters_share_only_identical_triangle_words() {
    let caster = |object, triangles: &[u32]| Caster {
        object,
        key: u64::from(word(object)),
        tree_key: 7,
        roof: std::sync::OnceLock::new(),
        detail: false,
        triangles: triangles.into(),
        roots: Arc::default(),
    };
    let parts = [caster(0, &[1, 2]), caster(1, &[1, 2]), caster(2, &[1, 3])];
    let mut trees = InstanceTrees::default();
    for start in [64, 128] {
        trees.pack_triangles(&parts, start);
        let uploaded: Vec<_> = trees.triangles.iter().flat_map(|t| t.iter().copied()).collect();
        assert_eq!(uploaded, [1, 2, 1, 3]);
        for (part, root) in parts.iter().zip(&trees.roots_at) {
            let offset = root - start;
            assert_eq!(&uploaded[offset..offset + part.triangles.len()], &*part.triangles);
        }
    }
}

#[test]
fn cached_landscape_keys_follow_live_edits_and_visibility() {
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: genos_math::Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let index = world.objects.len();
    world.objects.push(crate::Object {
        hidden: false,
        affects_light: false,
        bounds: crate::Bounds { center: [0.; 3], half: [1.; 3] },
        kind: DrawKind::Mesh {
            vertices: vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]],
            normals: vec![],
            texcoords: vec![],
            color: [1.; 3],
            colors: vec![],
            pose: crate::identity_pose(),
            emission: [0.; 3],
            surface: None,
        },
    });
    world.register_landscape(index);
    // Keep a static forest in both layers while one caster moves and hides.
    for n in 0..64 {
        let i = world.objects.len();
        world.objects.push(world.objects[index].clone());
        world.register_landscape(i);
        world.landscape[n + 1].detail = n % 2 == 0;
    }
    let mut resident = Vec::new();
    let mut trees = InstanceTrees::default();
    let mut sync = |world: &World, fields| {
        let scene = Landscape { world, parts: &world.landscape };
        let prepared = trees.scan(scene).and_then(|mut scan| {
            for object in 0..world.objects.len() {
                scan.visit(object);
            }
            scan.finish()
        });
        let (key, geometry) = match prepared {
            Some(scan) => scan.keys(&trees, fields),
            None => trees.keys(scene, fields),
        };
        assert_eq!((key, geometry), InstanceTrees::default().keys(scene, fields));
        let mut patch = |at: usize, data: &[u32]| {
            resident.resize(resident.len().max(at + data.len()), 0);
            resident[at..at + data.len()].copy_from_slice(data);
        };
        trees.update(scene, geometry, false, &mut patch);
        assert_eq!(trees.keys(scene, fields), (key, geometry));
        // Every byte a fresh upload would write must already be resident.
        trees.update(scene, geometry, true, |at, data| {
            assert_eq!(&resident[at..at + data.len()], data);
        });
        key
    };
    let original = sync(&world, 1);
    assert_ne!(sync(&world, 2), original);
    for x in [5., 9., 0.] {
        if let DrawKind::Mesh { pose, .. } = &mut world.objects[index].kind {
            pose[12] = x;
        }
        assert_eq!(sync(&world, 1) == original, x == 0.);
    }
    world.objects[index].hidden = true;
    assert_ne!(sync(&world, 1), original);
    world.objects[index].hidden = false;
    assert_eq!(sync(&world, 1), original);
    world.landscape[0].detail = true;
    assert_ne!(sync(&world, 1), original);
}
