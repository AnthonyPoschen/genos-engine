//! Local translation, rotation, and scale.
//!
//! A root's world matrix is its local matrix. A child's world matrix is the
//! parent's world matrix times the child's local matrix. The local matrix is
//! translation, then rotation, then scale. The hierarchy runs one job stage
//! per depth: every node at one depth reads its parent and writes its own
//! slot, so a parallel stage matches the serial product.
//!
//! The picture, the CPU tracer, and the editor gizmos apply that world matrix
//! in full (rotation and per-axis scale). Shadows and GI still take only a
//! yaw about +Y from it; those shaders are unchanged.

use std::sync::Arc;

use genos_ecs::{push_f32, read_f32, Component, DecodeError, SceneHandle, StoreError, World};
use genos_jobs::{Class, Job, JobSettings, ManualClock, Order, Scheduler};
use genos_math::{Mat4, Quat, Vec3};

use crate::hierarchy::HierarchyError;
use crate::types::{Light, Scene, Solid, Wall};

/// Local pose of one placed object.
///
/// `rotation` is a unit quaternion. `scale` is three independent factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalTransform {
    /// Local translation, in metres.
    pub translation: Vec3,
    /// Local rotation. Stored at unit length.
    pub rotation: Quat,
    /// Local scale along the rotated axes.
    pub scale: Vec3,
}

impl LocalTransform {
    /// Translation at the origin, no turn, scale `(1, 1, 1)`.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::new(1.0, 1.0, 1.0),
        }
    }

    /// Finite translation, unit rotation, and finite scale.
    ///
    /// A zero or non-finite rotation becomes [`Quat::IDENTITY`]. A non-finite
    /// scale component becomes `1`.
    #[must_use]
    pub fn normalized(self) -> Self {
        Self {
            translation: finite_vec(self.translation),
            rotation: unit_rotation(self.rotation),
            scale: finite_scale(self.scale),
        }
    }

    /// `translation * rotation * scale`. Column vectors, `A * B` applies `B` first.
    #[must_use]
    pub fn matrix(self) -> Mat4 {
        let pose = self.normalized();
        Mat4::from_translation(pose.translation)
            * Mat4::from_quat(pose.rotation)
            * Mat4::from_scale(pose.scale)
    }

    /// Translation, rotation, and scale of an affine matrix.
    ///
    /// Shear does not survive: the rotation is the orthonormal axes of the
    /// columns, and the scale is those column lengths. A negative determinant
    /// flips the X scale.
    #[must_use]
    pub fn decompose(matrix: Mat4) -> Self {
        let translation = Vec3::new(matrix.cols[12], matrix.cols[13], matrix.cols[14]);
        let mut x_axis = Vec3::new(matrix.cols[0], matrix.cols[1], matrix.cols[2]);
        let mut y_axis = Vec3::new(matrix.cols[4], matrix.cols[5], matrix.cols[6]);
        let mut z_axis = Vec3::new(matrix.cols[8], matrix.cols[9], matrix.cols[10]);
        let mut scale_x = x_axis.length();
        let scale_y = y_axis.length();
        let scale_z = z_axis.length();
        if x_axis.dot(y_axis.cross(z_axis)) < 0.0 {
            scale_x = -scale_x;
        }
        x_axis = unit_axis(x_axis, scale_x, Vec3::X);
        y_axis = unit_axis(y_axis, scale_y, Vec3::Y);
        z_axis = unit_axis(z_axis, scale_z, Vec3::Z);
        Self {
            translation: finite_vec(translation),
            rotation: unit_rotation(quat_from_axes(x_axis, y_axis, z_axis)),
            scale: finite_scale(Vec3::new(scale_x, scale_y, scale_z)),
        }
    }
}

impl Component for LocalTransform {
    fn component_name() -> &'static str {
        "transform"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let pose = self.normalized();
        push_vec3(out, pose.translation);
        push_f32(out, pose.rotation.x);
        push_f32(out, pose.rotation.y);
        push_f32(out, pose.rotation.z);
        push_f32(out, pose.rotation.w);
        push_vec3(out, pose.scale);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let translation = read_vec3(&mut input)?;
        let rotation = Quat::new(
            read_f32(&mut input)?,
            read_f32(&mut input)?,
            read_f32(&mut input)?,
            read_f32(&mut input)?,
        );
        let scale = read_vec3(&mut input)?;
        if !input.is_empty() {
            return Err(DecodeError::Trailing);
        }
        Ok(Self {
            translation,
            rotation,
            scale,
        }
        .normalized())
    }
}

