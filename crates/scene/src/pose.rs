//! Skeleton, local pose, clip sample, layers, and the joint palette.
//!
//! A [`JointIndex`] is the slot in one skeleton. [`Skeleton::try_from_joints`]
//! accepts that skeleton only when every parent is an earlier slot, which is
//! the cook order. Sampling, blending, and the palette write into buffers
//! [`PoseBuffers::bind`] allocated. A tick does not allocate.
//!
//! The sample reads [`genos_load::sample_clip`]: linear translation and scale,
//! short-arc slerp for rotation, and `step` held until the next key. The
//! palette entry is the upper three rows of `model * inverse_bind`. `model`
//! is `parent * ancestor * T * R * S`. That is the glTF 2.0 joint matrix
//! with the skinned node at the origin. The rows are what a later skin pass
//! will upload. This stage does not build that pass.
//!
//! Locals are one transform per joint (array of structures). ozz-animation
//! samples a structure of arrays. The values and the parent walk match. The
//! storage does not.

use genos_load::{sample_clip, Clip, Skin};
use genos_math::{Mat4, Quat, Vec3};

use crate::JOINT_BYTES;

/// Slot in one [`Skeleton`]. Weights and channels store this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JointIndex(u16);

impl JointIndex {
    /// A slot number. The skeleton still checks that a parent is earlier.
    #[must_use]
    pub const fn new(index: u16) -> Self {
        Self(index)
    }

    /// The stored slot.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    #[must_use]
    pub fn as_usize(self) -> usize {
        usize::from(self.0)
    }
}

/// Local translation, rotation, and scale. Rotation is x, y, z, w.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl JointTransform {
    /// Origin, no turn, scale 1.
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(1.0, 1.0, 1.0),
    };

    #[must_use]
    pub fn from_parts(translation: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> Self {
        Self {
            translation: Vec3::new(translation[0], translation[1], translation[2]),
            rotation: Quat::new(rotation[0], rotation[1], rotation[2], rotation[3]),
            scale: Vec3::new(scale[0], scale[1], scale[2]),
        }
    }

    #[must_use]
    fn from_packed(value: [f32; 10]) -> Self {
        Self::from_parts(
            [value[0], value[1], value[2]],
            [value[3], value[4], value[5], value[6]],
            [value[7], value[8], value[9]],
        )
    }
}

/// One joint in parent-before-child order.
#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonJoint {
    pub name: String,
    /// An earlier slot, or none for a root.
    pub parent: Option<JointIndex>,
    pub inverse_bind: Mat4,
    pub rest: JointTransform,
    /// Non-joint nodes between the parent joint and this joint. Identity when
    /// the parent node is the parent joint.
    pub ancestor: Mat4,
}

/// Why [`Skeleton::try_from_joints`] refused a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkeletonError {
    /// More joints than a [`JointIndex`] can name.
    TooManyJoints,
    /// A glTF parent was not a joint slot.
    ParentOutOfRange { joint: u16, parent: i32 },
    /// The parent slot is this joint or a later one.
    ParentNotBeforeChild { joint: u16, parent: u16 },
}

impl std::fmt::Display for SkeletonError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyJoints => formatter.write_str("too many joints"),
            Self::ParentOutOfRange { joint, parent } => {
                write!(formatter, "joint {joint} parent {parent} is out of range")
            }
            Self::ParentNotBeforeChild { joint, parent } => {
                write!(
                    formatter,
                    "joint {joint} parent {parent} is not before the child"
                )
            }
        }
    }
}

impl std::error::Error for SkeletonError {}

/// Joints, rest channels, and the bind matrices. Built once.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    joints: Vec<SkeletonJoint>,
    rest_t: Vec<[f32; 3]>,
    rest_r: Vec<[f32; 4]>,
    rest_s: Vec<[f32; 3]>,
}

