//! The public object vector can change without notifying the renderer.
//! Fixed scenery is immutable for its stream revision. Check only live poses.
use super::{DefaultHasher, Hash, Hasher, Landscape};
use crate::foliage::spatial::Index;
use std::sync::{Arc, Weak};

struct Run {
    slots: std::ops::Range<usize>,
    index: Option<Weak<Index>>,
}

impl Run {
    fn visible_index<'a>(scene: Landscape<'a>, start: usize) -> Option<&'a Arc<Index>> {
        let object = scene.world.objects.get(scene.parts[start].object)?;
        if object.hidden {
            return None;
        }
        Some(&super::plants::batch(scene.world, object)?.index)
    }

    fn unchanged(&self, scene: Landscape<'_>) -> bool {
        if scene.parts[self.slots.start].plant.is_none() {
            return false;
        }
        match (&self.index, Self::visible_index(scene, self.slots.start)) {
            (None, None) => true,
            (Some(old), Some(now)) => std::ptr::eq(old.as_ptr(), Arc::as_ptr(now)),
            _ => false,
        }
    }
}

type Pose = Option<[u32; 16]>;

fn placement(index: usize, pose: &Pose) -> u64 {
    let mut hash = DefaultHasher::new();
    index.hash(&mut hash);
    pose.hash(&mut hash);
    hash.finish()
}

fn material(index: usize, source: u64) -> u64 {
    if source == 0 { return 0; }
    let mut hash = DefaultHasher::new();
    (index, source).hash(&mut hash);
    hash.finish()
}

// Several instances can share a tile whose atlas revision just changed.
// Reduce it once during the update, even when the old tint no longer applies.
type TileMeans = std::collections::HashMap<([u32; 4], u32, u32), [f32; 3]>;

fn current_color(scene: Landscape<'_>, part: &super::Caster, tiles: &mut TileMeans) -> u32 {
    let world = scene.world;
    part.imported_albedo(world).unwrap_or_else(|| {
        world.caster_albedo(part.object, |s| {
            let id = (s.color, s.material_flags & crate::MAT_ALPHA_METAL, s.metallic.to_bits());
            *tiles.entry(id).or_insert_with(|| world.color_atlas.diffuse_mean(s))
        })
    })
}

fn combined(fields: u64, geometry: u64, placements: u64) -> (u64, u64) {
    let mut hash = DefaultHasher::new();
    (fields, geometry, placements).hash(&mut hash);
    (hash.finish() | 1, geometry)
}

#[derive(Default)]
pub(super) struct Changes {
    layout: Vec<(u64, bool, u16)>,
    scenery_revision: Arc<()>,
    atlas: u64,
    live: Vec<Run>,
    refresh: bool,
    checked: usize,
    poses: Vec<Pose>,
    placements: u64,
    pending: Vec<(usize, Pose, u64)>,
    sources: Vec<u64>,
    pub(super) colors: Vec<u32>,
    materials: u64,
    next_materials: u64,
    next: u64,
}

impl Changes {
    pub(super) fn placement_key(&self) -> u64 {
        self.placements
    }

    pub(super) fn ray_poses(&self, roots: &[usize]) -> Vec<([f32; 16], usize, bool, u16)> {
        self.poses.iter().zip(roots).zip(&self.layout)
            .filter_map(|((pose, &root), &(_, trim, owner))| {
                pose.map(|bits| (bits.map(f32::from_bits), root, trim, owner))
            })
            .collect()
    }

