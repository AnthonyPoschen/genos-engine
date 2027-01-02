//! Opaque landscape meshes keep their local triangle trees when a draw
//! moves or disappears. Only the tree over visible draws changes.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use genos_mesh::{Aabb, Bvh};

use crate::{mesh_field::inverse_rows, DrawKind, World};

const NODE_WORDS: usize = 8;
const INSTANCE_WORDS: usize = 14;

#[derive(Clone, Debug)]
pub(crate) struct Caster {
    pub(crate) object: usize,
    pub(crate) albedo: u32,
    source: u64,
    pub(crate) plant: Option<u16>,
    branch: Option<branches::Branch>,
    pub(crate) key: u64,
    pub(crate) roof: std::sync::OnceLock<crate::cone_field::RoofArea>,
    pub(crate) detail: bool,
    tree_key: u64,
    triangles: Arc<Tree>,
    roots: Arc<[(usize, Aabb)]>,
}

impl Caster {
    // One bound per compact placement. Keep the local triangle tree and its gaps.
    fn compact(mut self) -> Self {
        let bounds = self.roots.iter().fold(Aabb::EMPTY, |b, (_, r)| b.union(r));
        self.roots = [(0, bounds)].into();
        self
    }

    pub(crate) fn imported_albedo(&self, world: &World) -> Option<u32> {
        (self.plant.is_some() || self.source == world.albedo_source(self.object)).then_some(self.albedo)
    }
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
        self.landscape_caster_with(object, |surface| self.color_atlas.diffuse_mean(surface))
    }

    // Public mesh tints and material slots can change between pictures.
    // A plant batch has immutable vertex colours for its placement revision.
    pub(crate) fn albedo_source(&self, object: usize) -> u64 {
        let Some(DrawKind::Mesh { color, surface, texcoords, .. }) =
            self.objects.get(object).map(|o| &o.kind) else { return 0 };
        let mut key = DefaultHasher::new();
        color.map(f32::to_bits).hash(&mut key);
        if let Some(s) = surface.filter(|_| !texcoords.is_empty()) {
            let material = self.surfaces[s];
            material.color.hash(&mut key);
            material.metallic.to_bits().hash(&mut key);
            (material.material_flags & crate::MAT_ALPHA_METAL).hash(&mut key);
            if material.color[2] != 0 { self.color_atlas.key.hash(&mut key); }
        }
        key.finish()
    }

    fn caster_albedo(
        &self, object: usize, texture_mean: impl FnOnce(crate::Surface) -> [f32; 3],
    ) -> u32 {
        let DrawKind::Mesh { vertices, surface, texcoords, colors, color, .. } =
            &self.objects[object].kind else { return 0 };
        let tint = if let Some(batch) = plants::batch(self, &self.objects[object]) {
            batch.albedo.mean
        } else if colors.is_empty() {
            *color
        } else {
            crate::foliage::plants::Albedo::from_faces(vertices, colors).mean
        };
        let diffuse = if let Some(s) = surface.filter(|_| !texcoords.is_empty()) {
            let mean = texture_mean(self.surfaces[s]);
            std::array::from_fn(|i| tint[i] * mean[i])
        } else {
            tint
        };
        crate::mesh_field::pack_rgb9e5(diffuse)
    }

    pub(crate) fn landscape_caster_with(
        &self, object: usize, texture_mean: impl FnOnce(crate::Surface) -> [f32; 3],
    ) -> Option<Caster> {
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
        let albedo = self.caster_albedo(object, texture_mean);
        Some(self.triangle_caster(object, vertices, texcoords, colors, albedo))
    }

    fn triangle_caster(
        &self, object: usize, vertices: &[[f32; 3]], texcoords: &[[f32; 2]],
        colors: &[[f32; 3]], albedo: u32,
    ) -> Caster {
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
        albedo.hash(&mut hash);
        Caster {
            object,
            albedo,
            source: self.albedo_source(object),
            plant: None,
            branch: None,
            key: hash.finish(),
            roof: std::sync::OnceLock::new(),
            detail: false,
            tree_key,
            triangles: Arc::new(Tree::Owned(triangles.into())),
            roots: roots.into(),
        }
    }

    /// Mark a visible repeated terrain draw as fixed until the stream is replaced.
    /// Call during import only, after excluding all moving and damageable objects.
    pub fn fix_terrain_placement(&mut self, index: usize) {
        if self.terrain_prototypes.get(index).is_some_and(|&id| id != usize::MAX)
            && !self.objects[index].hidden
        {
            self.dormant = None;
            self.scenery.take();
            self.fixed_scenery[index] = Some(crate::pack::relief::bounds(self, &self.objects[index]));
        }
    }

    /// Move a terrain stream's draws, sun casters and material tables together.
    pub fn move_landscape_from(&mut self, old: &mut Self, range: std::ops::Range<usize>) {
        std::mem::swap(&mut self.surfaces, &mut old.surfaces);
        std::mem::swap(&mut self.color_atlas, &mut old.color_atlas);
        std::mem::swap(&mut self.normal_atlas, &mut old.normal_atlas);
        std::mem::swap(&mut self.occlusion, &mut old.occlusion);
        let start = self.objects.len();
        for (index, scale) in std::mem::take(&mut old.lod_scales) {
            if range.contains(&index) {
                self.lod_scales.insert(start + (index - range.start), scale);
            } else {
                let offset = if index >= range.end { range.len() } else { 0 };
                old.lod_scales.insert(index - offset, scale);
            }
        }
        if !old.cooked_dags.is_empty() {
            for (index, dag) in std::mem::take(&mut old.cooked_dags) {
                if range.contains(&index) {
                    self.attach_cooked_dag(start + (index - range.start), dag);
                } else {
                    let offset = if index >= range.end { range.len() } else { 0 };
                    old.attach_cooked_dag(index - offset, dag);
                }
            }
        }
        self.transfer_levels(old, &range, start);
        if !old.terrain_prototypes.is_empty() {
            self.dormant = None;
            self.scenery.take();
            old.dormant = None;
            old.scenery.take();
            self.scenery_revision = Arc::default();
            old.scenery_revision = Arc::default();
            old.fixed_scenery.resize(old.objects.len(), None);
            self.fixed_scenery.resize(start, None);
            self.fixed_scenery.extend(old.fixed_scenery.drain(range.clone()));
            old.terrain_prototypes.resize(old.objects.len(), usize::MAX);
            self.terrain_prototypes.resize(start, usize::MAX);
            for id in old.terrain_prototypes.drain(range.clone()) {
                self.terrain_prototypes.push(if range.contains(&id) {
                    start + (id - range.start)
                } else {
                    usize::MAX
                });
            }
            for id in &mut old.terrain_prototypes {
                if range.contains(id) {
                    *id = usize::MAX;
                } else if *id != usize::MAX && *id >= range.end {
                    *id -= range.len();
                }
            }
        }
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
        for object in &old.objects[range.clone()] {
            if let DrawKind::Mesh { surface: Some(slot), .. } = object.kind {
                if let Some(batch) = old.plants.remove(&slot) {
                    self.plants.insert(slot, batch);
                }
            }
        }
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
        if object.hidden {
            return None;
        }
        if let Some(branch) = part.branch {
            return branch.pose(self.world, &object.kind);
        }
        let DrawKind::Mesh { pose, .. } = &object.kind else { return None };
        match part.plant {
            Some(id) => plants::pose(self.world, object, id),
            None => Some(*pose),
        }
    }

    fn trees(
        &self,
        indices: impl Iterator<Item = usize>,
        roots_at: &[usize],
        colors: &[u32],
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
            let Some(mut rows) = inverse_rows(pose) else {
                continue;
            };
            // Keep the world origin separate so rays can subtract it before
            // the inverse linear transform, even far from the map origin.
            for (row, origin) in rows.iter_mut().zip(&pose[12..15]) {
                row[3] = *origin;
            }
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
                instances[layer].push((word(root + node), rows, index));
            }
        }
        std::array::from_fn(|layer| {
            if boxes[layer].is_empty() {
                if let Some(entries) = owners.as_mut() { entries[layer].clear(); }
                return Vec::new();
            }
            let emit = |data: &mut Vec<u32>, i: usize| {
                let (root, rows, owner) = instances[layer][i];
                data.push(root);
                data.extend(rows.into_iter().flatten().map(f32::to_bits));
                data.push(colors[owner]);
            };
            if let Some(owners) = owners.as_mut() {
                let entries = &mut owners[layer];
                entries.clear();
                encode(&boxes[layer], None, None, |data, i| {
                    entries.push((word(data.len()), word(instances[layer][i].2)));
                    emit(data, i);
                })
            } else {
                let mut ids: Vec<_> = (0..boxes[layer].len()).collect();
                let mut words = Vec::new();
                moving_tree(&boxes[layer], &mut ids, &mut words, &emit);
                words
            }
        })
    }
}