impl Skeleton {
    /// Keep `joints` when each parent is an earlier slot.
    ///
    /// # Errors
    ///
    /// [`SkeletonError::TooManyJoints`] or [`SkeletonError::ParentNotBeforeChild`].
    /// The list is not reordered: a weight's joint index would change if it were.
    pub fn try_from_joints(joints: Vec<SkeletonJoint>) -> Result<Self, SkeletonError> {
        if u16::try_from(joints.len()).is_err() {
            return Err(SkeletonError::TooManyJoints);
        }
        for (index, joint) in joints.iter().enumerate() {
            let Some(id) = u16::try_from(index).ok() else {
                return Err(SkeletonError::TooManyJoints);
            };
            if let Some(parent) = joint.parent {
                if parent.get() >= id {
                    return Err(SkeletonError::ParentNotBeforeChild {
                        joint: id,
                        parent: parent.get(),
                    });
                }
            }
        }
        let mut rest_t = Vec::with_capacity(joints.len());
        let mut rest_r = Vec::with_capacity(joints.len());
        let mut rest_s = Vec::with_capacity(joints.len());
        for joint in &joints {
            rest_t.push([
                joint.rest.translation.x,
                joint.rest.translation.y,
                joint.rest.translation.z,
            ]);
            rest_r.push([
                joint.rest.rotation.x,
                joint.rest.rotation.y,
                joint.rest.rotation.z,
                joint.rest.rotation.w,
            ]);
            rest_s.push([joint.rest.scale.x, joint.rest.scale.y, joint.rest.scale.z]);
        }
        Ok(Self {
            joints,
            rest_t,
            rest_r,
            rest_s,
        })
    }

    /// The cook and the glTF loader already store parent before child.
    ///
    /// # Errors
    ///
    /// The same cases as [`Self::try_from_joints`], plus a parent index that
    /// does not fit in a joint slot.
    pub fn from_skin(skin: &Skin) -> Result<Self, SkeletonError> {
        let mut joints = Vec::with_capacity(skin.joints.len());
        for (index, joint) in skin.joints.iter().enumerate() {
            let id = u16::try_from(index).map_err(|_| SkeletonError::TooManyJoints)?;
            joints.push(SkeletonJoint {
                name: joint.name.clone(),
                parent: parent_index(joint.parent, id)?,
                inverse_bind: Mat4::from_cols(joint.inverse_bind),
                rest: JointTransform::from_parts(joint.translation, joint.rotation, joint.scale),
                ancestor: Mat4::from_cols(joint.ancestor),
            });
        }
        Self::try_from_joints(joints)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.joints.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.joints.is_empty()
    }

    #[must_use]
    pub fn joints(&self) -> &[SkeletonJoint] {
        &self.joints
    }

    #[must_use]
    pub fn get(&self, index: JointIndex) -> Option<&SkeletonJoint> {
        self.joints.get(index.as_usize())
    }
}

fn parent_index(parent: i32, joint: u16) -> Result<Option<JointIndex>, SkeletonError> {
    if parent < 0 {
        return Ok(None);
    }
    let Ok(slot) = u16::try_from(parent) else {
        return Err(SkeletonError::ParentOutOfRange { joint, parent });
    };
    if slot >= joint {
        return Err(SkeletonError::ParentNotBeforeChild {
            joint,
            parent: slot,
        });
    }
    Ok(Some(JointIndex::new(slot)))
}

/// Twelve floats, three rows of four. Row `r` starts at `r * 4`.
///
/// A mesh point `(x, y, z)` uses `w = 1`. The row dots with `(x, y, z, 1)`.
/// Forty-eight bytes, the same width as [`JOINT_BYTES`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinMatrix {
    pub rows: [f32; 12],
}

impl SkinMatrix {
    /// Mesh-space point through this joint matrix.
    #[must_use]
    pub fn transform_point(self, point: Vec3) -> Vec3 {
        let p = [point.x, point.y, point.z, 1.0];
        let row = |base: usize| -> f32 {
            self.rows[base] * p[0]
                + self.rows[base + 1] * p[1]
                + self.rows[base + 2] * p[2]
                + self.rows[base + 3] * p[3]
        };
        Vec3::new(row(0), row(4), row(8))
    }
}

