//! Parent link and the world matrix it produces.
//!
//! A root's world matrix is its local translation, rotation, and scale. A
//! child's world matrix is the parent's world matrix times the child's local
//! matrix. One job stage runs per depth. The store rejects a cycle at the
//! insert, including a decoded delta, and the previous parent stays. A mutable
//! borrow cannot retarget the link.

use genos_ecs::{push_u32, read_u32, Component, DecodeError, SceneHandle, StoreError};
use genos_jobs::Order;
use genos_math::{Mat4, Vec3};

use crate::transform::{world_matrices, yaw_about_y, LocalTransform};
use crate::types::Scene;

/// The parent of one placed object. The root has no `Parent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parent {
    /// Handle of the parent object.
    pub of: SceneHandle,
}

impl Component for Parent {
    fn component_name() -> &'static str {
        "parent"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_u32(out, self.of.index());
        push_u32(out, self.of.generation());
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let index = read_u32(&mut input)?;
        let generation = read_u32(&mut input)?;
        if !input.is_empty() {
            return Err(DecodeError::Trailing);
        }
        let Some(of) = SceneHandle::new(index, generation) else {
            return Err(DecodeError::Truncated);
        };
        Ok(Self { of })
    }

    fn is_edge() -> bool {
        true
    }

    fn edge_target(&self) -> Option<SceneHandle> {
        Some(self.of)
    }
}

/// Why a parent write did not apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HierarchyError {
    /// The child or the parent handle is not live.
    Stale,
    /// The link would make the child an ancestor of itself.
    Cycle,
}

impl std::fmt::Display for HierarchyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stale => formatter.write_str("scene handle is stale"),
            Self::Cycle => formatter.write_str("parent link would cycle"),
        }
    }
}

impl std::error::Error for HierarchyError {}

/// Set `child`'s parent. A cycle increments [`Scene::cycle_rejects`] and
/// leaves the stored parent as it was.
///
/// The store is the check. A direct [`genos_ecs::World::insert`] of [`Parent`]
/// uses that same check.
///
/// # Errors
///
/// [`HierarchyError::Stale`] when either handle is not live.
/// [`HierarchyError::Cycle`] when the link would loop.
pub fn set_parent(
    scene: &mut Scene,
    child: SceneHandle,
    parent: SceneHandle,
) -> Result<(), HierarchyError> {
    match scene.objects.insert(child, Parent { of: parent }) {
        Ok(()) => Ok(()),
        Err(StoreError::Cycle) => {
            scene.cycle_rejects = scene.cycle_rejects.saturating_add(1);
            Err(HierarchyError::Cycle)
        }
        Err(
            StoreError::Stale
            | StoreError::Missing
            | StoreError::Full
            | StoreError::Unknown
            | StoreError::Decode
            | StoreError::Edge,
        ) => Err(HierarchyError::Stale),
    }
}

/// World position of `local`, which is expressed in the object's local coordinates.
///
/// The local origin sits on the object's translation. A handle that is not in
/// this scene returns `local`.
#[must_use]
pub fn world_point(scene: &Scene, handle: SceneHandle, local: Vec3) -> Vec3 {
    let Some(anchor) = local_translation(scene, handle) else {
        return local;
    };
    let Some(matrix) = world_matrix_of(scene, handle) else {
        return local;
    };
    matrix.transform_point(local - anchor)
}

/// Yaw about +Y of the world rotation, in radians.
#[must_use]
pub fn world_yaw(scene: &Scene, handle: SceneHandle) -> f32 {
    world_matrix_of(scene, handle).map_or(0.0, matrix_yaw)
}

/// World matrix of `handle`'s parent. `None` when `handle` is a root.
pub(crate) fn parent_world(scene: &Scene, handle: SceneHandle) -> Option<Mat4> {
    let link = scene.object_world().get::<Parent>(handle)?;
    world_matrix_of(scene, link.of)
}

