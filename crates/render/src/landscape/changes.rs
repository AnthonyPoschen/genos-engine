//! The public object vector can change without notifying the renderer.
//! Check poses once per draw. Only changed placements need rehashing.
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
    poses: Vec<Pose>,
    placements: u64,
    pending: Vec<(usize, Pose)>,
    next: u64,
}

impl Changes {
    pub(super) fn count(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn keys(&mut self, scene: Landscape<'_>, geometry: u64, fields: u64) -> (u64, u64) {
        self.pending.clear();
        if scene.parts.is_empty() {
            return (fields, 0);
        }
        if self.layout.len() != scene.parts.len() {
            return self.repack(scene, fields);
        }
        self.next = self.placements;
        for (index, ((part, layout), old)) in scene
            .parts
            .iter()
            .zip(&self.layout)
            .zip(&self.poses)
            .enumerate()
        {
            if (part.key, part.detail) != *layout {
                return self.repack(scene, fields);
            }
            let pose = scene.pose(part).map(|p| p.map(f32::to_bits));
            if &pose != old {
                // Indexing each term distinguishes swapped transforms on different meshes.
                self.next ^= placement(index, old) ^ placement(index, &pose);
                self.pending.push((index, pose));
            }
        }
        combined(fields, geometry, self.next)
    }

    fn repack(&mut self, scene: Landscape<'_>, fields: u64) -> (u64, u64) {
        self.pending.clear();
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
        self.scenery_revision = scene.world.scenery_revision.clone();
        self.layout = scene.parts.iter().map(|p| (p.key, p.detail)).collect();
        self.poses = self.pending.iter().map(|(_, pose)| *pose).collect();
        self.placements = self.next;
    }

    pub(super) fn apply(&mut self) -> impl Iterator<Item = usize> + '_ {
        self.placements = self.next;
        self.pending.iter().map(|&(index, pose)| {
            self.poses[index] = pose;
            index
        })
    }
}

/// Only a complete walk over the current immutable world yields a key.
pub(crate) struct Scan<'a> {
    scene: Landscape<'a>,
    changes: &'a mut Changes,
    index: usize,
    fixed: bool,
}

pub(crate) struct Prepared(u64);

impl Prepared {
    pub(crate) fn keys(self, trees: &super::InstanceTrees, fields: u64) -> (u64, u64) {
        combined(fields, trees.geometry, self.0)
    }
}

impl super::InstanceTrees {
    pub(crate) fn scan<'a>(&'a mut self, scene: Landscape<'a>) -> Option<Scan<'a>> {
        let changes = &mut self.changes;
        if scene.parts.is_empty() || changes.layout.len() != scene.parts.len() {
            return None;
        }
        changes.pending.clear();
        changes.next = changes.placements;
        let fixed = std::sync::Arc::ptr_eq(&changes.scenery_revision, &scene.world.scenery_revision);
        Some(Scan { scene, changes, index: 0, fixed })
    }
}

impl Scan<'_> {
    #[inline]
    pub(crate) fn visit(&mut self, object: usize) {
        let Some(part) = self.scene.parts.get(self.index) else { return };
        if part.object != object || self.changes.layout[self.index] != (part.key, part.detail) {
            return;
        }
        if self.fixed && self.scene.world.fixed_scenery.get(object).is_some_and(Option::is_some) {
            self.index += 1;
            return;
        }
        let pose = self.scene.pose(part).map(|p| p.map(f32::to_bits));
        let old = &self.changes.poses[self.index];
        if &pose != old {
            self.changes.next ^= placement(self.index, old) ^ placement(self.index, &pose);
            self.changes.pending.push((self.index, pose));
        }
        self.index += 1;
    }

    pub(crate) fn finish(self) -> Option<Prepared> {
        (self.index == self.scene.parts.len()).then_some(Prepared(self.changes.next))
    }
}