/// How a layer combines with the pose under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerMode {
    /// Lerp translation and scale. Short-arc slerp the rotation.
    Override,
    /// Add translation, multiply the rotation in local space, multiply scale.
    Additive,
}

/// One layer. An empty `mask` weights every joint by `weight`.
#[derive(Clone, Copy, Debug)]
pub struct LayerSample<'a> {
    pub mode: LayerMode,
    pub weight: f32,
    pub mask: &'a [f32],
    pub pose: &'a [JointTransform],
}

/// Scratch for one skeleton. [`Self::bind`] is the only allocation.
#[derive(Clone, Debug)]
pub struct PoseBuffers {
    trs: Vec<[f32; 10]>,
    pose: Vec<JointTransform>,
    layer: Vec<JointTransform>,
    models: Vec<Mat4>,
    palette: Vec<SkinMatrix>,
}

impl PoseBuffers {
    /// `joints` slots. The lengths stay at this size.
    #[must_use]
    pub fn bind(joints: usize) -> Self {
        Self {
            trs: vec![[0.0; 10]; joints],
            pose: vec![JointTransform::IDENTITY; joints],
            layer: vec![JointTransform::IDENTITY; joints],
            models: vec![Mat4::IDENTITY; joints],
            palette: vec![SkinMatrix { rows: [0.0; 12] }; joints],
        }
    }

    #[must_use]
    pub fn pose(&self) -> &[JointTransform] {
        &self.pose
    }

    #[must_use]
    pub fn layer_pose(&self) -> &[JointTransform] {
        &self.layer
    }

    #[must_use]
    pub fn palette(&self) -> &[SkinMatrix] {
        &self.palette
    }

    #[must_use]
    pub fn models(&self) -> &[Mat4] {
        &self.models
    }

    /// Slot count, and the reserved length. Sampling does not grow either.
    #[must_use]
    pub fn slots(&self) -> usize {
        self.pose.len()
    }

    #[must_use]
    pub fn reserved(&self) -> usize {
        self.pose.capacity()
    }

    /// Write the rest locals.
    #[must_use]
    pub fn write_rest(&mut self, skeleton: &Skeleton) -> bool {
        write_rest(skeleton, &mut self.pose)
    }

    /// Sample `clip` at `time` into the pose. A joint with no channel keeps rest.
    #[must_use]
    pub fn sample(&mut self, skeleton: &Skeleton, clip: &Clip, time: f32) -> bool {
        sample_pose(skeleton, clip, time, &mut self.trs, &mut self.pose)
    }

    /// Sample `clip` into the layer slot. The pose stays.
    #[must_use]
    pub fn sample_layer(&mut self, skeleton: &Skeleton, clip: &Clip, time: f32) -> bool {
        sample_pose(skeleton, clip, time, &mut self.trs, &mut self.layer)
    }

    /// Override the pose with the sampled layer.
    #[must_use]
    pub fn apply_sampled_layer(&mut self, mode: LayerMode, weight: f32, mask: &[f32]) -> bool {
        let layer = LayerSample {
            mode,
            weight,
            mask,
            pose: &self.layer,
        };
        apply_layers(&mut self.pose, &[layer])
    }

    /// Fill model matrices and the palette from the current pose.
    #[must_use]
    pub fn write_palette(&mut self, skeleton: &Skeleton) -> bool {
        write_palette(skeleton, &self.pose, &mut self.models, &mut self.palette)
    }
}

/// Copy the rest locals. Returns false when the lengths differ, and writes nothing.
#[must_use]
pub fn write_rest(skeleton: &Skeleton, pose: &mut [JointTransform]) -> bool {
    if pose.len() != skeleton.len() {
        return false;
    }
    for (slot, joint) in pose.iter_mut().zip(skeleton.joints()) {
        *slot = joint.rest;
    }
    true
}