/// Bake each direct child's world matrix into its local pose, then drop parent
/// links that name `dead`.
///
/// The child is still parented while the matrix is read, so the baked local
/// pose is the world pose.
pub(crate) fn detach_orphans(scene: &mut Scene, dead: SceneHandle) {
    let mut children = Vec::new();
    scene.objects.for_each::<Parent>(|handle, parent| {
        if parent.of == dead {
            children.push(handle);
        }
    });
    for child in children {
        let Some(matrix) = world_matrix_of(scene, child) else {
            continue;
        };
        if scene.objects.remove::<Parent>(child).is_err() {
            continue;
        }
        let _ = scene.set_local(child, LocalTransform::decompose(matrix));
    }
}

impl Scene {
    /// World position of a point stored in this object's local space.
    #[must_use]
    pub fn world_point(&self, handle: SceneHandle, local: Vec3) -> Vec3 {
        world_point(self, handle, local)
    }

    /// World yaw about +Y for one object.
    #[must_use]
    pub fn world_yaw(&self, handle: SceneHandle) -> f32 {
        world_yaw(self, handle)
    }

    /// World translation of the floor's position.
    #[must_use]
    pub fn floor_translation(&self) -> Vec3 {
        slot_pose(self, 0).0
    }

    /// World translation of wall `index`'s position.
    #[must_use]
    pub fn wall_translation(&self, index: usize) -> Vec3 {
        if index >= self.wall_len() {
            return Vec3::ZERO;
        }
        slot_pose(self, 1 + index).0
    }

    /// World matrix of one object. A missing handle is [`Mat4::IDENTITY`].
    #[must_use]
    pub fn world_matrix(&self, handle: SceneHandle) -> Mat4 {
        world_matrix_of(self, handle).unwrap_or(Mat4::IDENTITY)
    }

    /// World yaw of wall `index`.
    #[must_use]
    pub fn wall_yaw(&self, index: usize) -> f32 {
        if index >= self.wall_len() {
            return 0.0;
        }
        slot_pose(self, 1 + index).1
    }

    /// World position of `local` on wall `index`.
    #[must_use]
    pub fn wall_point(&self, index: usize, local: Vec3) -> Vec3 {
        let Some(anchor) = self.wall_at(index).map(|wall| wall.position) else {
            return local;
        };
        apply_pose(slot_matrix(self, 1 + index), anchor, local)
    }

    /// World translation of solid `index`'s position.
    #[must_use]
    pub fn solid_translation(&self, index: usize) -> Vec3 {
        if index >= self.solid_len() {
            return Vec3::ZERO;
        }
        slot_pose(self, solid_slot(self, index)).0
    }

    /// World yaw of solid `index`.
    #[must_use]
    pub fn solid_yaw(&self, index: usize) -> f32 {
        if index >= self.solid_len() {
            return 0.0;
        }
        slot_pose(self, solid_slot(self, index)).1
    }

    /// World position of `local` on solid `index`.
    #[must_use]
    pub fn solid_point(&self, index: usize, local: Vec3) -> Vec3 {
        let Some(anchor) = self.solid_at(index).map(|solid| solid.position) else {
            return local;
        };
        apply_pose(slot_matrix(self, solid_slot(self, index)), anchor, local)
    }

    /// World translation of light `index`'s position.
    #[must_use]
    pub fn light_translation(&self, index: usize) -> Vec3 {
        if index >= self.light_len() {
            return Vec3::ZERO;
        }
        slot_pose(self, light_slot(self, index)).0
    }

    /// World yaw of light `index`.
    #[must_use]
    pub fn light_yaw(&self, index: usize) -> f32 {
        if index >= self.light_len() {
            return 0.0;
        }
        slot_pose(self, light_slot(self, index)).1
    }
}

fn placed(scene: &Scene) -> usize {
    1 + scene.wall_len() + scene.solid_len() + scene.light_len()
}

fn local_translation(scene: &Scene, handle: SceneHandle) -> Option<Vec3> {
    if pose_slot(scene, handle).is_some() {
        Some(scene.local_transform(handle).translation)
    } else {
        None
    }
}

fn world_matrix_of(scene: &Scene, handle: SceneHandle) -> Option<Mat4> {
    if let Some(slot) = pose_slot(scene, handle) {
        return Some(slot_matrix(scene, slot));
    }
    scene.terrain_child_id(handle)?;
    Some(scene.local_transform(handle).matrix())
}

fn matrix_yaw(matrix: Mat4) -> f32 {
    yaw_about_y(LocalTransform::decompose(matrix).rotation)
}