    pub(super) fn count(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn checked(&self) -> usize {
        self.checked
    }

    fn watch(&mut self, scene: Landscape<'_>) {
        self.scenery_revision = scene.world.scenery_revision.clone();
        self.atlas = scene.world.color_atlas.key;
        self.live.clear();
        self.refresh = false;
        for (i, part) in scene.parts.iter().enumerate() {
            let fixed = scene.world.fixed_scenery.get(part.object).is_some_and(Option::is_some);
            if fixed || scene.world.dormant_fragment(part.object) {
                continue;
            }
            if let Some(run) = self.live.last_mut() {
                let first = &scene.parts[run.slots.start];
                let group = |caster: &super::Caster| caster.plant.map(|_| caster.object);
                if run.slots.end == i && group(first) == group(part) {
                    run.slots.end += 1;
                    continue;
                }
            }
            self.live.push(Run {
                slots: i..i + 1,
                index: part.plant.and_then(|_| Run::visible_index(scene, i)).map(Arc::downgrade),
            });
        }
    }

    pub(super) fn keys(&mut self, scene: Landscape<'_>, geometry: u64, fields: u64) -> (u64, u64) {
        self.pending.clear();
        self.checked = scene.parts.len();
        if scene.parts.is_empty() {
            return (fields, 0);
        }
        if self.layout.len() != scene.parts.len() {
            return self.repack(scene, fields);
        }
        self.next = self.placements;
        self.next_materials = self.materials;
        let same = self.atlas == scene.world.color_atlas.key
            && std::sync::Arc::ptr_eq(&self.scenery_revision, &scene.world.scenery_revision);
        self.refresh = !same;
        self.checked = 0;
        // A batch shares one immutable placement index. Wind never moves its rest shadows.
        let full = [Run { slots: 0..scene.parts.len(), index: None }];
        let runs = if same { &self.live[..] } else { &full };
        for index in runs.iter().filter(|run| !same || !run.unchanged(scene)).flat_map(|run| run.slots.clone()) {
            self.checked += 1;
            self.refresh |= scene.parts[index].plant.is_some();
            let part = &scene.parts[index];
            let old = &self.poses[index];
            if (part.key, part.detail, part.surface_owner()) != self.layout[index] {
                return self.repack(scene, fields);
            }
            let pose = scene.pose(part).map(|p| p.map(f32::to_bits));
            let source = if part.plant.is_some() { 0 } else { scene.world.albedo_source(part.object) };
            if &pose != old || source != self.sources[index] {
                self.next_materials ^= material(index, source) ^ material(index, self.sources[index]);
                // Indexing each term distinguishes swapped transforms on different meshes.
                self.next ^= placement(index, old) ^ placement(index, &pose);
                self.pending.push((index, pose, source));
            }
        }
        // On replacement, even fixed poses may have changed. Reuse the
        // short list only after keys match the resident tree again.
        if self.refresh && self.pending.is_empty() {
            self.watch(scene);
        }
        combined(fields ^ self.next_materials, geometry, self.next)
    }

    fn repack(&mut self, scene: Landscape<'_>, fields: u64) -> (u64, u64) {
        self.pending.clear();
        self.checked = scene.parts.len();
        self.next = 0;
        self.next_materials = 0;
        let mut layout = DefaultHasher::new();
        for (index, part) in scene.parts.iter().enumerate() {
            (part.key, part.detail, part.surface_owner()).hash(&mut layout);
            let pose = scene.pose(part).map(|p| p.map(f32::to_bits));
            self.next ^= placement(index, &pose);
            let source = if part.plant.is_some() { 0 } else { scene.world.albedo_source(part.object) };
            self.next_materials ^= material(index, source);
            self.pending.push((index, pose, source));
        }
        combined(fields ^ self.next_materials, layout.finish() | 1, self.next)
    }

    pub(super) fn reset(&mut self, scene: Landscape<'_>) {
        self.watch(scene);
        self.layout = scene.parts.iter().map(|p| (p.key, p.detail, p.surface_owner())).collect();
        self.poses = self.pending.iter().map(|(_, pose, _)| *pose).collect();
        self.sources = self.pending.iter().map(|&(_, _, source)| source).collect();
        let mut tiles = TileMeans::new();
        self.colors = scene.parts.iter().map(|part| current_color(scene, part, &mut tiles)).collect();
        self.materials = self.next_materials;
        self.placements = self.next;
    }

    pub(super) fn apply<'a>(&'a mut self, scene: Landscape<'a>) -> impl Iterator<Item = usize> + 'a {
        if self.refresh {
            self.watch(scene);
        }
        self.placements = self.next;
        self.materials = self.next_materials;
        let mut tiles = TileMeans::new();
        let sources = &mut self.sources;
        let colors = &mut self.colors;
        let poses = &mut self.poses;
        self.pending.iter().map(move |&(index, pose, source)| {
            if sources[index] != source {
                sources[index] = source;
                colors[index] = current_color(scene, &scene.parts[index], &mut tiles);
            }
            poses[index] = pose;
            index
        })
    }
}

#[test]
fn shadow_checks_skip_fixed_poses_until_the_stream_changes() -> Result<(), Box<dyn std::error::Error>> {
    use super::{InstanceTrees, World};

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/quad.glb");
    let mut scene = genos_load::load_gltf_file(path)?;
    scene.meshes[0].primitives.truncate(1);
    scene.instances.resize(1000, scene.instances[0].clone());
    let make = |x| {
        let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
            position: genos_math::Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [0.; 3],
        }));
        let mut input = scene.clone();
        input.instances[0].transform[12] = x;
        let objects = world.terrain_parts(&input, true).collect::<Vec<_>>();
        for &(_, index) in &objects[..999] {
            world.fix_terrain_placement(index);
        }
        (world, objects[999].1, objects[0].1)
    };
    let (mut first, movable, child) = make(1.);
    let (second, _, _) = make(2.);
    let mut trees = InstanceTrees::default();
    let mut sync = |world: &World, checked| {
        let landscape = Landscape { world, parts: &world.landscape };
        let (key, geometry) = trees.keys(landscape, 1);
        trees.update(landscape, geometry, false, |_, _| {});
        assert_eq!(trees.keys(landscape, 1), (key, geometry));
        assert_eq!(trees.checked_count(), checked);
        key
    };
    let original = sync(&first, 1);
    let translated = sync(&second, 1);
    assert_ne!(translated, original);
    assert_eq!(sync(&first, 1), original);
    first.objects[movable].hidden = true;
    let hidden = sync(&first, 1);
    assert_ne!(hidden, original);
    first.set_dormant_fragments(std::iter::once(movable));
    assert_eq!(sync(&first, 0), hidden);
    assert!(!first.loose_objects(true).any(|i| i == movable));
    first.objects[movable].hidden = false;
    first.set_dormant_fragments(std::iter::once(movable));
    assert!(first.loose_objects(true).any(|i| i == movable));
    assert_eq!(sync(&first, 1), original);
    first.release_terrain_placements([child]);
    let set_x = |world: &mut World, x| {
        let crate::DrawKind::Mesh { pose, .. } = &mut world.objects[child].kind else { unreachable!() };
        pose[12] = x;
    };
    set_x(&mut first, 2.);
    assert_eq!(sync(&first, 2), translated);
    set_x(&mut first, 1.);
    assert_eq!(sync(&first, 2), original);
    first.objects[child].hidden = true;
    assert_ne!(sync(&first, 2), original);
    first.objects[child].hidden = false;
    assert_eq!(sync(&first, 2), original);
    Ok(())
}