/// Sample into `pose` through the preallocated `trs` scratch.
///
/// Returns false when a length differs or `time` is not finite. A refusal
/// leaves both buffers as they were.
#[must_use]
pub fn sample_pose(
    skeleton: &Skeleton,
    clip: &Clip,
    time: f32,
    trs: &mut [[f32; 10]],
    pose: &mut [JointTransform],
) -> bool {
    if !time.is_finite() || trs.len() != skeleton.len() || pose.len() != skeleton.len() {
        return false;
    }
    sample_clip(
        clip,
        &skeleton.rest_t,
        &skeleton.rest_r,
        &skeleton.rest_s,
        time,
        trs,
    );
    for (slot, packed) in pose.iter_mut().zip(trs.iter().copied()) {
        *slot = JointTransform::from_packed(packed);
    }
    true
}

/// Override blend. Weight 0 copies `from`. Weight 1 copies `to`. Both are bit-exact.
///
/// A non-finite weight or mask entry contributes 0. An empty mask is 1 on every
/// joint. A non-empty mask must match the pose length.
///
/// Returns false when lengths differ. `dest` is left unchanged in that case
/// only when `dest` is not aliased with `from` or `to`. Callers pass distinct slices.
#[must_use]
pub fn blend_override(
    from: &[JointTransform],
    to: &[JointTransform],
    weight: f32,
    mask: &[f32],
    dest: &mut [JointTransform],
) -> bool {
    if from.len() != dest.len() || to.len() != dest.len() || mask_refused(mask, dest.len()) {
        return false;
    }
    for (index, slot) in dest.iter_mut().enumerate() {
        let blended = mix_override(from[index], to[index], joint_weight(weight, mask, index));
        *slot = blended;
    }
    true
}

/// Additive blend. Weight 0 copies `base`. Weight 1 adds the delta.
///
/// Translation adds. Rotation is `base * delta` in local space (apply `delta`
/// first). Scale multiplies. The weight 0 copy is bit-exact.
#[must_use]
pub fn blend_additive(
    base: &[JointTransform],
    delta: &[JointTransform],
    weight: f32,
    mask: &[f32],
    dest: &mut [JointTransform],
) -> bool {
    if base.len() != dest.len() || delta.len() != dest.len() || mask_refused(mask, dest.len()) {
        return false;
    }
    for (index, slot) in dest.iter_mut().enumerate() {
        *slot = mix_additive(base[index], delta[index], joint_weight(weight, mask, index));
    }
    true
}

