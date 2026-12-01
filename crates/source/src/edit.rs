//! Edits an agent sends. Each one is the operation behind a future MCP command.
//! The running editor still forwards mesh-workbench commands (ADR 0042). These
//! edits are the source-asset operations that command will write once a scene
//! opens a `gsrc` directory.

use genos_load::{ChannelPath, Interpolation};

use crate::error::{bad, SourceError};
use crate::model::{validate, MapSlot, SourceAsset, SourceChannel};

/// One change to a source asset.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Move one vertex. MCP name `asset_set_position`.
    SetPosition {
        mesh: String,
        primitive: String,
        vertex: u32,
        position: [f32; 3],
    },
    /// Replace factors. MCP name `asset_set_factors`.
    SetFactors {
        material: String,
        albedo: [f32; 4],
        metallic: f32,
        roughness: f32,
        emissive: [f32; 3],
        emissive_strength: f32,
    },
    /// Set or clear one texture slot. `None` removes it. MCP name `asset_set_slot`.
    SetSlot {
        material: String,
        slot: MapSlot,
        texture: Option<String>,
        set: u32,
        scale: f32,
    },
    /// Replace four influences on one vertex. MCP name `asset_set_weights`.
    SetWeights {
        mesh: String,
        primitive: String,
        vertex: u32,
        joints: [u16; 4],
        weights: [f32; 4],
    },
    /// Replace a joint's rest translation, rotation and scale.
    /// The inverse bind and the ancestor matrix stay as stored.
    /// MCP name `asset_set_joint`.
    SetJointRest {
        rig: String,
        joint: u32,
        translation: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    },
    /// Insert or replace one key. MCP name `asset_set_key`.
    SetKey {
        clip: String,
        joint: u16,
        path: ChannelPath,
        interpolation: Interpolation,
        time: f32,
        values: Vec<f32>,
    },
}

impl Edit {
    /// The MCP command name this edit corresponds to.
    #[must_use]
    pub const fn command(&self) -> &'static str {
        match self {
            Self::SetPosition { .. } => "asset_set_position",
            Self::SetFactors { .. } => "asset_set_factors",
            Self::SetSlot { .. } => "asset_set_slot",
            Self::SetWeights { .. } => "asset_set_weights",
            Self::SetJointRest { .. } => "asset_set_joint",
            Self::SetKey { .. } => "asset_set_key",
        }
    }
}

/// Apply `edit` and validate the result.
///
/// # Errors
///
/// The target id is missing, a value is the wrong length, or the asset no
/// longer validates. The asset is unchanged when this returns an error.
pub fn apply_edit(asset: &mut SourceAsset, edit: &Edit) -> Result<(), SourceError> {
    let mut next = asset.clone();
    match edit {
        Edit::SetPosition {
            mesh,
            primitive,
            vertex,
            position,
        } => {
            let primitive = primitive_mut(&mut next, mesh, primitive)?;
            let slot = usize::try_from(*vertex).map_err(|_| bad("vertex"))?;
            let point = primitive
                .positions
                .get_mut(slot)
                .ok_or_else(|| bad("vertex"))?;
            *point = *position;
        }
        Edit::SetFactors {
            material,
            albedo,
            metallic,
            roughness,
            emissive,
            emissive_strength,
        } => {
            let material = material_mut(&mut next, material)?;
            material.albedo = *albedo;
            material.metallic = *metallic;
            material.roughness = *roughness;
            material.emissive = *emissive;
            material.emissive_strength = *emissive_strength;
        }
        Edit::SetSlot {
            material,
            slot,
            texture,
            set,
            scale,
        } => {
            let material = material_mut(&mut next, material)?;
            material.slots.retain(|item| item.slot != *slot);
            if let Some(texture) = texture {
                material.slots.push(crate::model::SlotRef {
                    slot: *slot,
                    texture: texture.clone(),
                    set: *set,
                    scale: *scale,
                    sampler: genos_load::Sampler::default(),
                });
            }
        }
        Edit::SetWeights {
            mesh,
            primitive,
            vertex,
            joints,
            weights,
        } => set_weights(&mut next, mesh, primitive, *vertex, *joints, *weights)?,
        Edit::SetJointRest {
            rig,
            joint,
            translation,
            rotation,
            scale,
        } => {
            let rig = next
                .rigs
                .iter_mut()
                .find(|item| item.id == *rig)
                .ok_or_else(|| bad("rig"))?;
            let slot = usize::try_from(*joint).map_err(|_| bad("joint"))?;
            let joint = rig.joints.get_mut(slot).ok_or_else(|| bad("joint"))?;
            joint.translation = *translation;
            joint.rotation = *rotation;
            joint.scale = *scale;
        }
        Edit::SetKey {
            clip,
            joint,
            path,
            interpolation,
            time,
            values,
        } => set_key(
            &mut next,
            clip,
            *joint,
            *path,
            *interpolation,
            *time,
            values,
        )?,
    }
    validate(&next)?;
    *asset = next;
    Ok(())
}