mod branches;
mod changes;
mod paging;
mod rays;
pub(crate) use rays::RayScene;
mod plants;
pub(crate) use paging::Tree;
pub use paging::ShadowStream;

/// Each layer is a forest in the existing stackless format. A draw leaves
/// the static tree once, on first motion, until the geometry changes.
#[derive(Default)]
pub(crate) struct InstanceTrees {
    geometry: u64,
    changes: changes::Changes,
    capacity: usize,
    movers: Vec<usize>,
    dynamic: [Vec<u32>; 2],
    roots_at: Vec<usize>,
    pub(crate) triangles: Vec<Arc<Tree>>,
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

    pub(crate) fn checked_count(&self) -> usize {
        self.changes.checked()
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
                if Arc::ptr_eq(first, &part.triangles) || first.words() == part.triangles.words() {
                    self.roots_at.push(root);
                    continue;
                }
            }
            seen.insert(part.tree_key, (&part.triangles, offset));
            self.roots_at.push(offset);
            offset += part.triangles.words().len();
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
            for index in self.changes.apply(landscape) {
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
            self.dynamic = landscape.trees(self.movers.iter().copied(), &self.roots_at, &self.changes.colors, None);
        }
        let dynamic = &self.dynamic;
        // A moving instance gets a new box in the dynamic tree. Invalidate its
        // old references in place. The unchanged boxes stay conservative for
        // every remaining caster. Compact if both forests no longer fit.
        let required = 2 + self.fixed.iter().chain(dynamic).map(Vec::len).sum::<usize>();
        rebuild |= required > capacity;
        if rebuild {
            self.fixed = landscape.trees(
                (0..parts.len()).filter(|&i| !self.moving[i]), &self.roots_at, &self.changes.colors, Some(&mut self.owners),
            );
        }
        let mut ends = [0; 2];
        let mut at = 2;
        for layer in 0..2 {
            let whole = full || rebuild || (layer == 1 && self.detail_start != at);
            if promoted && !rebuild {
                for &(offset, owner) in &self.owners[layer] {
                    let offset = usize::try_from(offset).unwrap_or(usize::MAX);
                    let owner = usize::try_from(owner).unwrap_or(usize::MAX);
                    let root = &mut self.fixed[layer][offset];
                    if self.moving[owner] && *root != 0 {
                        *root = 0;
                        if !whole {
                            write(at + offset, &[0]);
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
        albedo: 0,
        source: 0,
        plant: None,
        branch: None,
        key: u64::from(word(object)),
        tree_key: 7,
        roof: std::sync::OnceLock::new(),
        detail: false,
        triangles: Arc::new(Tree::Owned(triangles.into())),
        roots: Arc::default(),
    };
    let parts = [caster(0, &[1, 2]), caster(1, &[1, 2]), caster(2, &[1, 3])];
    let mut trees = InstanceTrees::default();
    for start in [64, 128] {
        trees.pack_triangles(&parts, start);
        let uploaded: Vec<_> = trees.triangles.iter().flat_map(|t| t.words().iter().copied()).collect();
        assert_eq!(uploaded, [1, 2, 1, 3]);
        for (part, root) in parts.iter().zip(&trees.roots_at) {
            let offset = root - start;
            assert_eq!(&uploaded[offset..offset + part.triangles.words().len()], part.triangles.words());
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
            vertices: vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]].into(),
            normals: Default::default(),
            texcoords: Default::default(),
            color: [1.; 3],
            colors: Default::default(),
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
    let mut resident_meshes = None;
    let mut sync = |world: &World, fields| {
        let scene = Landscape { world, parts: &world.landscape };
        let (key, geometry) = trees.keys(scene, fields);
        assert_eq!((key, geometry), InstanceTrees::default().keys(scene, fields));
        let mut patch = |at: usize, data: &[u32]| {
            resident.resize(resident.len().max(at + data.len()), 0);
            resident[at..at + data.len()].copy_from_slice(data);
        };
        trees.update(scene, geometry, false, &mut patch);
        assert_eq!(trees.keys(scene, fields), (key, geometry));
        // Hardware and software must agree after dragging, hiding or
        // reclassifying a caster. Mesh references remain shared.
        let anchor = [15., 2., 1.];
        let rays = trees.ray_input(anchor, resident_meshes.clone())().expect("static copies remain visible");
        if resident_meshes.is_none() || world.landscape[0].detail {
            assert_eq!(rays.vertices, [[0.; 3], [1., 0., 0.], [0., 1., 0.]]);
            assert_eq!(rays.meshes.len(), 1);
        } else {
            assert!(rays.vertices.is_empty() && rays.meshes.is_empty());
        }
        resident_meshes = Some((rays.geometry, rays.indices));
        // The material bound for a ray hit must follow live tint edits,
        // independent of geometry and placement revisions.
        if let DrawKind::Mesh { color, .. } = &world.objects[index].kind {
            assert_eq!(crate::cache_probe::unpack_rgb9e5(trees.changes.colors[0]), *color);
        }
        let mut instances = rays.placements.iter();
        for caster in scene.parts {
            if let Some(pose) = scene.pose(caster) {
                let (rows, mesh, mask, owner) = instances.next().expect("visible instance");
                assert_eq!(usize::from(*owner), caster.object + 1);
                assert_eq!(*mesh, 0);
                assert_eq!(*mask, if caster.detail { 2 } else { 1 });
                assert_eq!([rows[3], rows[7], rows[11]], [pose[12] - 15., -2., -1.]);
            }
        }
        assert!(instances.next().is_none());
        // Every byte a fresh upload would write must already be resident.
        trees.update(scene, geometry, true, |at, data| {
            assert_eq!(&resident[at..at + data.len()], data);
        });
        key
    };
    let original = sync(&world, 1);
    assert_ne!(sync(&world, 2), original);
    for tint in [[1., 0., 0.], [0., 0., 1.], [1.; 3]] {
        if let DrawKind::Mesh { color, .. } = &mut world.objects[index].kind {
            *color = tint;
        }
        assert_eq!(sync(&world, 1) == original, tint == [1.; 3]);
    }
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

#[test]
fn repeated_landscape_nodes_share_geometry_and_texture() -> Result<(), Box<dyn std::error::Error>> {
    use crate::nanite_world::{NanitePackedShape, NaniteWorldCompiler};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/quad.glb");
    let mut scene = genos_load::load_gltf_file(path)?;
    scene.meshes[0].primitives.truncate(1);
    let mut baseline = None;
    for count in [1_usize, 100_000] {
        scene.instances.resize(count, scene.instances[0].clone());
        let mut offset = 0.;
        for node in &mut scene.instances {
            node.transform[12] = offset;
            offset += 1.;
        }
        let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
            position: genos_math::Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [0.; 3],
        }));
        world.objects.clear();
        let start = std::time::Instant::now();
        let objects: Vec<_> = world.terrain_parts(&scene, true).collect();
        let elapsed = start.elapsed();
        let mut memory = crate::FrameMemory::default();
        let mut compiler = NaniteWorldCompiler::default();
        compiler.begin_frame();
        memory.begin_frame();
        let mut camera = genos_scene::Camera::new(0., 0., 0.);
        camera.parallel_half = 110_000.;
        let matrix = genos_scene::view_proj(&camera, 1.);
        let (pack, _, _) = crate::pack::pack_frame_with_lens(
            &world, &matrix, [0.; 3], &mut memory, None, None,
            crate::pack::PlantRaster { batch_terrain: true, ..Default::default() },
        );
        assert_eq!(pack.draws.len(), 1);
        let index = pack.draw_object[0];
        assert!(compiler.push_packed_shape(&world, &NanitePackedShape {
            draw: &pack.draws[0],
            grouped: pack.copies.contains_key(&index),
            copies: pack.copies.get(&index).map_or(&[], Vec::as_slice),
            object_id: 0, obj_index: Some(index), skin_base: 0, skin_count: 0,
            opaque_batch_track: false, eye: [0.; 3],
        }));
        let frame = compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., -1.], None);
        assert_eq!(frame.instances.len(), count);
        assert_eq!(frame.candidates.len(), count);
        for (x, instance) in (0_u32..).zip(&frame.instances) {
            let node = &scene.instances[usize::try_from(x)?];
            assert_eq!(instance.col3[0].to_bits(), node.transform[12].to_bits());
            assert_eq!(frame.candidates.decoded(usize::try_from(x)?), [x, frame.candidates.decoded(0)[1]]);
        }
        let uploads = frame.pool_delta.ok_or("no geometry upload")?;
        let geometry = std::mem::size_of_val(&uploads.vertices[..])
            + std::mem::size_of_val(&uploads.indices[..])
            + std::mem::size_of_val(&uploads.clusters[..]);
        let texture = world.color_atlas.rgba.len();
        eprintln!("{count} placements, import {elapsed:?}, GPU geometry upload {geometry} B, pool {} B, atlas {texture} B", compiler.pool_live_bytes());
        assert!(geometry > 0 && texture > 0);
        let usage = (geometry, compiler.pool_live_bytes(), texture);
        assert_eq!(usage, *baseline.get_or_insert(usage));
        assert_eq!(world.landscape.len(), count);
        for (part, &(_, index)) in world.landscape.iter().zip(&objects) {
            assert_eq!(part.object, index);
            assert!(Arc::ptr_eq(&world.landscape[0].triangles, &part.triangles));
        }
    }
    Ok(())
}