/// Apply `layers` in order onto `pose`.
///
/// Every layer is checked before the first write. A bad length leaves `pose`.
#[must_use]
pub fn apply_layers(pose: &mut [JointTransform], layers: &[LayerSample<'_>]) -> bool {
    for layer in layers {
        if layer.pose.len() != pose.len() || mask_refused(layer.mask, pose.len()) {
            return false;
        }
    }
    for layer in layers {
        for (index, slot) in pose.iter_mut().enumerate() {
            let Some(other) = layer.pose.get(index).copied() else {
                return false;
            };
            let weight = joint_weight(layer.weight, layer.mask, index);
            *slot = match layer.mode {
                LayerMode::Override => mix_override(*slot, other, weight),
                LayerMode::Additive => mix_additive(*slot, other, weight),
            };
        }
    }
    true
}

/// `model * inverse_bind` for each joint, packed into `palette`.
///
/// `models` receives the model matrix. Parents are earlier slots, so one
/// forward pass is enough. Returns false when a length differs.
#[must_use]
pub fn write_palette(
    skeleton: &Skeleton,
    pose: &[JointTransform],
    models: &mut [Mat4],
    palette: &mut [SkinMatrix],
) -> bool {
    if pose.len() != skeleton.len()
        || models.len() != skeleton.len()
        || palette.len() != skeleton.len()
    {
        return false;
    }
    for (index, joint) in skeleton.joints().iter().enumerate() {
        let placed = joint.ancestor * local_matrix(pose[index]);
        let model = match joint.parent {
            Some(parent) => match models.get(parent.as_usize()).copied() {
                Some(parent_model) => parent_model * placed,
                None => return false,
            },
            None => placed,
        };
        models[index] = model;
        palette[index] = pack_skin(model * joint.inverse_bind);
    }
    true
}

fn mask_refused(mask: &[f32], joints: usize) -> bool {
    !mask.is_empty() && mask.len() != joints
}

fn joint_weight(weight: f32, mask: &[f32], index: usize) -> f32 {
    if !weight.is_finite() {
        return 0.0;
    }
    let mask_weight = if mask.is_empty() {
        1.0
    } else {
        mask.get(index).copied().unwrap_or(0.0)
    };
    if !mask_weight.is_finite() {
        return 0.0;
    }
    (weight * mask_weight).clamp(0.0, 1.0)
}

fn mix_override(from: JointTransform, to: JointTransform, weight: f32) -> JointTransform {
    if weight <= 0.0 {
        return from;
    }
    if weight >= 1.0 {
        return to;
    }
    JointTransform {
        translation: lerp_vec(from.translation, to.translation, weight),
        rotation: from.rotation.slerp(to.rotation, weight),
        scale: lerp_vec(from.scale, to.scale, weight),
    }
}

fn mix_additive(base: JointTransform, delta: JointTransform, weight: f32) -> JointTransform {
    if weight <= 0.0 {
        return base;
    }
    let rotation = if weight >= 1.0 {
        delta.rotation
    } else {
        Quat::IDENTITY.slerp(delta.rotation, weight)
    };
    let scale = if weight >= 1.0 {
        delta.scale
    } else {
        lerp_vec(JointTransform::IDENTITY.scale, delta.scale, weight)
    };
    JointTransform {
        translation: base.translation + delta.translation * weight,
        rotation: mul_quat(base.rotation, rotation),
        scale: Vec3::new(
            base.scale.x * scale.x,
            base.scale.y * scale.y,
            base.scale.z * scale.z,
        ),
    }
}

fn lerp_vec(from: Vec3, to: Vec3, weight: f32) -> Vec3 {
    from + (to - from) * weight
}

fn mul_quat(left: Quat, right: Quat) -> Quat {
    Quat::new(
        left.w * right.x + left.x * right.w + left.y * right.z - left.z * right.y,
        left.w * right.y - left.x * right.z + left.y * right.w + left.z * right.x,
        left.w * right.z + left.x * right.y - left.y * right.x + left.z * right.w,
        left.w * right.w - left.x * right.x - left.y * right.y - left.z * right.z,
    )
}

fn local_matrix(local: JointTransform) -> Mat4 {
    Mat4::from_translation(local.translation)
        * Mat4::from_quat(unit_or_identity(local.rotation))
        * Mat4::from_scale(local.scale)
}

fn unit_or_identity(rotation: Quat) -> Quat {
    let length = rotation.length();
    if length > 0.0 {
        rotation * (1.0 / length)
    } else {
        Quat::IDENTITY
    }
}

fn pack_skin(matrix: Mat4) -> SkinMatrix {
    let m = matrix.cols;
    SkinMatrix {
        rows: [
            m[0], m[4], m[8], m[12], m[1], m[5], m[9], m[13], m[2], m[6], m[10], m[14],
        ],
    }
}

/// Analytic two-joint probe for `genos-animation --pose`.
///
/// Rest palette identity, the child joint at half of a quarter-turn about Z,
/// and a parent that is not before its child.
#[must_use]
pub fn pose_probe_text() -> String {
    use crate::limits::Limits;
    use genos_math::joint_limit::{JointAxes, JointLimit, LimitShape};
    let skeleton = quarter_turn_skeleton();
    let mut buffers = PoseBuffers::bind(skeleton.len());
    let reserved = buffers.reserved();
    let rest_ok = buffers.write_rest(&skeleton) && buffers.write_palette(&skeleton);
    let rest_identity = i32::from(rest_ok && palette_is_identity(buffers.palette()));
    let sampled = buffers.sample(&skeleton, &quarter_turn_clip(), 0.5);
    let posed = sampled && buffers.write_palette(&skeleton);
    let child = if posed {
        buffers
            .palette()
            .get(1)
            .map(|matrix| matrix.transform_point(Vec3::new(0.0, 1.0, 0.0)))
    } else {
        None
    };
    let (child_x, child_y) = child.map_or((0.0, 0.0), |point| (point.x, point.y));
    let rejected = match bad_parent_order() {
        Err(SkeletonError::ParentNotBeforeChild { .. }) => 1,
        Ok(_) | Err(_) => 0,
    };
    // The sample turns the root 45 degrees about Z. Reject it at a
    // 30-degree side stop, then check the same candidate after projection.
    let stop = JointLimit {
        shape: LimitShape::Box,
        roll: 0.0,
        flex: [0.0; 2],
        side: [-30.0, 30.0],
        twist: [0.0; 2],
    };
    let limits = Limits::bind(
        &["root".to_owned(), "child".to_owned()],
        |name| (name == "root").then_some((stop, JointAxes::of(Vec3::Y))),
        &[],
    );
    let violation = limits.validate_pose(&skeleton, buffers.pose()).err();
    let reason = violation.map_or_else(String::new, |err| err.to_string());
    let mut candidate = buffers.pose().to_vec();
    limits.clamp(&skeleton, &mut candidate);
    let accepted = i32::from(limits.validate_pose(&skeleton, &candidate).is_ok());
    let grew = i32::from(buffers.reserved() != reserved);
    format!(
        "joints={}\nslots={}\nreserved={reserved}\ngrew={grew}\nrest_identity={rest_identity}\nhalf_child_x={child_x}\nhalf_child_y={child_y}\nrejected_parent_after_child={rejected}\npalette_bytes={}\npose_rejection={reason}\nclamped_pose_valid={accepted}\n",
        skeleton.len(),
        buffers.slots(),
        JOINT_BYTES,
    )
}

fn palette_is_identity(palette: &[SkinMatrix]) -> bool {
    let identity = pack_skin(Mat4::IDENTITY);
    palette.iter().all(|matrix| {
        matrix
            .rows
            .iter()
            .zip(identity.rows)
            .all(|(got, expect)| got.to_bits() == expect.to_bits())
    })
}

fn quarter_turn_skeleton() -> Skeleton {
    let child = SkeletonJoint {
        name: "child".into(),
        parent: Some(JointIndex::new(0)),
        inverse_bind: Mat4::from_translation(Vec3::new(0.0, -1.0, 0.0)),
        rest: JointTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            ..JointTransform::IDENTITY
        },
        ancestor: Mat4::IDENTITY,
    };
    let root = SkeletonJoint {
        name: "root".into(),
        parent: None,
        inverse_bind: Mat4::IDENTITY,
        rest: JointTransform::IDENTITY,
        ancestor: Mat4::IDENTITY,
    };
    Skeleton::try_from_joints(vec![root, child]).unwrap_or_else(|_| Skeleton {
        joints: Vec::new(),
        rest_t: Vec::new(),
        rest_r: Vec::new(),
        rest_s: Vec::new(),
    })
}

fn quarter_turn_clip() -> Clip {
    use genos_load::{Channel, ChannelPath, Interpolation};
    let turn = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
    Clip {
        name: "turn".into(),
        duration: 1.0,
        skin: 0,
        animation: 0,
        channels: vec![Channel {
            joint: 0,
            path: ChannelPath::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 1.0, turn.x, turn.y, turn.z, turn.w],
        }],
    }
}

fn bad_parent_order() -> Result<Skeleton, SkeletonError> {
    Skeleton::try_from_joints(vec![
        SkeletonJoint {
            name: "child".into(),
            parent: Some(JointIndex::new(1)),
            inverse_bind: Mat4::IDENTITY,
            rest: JointTransform::IDENTITY,
            ancestor: Mat4::IDENTITY,
        },
        SkeletonJoint {
            name: "root".into(),
            parent: None,
            inverse_bind: Mat4::IDENTITY,
            rest: JointTransform::IDENTITY,
            ancestor: Mat4::IDENTITY,
        },
    ])
}