fn apply_pose(matrix: Mat4, anchor: Vec3, local: Vec3) -> Vec3 {
    matrix.transform_point(local - anchor)
}

fn solid_slot(scene: &Scene, index: usize) -> usize {
    1 + scene.wall_len() + index
}

fn light_slot(scene: &Scene, index: usize) -> usize {
    1 + scene.wall_len() + scene.solid_len() + index
}

fn pose_slot(scene: &Scene, handle: SceneHandle) -> Option<usize> {
    if handle == scene.floor_handle() {
        return Some(0);
    }
    if let Some(index) = scene.wall_order.iter().position(|item| *item == handle) {
        return Some(1 + index);
    }
    let walls = scene.wall_len();
    if let Some(index) = scene.solid_order.iter().position(|item| *item == handle) {
        return Some(1 + walls + index);
    }
    let solids = scene.solid_len();
    if let Some(index) = scene.light_order.iter().position(|item| *item == handle) {
        return Some(1 + walls + solids + index);
    }
    None
}

fn slot_pose(scene: &Scene, slot: usize) -> (Vec3, f32) {
    let matrix = slot_matrix(scene, slot);
    (
        Vec3::new(matrix.cols[12], matrix.cols[13], matrix.cols[14]),
        matrix_yaw(matrix),
    )
}

fn slot_matrix(scene: &Scene, slot: usize) -> Mat4 {
    ensure_poses(scene);
    let scratch = read_poses(scene);
    scratch.world.get(slot).copied().unwrap_or(Mat4::IDENTITY)
}

fn read_poses(scene: &Scene) -> std::sync::RwLockReadGuard<'_, crate::types::PoseScratch> {
    scene.poses.read()
}

fn write_poses(scene: &Scene) -> std::sync::RwLockWriteGuard<'_, crate::types::PoseScratch> {
    scene.poses.write()
}

fn ensure_poses(scene: &Scene) {
    let clock = scene.objects.clock();
    let floor_x = scene.floor.position.x.to_bits();
    let floor_y = scene.floor.position.y.to_bits();
    let floor_z = scene.floor.position.z.to_bits();
    let count = placed(scene);
    {
        let scratch = read_poses(scene);
        if scratch.clock == clock
            && scratch.floor_x == floor_x
            && scratch.floor_y == floor_y
            && scratch.floor_z == floor_z
            && scratch.origin.len() == count
        {
            return;
        }
    }
    let mut locals = vec![Mat4::IDENTITY; count];
    let mut parents = vec![count; count];
    for slot in 0..count {
        let Some(handle) = slot_handle(scene, slot) else {
            continue;
        };
        locals[slot] = scene.local_transform(handle).matrix();
        if let Some(parent) = scene
            .object_world()
            .get::<Parent>(handle)
            .and_then(|link| pose_slot(scene, link.of))
            .filter(|parent| *parent != slot)
        {
            parents[slot] = parent;
        }
    }
    let worlds = world_matrices(&locals, &parents, Order::Serial);
    let mut scratch = write_poses(scene);
    scratch.origin.resize(count, Vec3::ZERO);
    scratch.yaw.resize(count, 0.0);
    scratch.world.resize(count, Mat4::IDENTITY);
    for slot in 0..count {
        let matrix = worlds.get(slot).copied().unwrap_or(Mat4::IDENTITY);
        scratch.origin[slot] = Vec3::new(matrix.cols[12], matrix.cols[13], matrix.cols[14]);
        scratch.yaw[slot] = matrix_yaw(matrix);
        scratch.world[slot] = matrix;
    }
    scratch.clock = clock;
    scratch.floor_x = floor_x;
    scratch.floor_y = floor_y;
    scratch.floor_z = floor_z;
}

fn slot_handle(scene: &Scene, slot: usize) -> Option<SceneHandle> {
    let walls = scene.wall_len();
    let solids = scene.solid_len();
    if slot == 0 {
        return Some(scene.floor_handle());
    }
    if slot <= walls {
        return scene.wall_handle(slot - 1);
    }
    if slot <= walls + solids {
        return scene.solid_handle(slot - 1 - walls);
    }
    scene.light_handle(slot - 1 - walls - solids)
}