fn set_weights(
    asset: &mut SourceAsset,
    mesh: &str,
    primitive: &str,
    vertex: u32,
    joints: [u16; 4],
    weights: [f32; 4],
) -> Result<(), SourceError> {
    let primitive = primitive_mut(asset, mesh, primitive)?;
    let slot = usize::try_from(vertex).map_err(|_| bad("vertex"))?;
    if primitive.joints.is_empty() {
        primitive.joints = vec![[0; 4]; primitive.positions.len()];
        primitive.weights = vec![[0.0; 4]; primitive.positions.len()];
    }
    let joint = primitive
        .joints
        .get_mut(slot)
        .ok_or_else(|| bad("vertex"))?;
    *joint = joints;
    let weight = primitive
        .weights
        .get_mut(slot)
        .ok_or_else(|| bad("vertex"))?;
    *weight = weights;
    Ok(())
}

fn set_key(
    asset: &mut SourceAsset,
    clip_id: &str,
    joint: u16,
    path: ChannelPath,
    interpolation: Interpolation,
    time: f32,
    values: &[f32],
) -> Result<(), SourceError> {
    if values.len() != path.stride() {
        return Err(bad("key length"));
    }
    let clip = asset
        .clips
        .iter_mut()
        .find(|item| item.id == clip_id)
        .ok_or_else(|| bad("clip"))?;
    let found = clip
        .channels
        .iter()
        .position(|channel| channel.joint == joint && channel.path == path);
    let index = if let Some(index) = found {
        index
    } else {
        clip.channels.push(SourceChannel {
            joint,
            path,
            interpolation,
            times: Vec::new(),
            values: Vec::new(),
        });
        clip.channels.len().saturating_sub(1)
    };
    let channel = clip.channels.get_mut(index).ok_or_else(|| bad("channel"))?;
    channel.interpolation = interpolation;
    if let Some(key) = channel
        .times
        .iter()
        .position(|have| have.to_bits() == time.to_bits())
    {
        let start = key * path.stride();
        for (slot, value) in values.iter().enumerate() {
            let place = channel
                .values
                .get_mut(start + slot)
                .ok_or_else(|| bad("key"))?;
            *place = *value;
        }
    } else {
        channel.times.push(time);
        channel.values.extend(values.iter().copied());
    }
    if time.total_cmp(&clip.duration).is_gt() {
        clip.duration = time;
    }
    Ok(())
}

fn primitive_mut<'a>(
    asset: &'a mut SourceAsset,
    mesh: &str,
    primitive: &str,
) -> Result<&'a mut crate::model::SourcePrimitive, SourceError> {
    asset
        .meshes
        .iter_mut()
        .find(|item| item.id == mesh)
        .ok_or_else(|| bad("mesh"))?
        .primitives
        .iter_mut()
        .find(|item| item.id == primitive)
        .ok_or_else(|| bad("primitive"))
}

fn material_mut<'a>(
    asset: &'a mut SourceAsset,
    id: &str,
) -> Result<&'a mut crate::model::SourceMaterial, SourceError> {
    asset
        .materials
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| bad("material"))
}