impl Scene {
    /// Local pose. Translation follows the geometry position. Rotation and
    /// scale come from the [`LocalTransform`] component. A missing component
    /// is identity rotation and unit scale.
    #[must_use]
    pub fn local_transform(&self, handle: SceneHandle) -> LocalTransform {
        let stored = self
            .objects
            .get::<LocalTransform>(handle)
            .copied()
            .unwrap_or_else(LocalTransform::identity);
        let translation = geometry_translation(self, handle).unwrap_or(stored.translation);
        LocalTransform {
            translation,
            rotation: stored.rotation,
            scale: stored.scale,
        }
    }

    /// Yaw about +Y of the local rotation, in radians.
    ///
    /// This is the boundary the analytic picture uses. A turn that is not
    /// about +Y contributes the yaw of its local +X axis.
    #[must_use]
    pub fn local_yaw(&self, handle: SceneHandle) -> f32 {
        yaw_about_y(self.local_transform(handle).rotation)
    }

    /// Write the local rotation. It is stored at unit length.
    ///
    /// # Errors
    ///
    /// [`HierarchyError::Stale`] when `handle` is not live.
    pub fn set_rotation(
        &mut self,
        handle: SceneHandle,
        rotation: Quat,
    ) -> Result<(), HierarchyError> {
        self.write_local(handle, |local| LocalTransform { rotation, ..local })
    }

    /// Write the local scale.
    ///
    /// # Errors
    ///
    /// [`HierarchyError::Stale`] when `handle` is not live.
    pub fn set_scale(&mut self, handle: SceneHandle, scale: Vec3) -> Result<(), HierarchyError> {
        self.write_local(handle, |local| LocalTransform { scale, ..local })
    }

    /// Replace the local pose.
    ///
    /// # Errors
    ///
    /// [`HierarchyError::Stale`] when `handle` is not live.
    pub fn set_local(
        &mut self,
        handle: SceneHandle,
        pose: LocalTransform,
    ) -> Result<(), HierarchyError> {
        self.write_local(handle, |_| pose)
    }

    fn write_local(
        &mut self,
        handle: SceneHandle,
        edit: impl FnOnce(LocalTransform) -> LocalTransform,
    ) -> Result<(), HierarchyError> {
        if !self.objects.alive(handle) {
            return Err(HierarchyError::Stale);
        }
        let next = edit(self.local_transform(handle)).normalized();
        let stored = self.objects.get::<LocalTransform>(handle).copied();
        if stored.is_none_or(|pose| !same_pose(pose, next)) {
            self.objects.insert(handle, next).map_err(store_error)?;
            if self.terrain_child_id(handle).is_some() {
                let mut model = self.objects.get_mut::<crate::Model>(handle).map_err(store_error)?;
                let t = next.translation;
                let r = next.rotation;
                let s = next.scale;
                model.translation = [t.x, t.y, t.z];
                model.rotation = [r.x, r.y, r.z, r.w];
                model.scale = [s.x, s.y, s.z];
            }
        }
        write_geometry_translation(self, handle, next.translation);
        Ok(())
    }
}

/// World matrix of each local matrix.
///
/// `parents[i] == parents.len()` means `i` is a root. A parent index past the
/// list is a root. One [`Scheduler`] stage runs per depth. `order` selects
/// serial or parallel; both multiply the same pairs.
#[must_use]
pub fn world_matrices(locals: &[Mat4], parents: &[usize], order: Order) -> Vec<Mat4> {
    let count = locals.len().min(parents.len());
    let sentinel = count;
    let depth = depths(&parents[..count], sentinel);
    let mut world = vec![Mat4::IDENTITY; count];
    let max_depth = depth.iter().copied().fold(0, u32::max);
    for level in 0..=max_depth {
        let nodes = depth
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, node_depth)| (node_depth == level).then_some(index))
            .collect::<Vec<_>>();
        if nodes.is_empty() {
            continue;
        }
        let computed = stage_product(&nodes, &parents[..count], sentinel, &world, locals, order);
        for (node, matrix) in nodes.into_iter().zip(computed) {
            if let Some(slot) = world.get_mut(node) {
                *slot = matrix;
            }
        }
    }
    world
}

/// Yaw about +Y, in radians, of a unit quaternion.
///
/// Yaw `0` leaves +X on +X. Positive yaw turns +X toward -Z.
#[must_use]
pub fn yaw_about_y(rotation: Quat) -> f32 {
    let x_axis = rotation.rotate(Vec3::X);
    let flat = x_axis.x * x_axis.x + x_axis.z * x_axis.z;
    if flat <= 1.0e-12 {
        let z_axis = rotation.rotate(Vec3::Z);
        return z_axis.x.atan2(z_axis.z);
    }
    (-x_axis.z).atan2(x_axis.x)
}