#[test]
fn cooked_terrain_keeps_visible_transforms_when_the_scene_reloads() -> Result<(), Box<dyn std::error::Error>> {
    use crate::nanite_world::{NanitePackedShape, NaniteWorldCompiler};
    use crate::pack::{pack_frame_with_lens, PlantRaster};

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/quad.glb");
    let mut scene = genos_load::load_gltf_file(path)?;
    scene.meshes[0].primitives.truncate(1);
    scene.materials[0].alpha_mode = genos_load::AlphaMode::Mask(0.4);
    let dag = Arc::new(genos_cook::build_primitive_cluster_dag(
        &scene.meshes[0].primitives[0], genos_load::LIMITS_128_128,
    ));
    scene.instances.resize(4, scene.instances[0].clone());
    for (node, x) in scene.instances.iter_mut().zip([0., 1., 2., 200.]) {
        node.transform[12] = x;
    }
    scene.instances[2].transform[5] = 3.;
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: genos_math::Vec3::ZERO, half_x: 1., half_z: 1., color: [0.; 3],
    }));
    world.objects[0].hidden = true;
    let mut old = world.clone();
    old.objects.clear();
    for (_, index) in old.terrain_parts(&scene, true).collect::<Vec<_>>() {
        old.attach_cooked_dag(index, dag.clone());
        if index != 0 { old.fix_terrain_placement(index); }
    }
    old.objects[0].hidden = true;
    world.move_landscape_from(&mut old, 0..4);
    assert!(world.cooked_dag(2).is_some_and(|active| Arc::ptr_eq(&dag, active)));
    let mut camera = genos_scene::Camera::new(0., 0., 0.);
    camera.parallel_half = 10.;
    let matrix = genos_scene::view_proj(&camera, 1.);
    let mut memory = crate::FrameMemory::default();
    memory.begin_frame();
    let (pack, _, _) = pack_frame_with_lens(
        &world, &matrix, [0.; 3], &mut memory, None, None,
        PlantRaster { batch_terrain: true, ..Default::default() },
    );
    assert_eq!(pack.draw_object, [2]);
    let mut compiler = NaniteWorldCompiler::default();
    compiler.begin_frame();
    assert!(compiler.push_packed_shape(&world, &NanitePackedShape {
        grouped: true,
        draw: &pack.draws[0], copies: &pack.copies[&2], object_id: 0, obj_index: Some(2),
        skin_base: 0, skin_count: 0, opaque_batch_track: false, eye: [0.; 3],
    }));
    let frame = compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., -1.], None);
    assert_eq!(frame.instances.len(), 2);
    assert_eq!(frame.instances[0].max_scale().to_bits(), 1_f32.to_bits());
    assert_eq!(frame.instances[1].max_scale().to_bits(), 3_f32.to_bits());
    assert_eq!(frame.instances[1].col3[0].to_bits(), 2_f32.to_bits());
    assert_eq!(frame.instances[0].meta[0], frame.instances[1].meta[0]);
    let material = &frame.materials[usize::try_from(frame.instances[0].meta[0])?];
    assert_eq!(material.base_color_factor[3].to_bits(), 0.4_f32.to_bits());
    assert!(material.color_atlas_rect[2] > 0.);
    assert_eq!(compiler.uncooked_builds(), 0);
    memory.finish_frame();
    world.objects[1].hidden = false;
    memory.begin_frame();
    let (zoom, _, _) = pack_frame_with_lens(
        &world, &matrix, [0.; 3], &mut memory, Some(&matrix), None, PlantRaster::default(),
    );
    assert_eq!(zoom.draw_object, [1, 2, 3]);
    memory.finish_frame();
    world.objects[1].hidden = true;
    world.set_dormant_fragments([1].into_iter());
    world.release_terrain_placements([3]);
    let DrawKind::Mesh { pose, .. } = &mut world.objects[3].kind else { unreachable!() };
    pose[12] = 6.;
    world.objects[3].bounds.center[0] += 4.;
    memory.begin_frame();
    compiler.begin_frame();
    let (moved, _, _) = pack_frame_with_lens(
        &world, &matrix, [0.; 3], &mut memory, None, None,
        PlantRaster { batch_terrain: true, ..Default::default() },
    );
    for (draw, &index) in moved.draws.iter().zip(&moved.draw_object) {
        assert!(compiler.push_packed_shape(&world, &NanitePackedShape {
            grouped: moved.copies.contains_key(&index),
            draw, copies: moved.copies.get(&index).map_or(&[], Vec::as_slice),
            object_id: 0, obj_index: Some(index), skin_base: 0, skin_count: 0,
            opaque_batch_track: false, eye: [0.; 3],
        }));
    }
    let frame = compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., -1.], None);
    let mut positions: Vec<_> = frame.instances.iter().map(|i| i.col3[0].to_bits()).collect();
    positions.sort_unstable();
    assert_eq!(positions, [1_f32.to_bits(), 6_f32.to_bits()]);
    Ok(())
}

