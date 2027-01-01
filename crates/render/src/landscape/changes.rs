//! The public object vector can change without notifying the renderer.
//! Fixed scenery is immutable for its stream revision. Check only live poses.
use super::{DefaultHasher, Hash, Hasher, Landscape};

type Pose = Option<[u32; 16]>;

fn placement(index: usize, pose: &Pose) -> u64 {
    let mut hash = DefaultHasher::new();
    index.hash(&mut hash);
    pose.hash(&mut hash);
    hash.finish()
}

fn combined(fields: u64, geometry: u64, placements: u64) -> (u64, u64) {
    let mut hash = DefaultHasher::new();
    (fields, geometry, placements).hash(&mut hash);
    (hash.finish() | 1, geometry)
}

#[derive(Default)]
pub(super) struct Changes {
    layout: Vec<(u64, bool)>,
    scenery_revision: std::sync::Arc<()>,
    live: Vec<usize>,
    checked: usize,
    poses: Vec<Pose>,
    placements: u64,
    pending: Vec<(usize, Pose)>,
    next: u64,
}

impl Changes {
    pub(super) fn count(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn checked(&self) -> usize {
        self.checked
    }

    fn watch(&mut self, scene: Landscape<'_>) {
        self.scenery_revision = scene.world.scenery_revision.clone();
        self.live.clear();
        self.live.extend(scene.parts.iter().enumerate().filter_map(|(i, part)| {
            let fixed = scene.world.fixed_scenery.get(part.object).is_some_and(Option::is_some);
            (!fixed && !scene.world.dormant_fragment(part.object)).then_some(i)
        }));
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
        let same = std::sync::Arc::ptr_eq(&self.scenery_revision, &scene.world.scenery_revision);
        if same {
            self.checked = self.live.len();
        }
        for slot in 0..self.checked {
            let index = if same { self.live[slot] } else { slot };
            let part = &scene.parts[index];
            let old = &self.poses[index];
            if (part.key, part.detail) != self.layout[index] {
                return self.repack(scene, fields);
            }
            let pose = scene.pose(part).map(|p| p.map(f32::to_bits));
            if &pose != old {
                // Indexing each term distinguishes swapped transforms on different meshes.
                self.next ^= placement(index, old) ^ placement(index, &pose);
                self.pending.push((index, pose));
            }
        }
        // On replacement, even fixed poses may have changed. Reuse the
        // short list only after keys match the resident tree again.
        if !same && self.pending.is_empty() {
            self.watch(scene);
        }
        combined(fields, geometry, self.next)
    }

    fn repack(&mut self, scene: Landscape<'_>, fields: u64) -> (u64, u64) {
        self.pending.clear();
        self.checked = scene.parts.len();
        self.next = 0;
        let mut layout = DefaultHasher::new();
        for (index, part) in scene.parts.iter().enumerate() {
            (part.key, part.detail).hash(&mut layout);
            let pose = scene.pose(part).map(|p| p.map(f32::to_bits));
            self.next ^= placement(index, &pose);
            self.pending.push((index, pose));
        }
        combined(fields, layout.finish() | 1, self.next)
    }

    pub(super) fn reset(&mut self, scene: Landscape<'_>) {
        self.watch(scene);
        self.layout = scene.parts.iter().map(|p| (p.key, p.detail)).collect();
        self.poses = self.pending.iter().map(|(_, pose)| *pose).collect();
        self.placements = self.next;
    }

    pub(super) fn apply(&mut self, scene: Landscape<'_>) -> impl Iterator<Item = usize> + '_ {
        if !std::sync::Arc::ptr_eq(&self.scenery_revision, &scene.world.scenery_revision) {
            self.watch(scene);
        }
        self.placements = self.next;
        self.pending.iter().map(|&(index, pose)| {
            self.poses[index] = pose;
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
        (world, objects[999].1)
    };
    let (mut first, movable) = make(1.);
    let (second, _) = make(2.);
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
    assert_ne!(sync(&second, 1), original);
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
    Ok(())
}