pub(crate) fn attach_transform(world: &mut World, handle: SceneHandle, translation: Vec3) {
    let pose = LocalTransform {
        translation,
        ..LocalTransform::identity()
    };
    let _ = world.insert(handle, pose.normalized());
}

fn stage_product(
    nodes: &[usize],
    parents: &[usize],
    sentinel: usize,
    world: &[Mat4],
    locals: &[Mat4],
    order: Order,
) -> Vec<Mat4> {
    let fallback = nodes
        .iter()
        .copied()
        .map(|slot| product(slot, parents, sentinel, world, locals))
        .collect::<Vec<_>>();
    let Ok(jobs) = jobs_for(nodes, parents, sentinel, world, locals) else {
        return fallback;
    };
    let scheduler = match order {
        Order::Serial => Scheduler::serial(),
        Order::Parallel => Scheduler::new(
            JobSettings {
                workers: 2,
                order: Order::Parallel,
                frame_budget_ms: 6.0,
                slack: false,
            },
            Arc::new(ManualClock::new(0.0)),
        ),
    };
    let Ok(report) = scheduler.run(jobs) else {
        return fallback;
    };
    let Some(stage) = report.stages.first() else {
        return fallback;
    };
    let mut out = Vec::new();
    for index in 0..nodes.len() {
        let Some(matrix) = stage.slots.get(index).and_then(Clone::clone) else {
            return fallback;
        };
        out.push(matrix);
    }
    out
}

fn jobs_for(
    nodes: &[usize],
    parents: &[usize],
    sentinel: usize,
    world: &[Mat4],
    locals: &[Mat4],
) -> Result<Vec<Job<Mat4>>, ()> {
    let mut jobs = Vec::new();
    for (index, slot) in nodes.iter().copied().enumerate() {
        let index = u32::try_from(index).map_err(|_| ())?;
        let local = locals.get(slot).copied().ok_or(())?;
        let parent_world = parents
            .get(slot)
            .copied()
            .filter(|parent| *parent != sentinel && *parent != slot)
            .and_then(|parent| world.get(parent).copied());
        jobs.push(Job {
            stage: 0,
            index,
            class: Class::Must,
            label: "hierarchy",
            access: Vec::new(),
            work: Box::new(move || match parent_world {
                Some(parent) => parent * local,
                None => local,
            }),
        });
    }
    Ok(jobs)
}

fn product(
    slot: usize,
    parents: &[usize],
    sentinel: usize,
    world: &[Mat4],
    locals: &[Mat4],
) -> Mat4 {
    let local = locals.get(slot).copied().unwrap_or(Mat4::IDENTITY);
    match parents.get(slot).copied() {
        Some(parent) if parent != sentinel && parent != slot => {
            world.get(parent).copied().unwrap_or(Mat4::IDENTITY) * local
        }
        _ => local,
    }
}