#[test]
fn only_the_main_view_skips_subpixel_terrain() -> Result<(), genos_load::LoadError> {
    use crate::pack::{pack_frame_with_lens, PlantRaster};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/quad.glb");
    let mut scene = genos_load::load_gltf_file(path)?;
    scene.meshes[0].primitives.truncate(1);
    scene.instances.resize(2, scene.instances[0].clone());
    scene.instances[1].transform[14] = -2_000.;
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: genos_math::Vec3::ZERO, half_x: 1., half_z: 1., color: [0.; 3],
    }));
    world.objects.clear();
    for (_, index) in world.terrain_parts(&scene, true).collect::<Vec<_>>() {
        world.fix_terrain_placement(index);
    }
    let camera = genos_scene::Camera::new(0., 0., 0.);
    let matrix = genos_scene::view_proj(&camera, 1.);
    let visible = |extent, zoom: bool| {
        let mut memory = crate::FrameMemory::default();
        memory.begin_frame();
        let raster = PlantRaster {
            batch_terrain: !zoom, viewport: [extent; 2], ..Default::default()
        };
        let (pack, _, _) = pack_frame_with_lens(
            &world, &matrix, [0.; 3], &mut memory, zoom.then_some(&matrix), None, raster,
        );
        pack.draw_object.len() + pack.copies.values().map(Vec::len).sum::<usize>()
    };
    assert_eq!(visible(256, false), 1);
    assert_eq!(visible(8192, false), 2);
    assert_eq!(visible(256, true), 2);
    assert_eq!(world.landscape.len(), 2);
    Ok(())
}