fn depths(parents: &[usize], sentinel: usize) -> Vec<u32> {
    let mut depth = vec![0_u32; parents.len()];
    let mut resolved = vec![false; parents.len()];
    for _ in 0..parents.len() {
        let mut progress = false;
        for index in 0..parents.len() {
            if resolved.get(index).copied().unwrap_or(true) {
                continue;
            }
            let parent = parents.get(index).copied().unwrap_or(sentinel);
            if parent == sentinel || parent == index || parent >= parents.len() {
                if let Some(slot) = depth.get_mut(index) {
                    *slot = 0;
                }
                if let Some(flag) = resolved.get_mut(index) {
                    *flag = true;
                }
                progress = true;
            } else if resolved.get(parent).copied().unwrap_or(false) {
                let next = depth.get(parent).copied().unwrap_or(0).saturating_add(1);
                if let Some(slot) = depth.get_mut(index) {
                    *slot = next;
                }
                if let Some(flag) = resolved.get_mut(index) {
                    *flag = true;
                }
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    depth
}

fn geometry_translation(scene: &Scene, handle: SceneHandle) -> Option<Vec3> {
    if handle == scene.floor_handle() {
        return Some(scene.floor.position);
    }
    if let Some(index) = scene.wall_order.iter().position(|item| *item == handle) {
        return scene.wall_at(index).map(|wall| wall.position);
    }
    if let Some(index) = scene.solid_order.iter().position(|item| *item == handle) {
        return scene.solid_at(index).map(|solid| solid.position);
    }
    if let Some(index) = scene.light_order.iter().position(|item| *item == handle) {
        return scene.light_at(index).map(|light| light.position);
    }
    None
}

fn write_geometry_translation(scene: &mut Scene, handle: SceneHandle, translation: Vec3) {
    if handle == scene.floor_handle() {
        if !same_vec(scene.floor.position, translation) {
            scene.floor.position = translation;
            scene.sync_floor();
        }
        return;
    }
    let _wrote = write_row::<Wall>(scene, handle, translation)
        || write_row::<Solid>(scene, handle, translation)
        || write_row::<Light>(scene, handle, translation);
}

fn write_row<T>(scene: &mut Scene, handle: SceneHandle, translation: Vec3) -> bool
where
    T: Component + crate::objects::Positioned,
{
    match scene.objects.get_mut::<T>(handle) {
        Ok(mut value) => {
            if same_vec(value.position(), translation) {
                return true;
            }
            value.set_position(translation);
            true
        }
        Err(StoreError::Missing) => false,
        Err(_) => true,
    }
}

fn store_error(error: StoreError) -> HierarchyError {
    match error {
        StoreError::Stale
        | StoreError::Missing
        | StoreError::Full
        | StoreError::Unknown
        | StoreError::Decode
        | StoreError::Cycle
        | StoreError::Edge => HierarchyError::Stale,
    }
}

fn same_pose(left: LocalTransform, right: LocalTransform) -> bool {
    same_vec(left.translation, right.translation)
        && left.rotation.x.to_bits() == right.rotation.x.to_bits()
        && left.rotation.y.to_bits() == right.rotation.y.to_bits()
        && left.rotation.z.to_bits() == right.rotation.z.to_bits()
        && left.rotation.w.to_bits() == right.rotation.w.to_bits()
        && same_vec(left.scale, right.scale)
}

fn same_vec(left: Vec3, right: Vec3) -> bool {
    left.x.to_bits() == right.x.to_bits()
        && left.y.to_bits() == right.y.to_bits()
        && left.z.to_bits() == right.z.to_bits()
}

fn finite_vec(value: Vec3) -> Vec3 {
    Vec3::new(
        finite_or(value.x, 0.0),
        finite_or(value.y, 0.0),
        finite_or(value.z, 0.0),
    )
}

fn finite_scale(value: Vec3) -> Vec3 {
    Vec3::new(
        finite_or(value.x, 1.0),
        finite_or(value.y, 1.0),
        finite_or(value.z, 1.0),
    )
}

fn finite_or(value: f32, replacement: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        replacement
    }
}

fn unit_rotation(rotation: Quat) -> Quat {
    let length_sq = rotation.dot(rotation);
    if !length_sq.is_finite() || length_sq <= f32::MIN_POSITIVE {
        return Quat::IDENTITY;
    }
    // A quaternion that is already unit stays bit-for-bit, so a repeat write emits no delta.
    if (length_sq - 1.0).abs() <= 1.0e-6 {
        return rotation;
    }
    let unit = rotation.normalize();
    if unit.dot(unit).is_finite() {
        unit
    } else {
        Quat::IDENTITY
    }
}

fn unit_axis(column: Vec3, scale: f32, fallback: Vec3) -> Vec3 {
    if !scale.is_finite() || scale.abs() <= 1.0e-8 {
        fallback
    } else {
        column / scale
    }
}

fn quat_from_axes(x_axis: Vec3, y_axis: Vec3, z_axis: Vec3) -> Quat {
    let (m00, m10, m20) = (x_axis.x, x_axis.y, x_axis.z);
    let (m01, m11, m21) = (y_axis.x, y_axis.y, y_axis.z);
    let (m02, m12, m22) = (z_axis.x, z_axis.y, z_axis.z);
    let trace = m00 + m11 + m22;
    if trace > 0.0 {
        let scale = (trace + 1.0).sqrt() * 2.0;
        return Quat::new(
            (m21 - m12) / scale,
            (m02 - m20) / scale,
            (m10 - m01) / scale,
            0.25 * scale,
        );
    }
    if m00 > m11 && m00 > m22 {
        let scale = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        return Quat::new(
            0.25 * scale,
            (m01 + m10) / scale,
            (m02 + m20) / scale,
            (m21 - m12) / scale,
        );
    }
    if m11 > m22 {
        let scale = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        return Quat::new(
            (m01 + m10) / scale,
            0.25 * scale,
            (m12 + m21) / scale,
            (m02 - m20) / scale,
        );
    }
    let scale = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
    Quat::new(
        (m02 + m20) / scale,
        (m12 + m21) / scale,
        0.25 * scale,
        (m10 - m01) / scale,
    )
}

fn push_vec3(out: &mut Vec<u8>, value: Vec3) {
    push_f32(out, value.x);
    push_f32(out, value.y);
    push_f32(out, value.z);
}

fn read_vec3(input: &mut &[u8]) -> Result<Vec3, DecodeError> {
    Ok(Vec3::new(
        read_f32(input)?,
        read_f32(input)?,
        read_f32(input)?,
    ))
}
