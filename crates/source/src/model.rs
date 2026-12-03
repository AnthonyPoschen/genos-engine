//! In-memory source asset. Ids are stable. Order of instances, primitives, joints
//! and keys is the authored order. Collections of assets sort by id on write.

use std::collections::BTreeSet;

use genos_load::{AlphaMode, ChannelPath, Interpolation, Sampler, Support};

use crate::error::{bad, SourceError};
use crate::text::{id_number, is_id};

/// A primitive switches to a `.gbuf` blob above this many vertices.
pub const TEXT_VERTEX_MAX: usize = 4096;

/// Manifest version. A different version does not load.
pub const GSRC_VERSION: u32 = 1;

/// One texture map on a material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapSlot {
    /// Base colour, sRGB. Cook slot `base_color_texture`.
    Albedo,
    /// Tangent-space normal. Cook slot `normal_texture`.
    Normal,
    /// One image: R occlusion, G roughness, B metallic.
    ///
    /// Written only when the glTF metallic-roughness and occlusion slots share
    /// an image, a texcoord set, a sampler, and unit scale. The cook input
    /// expands it back into those two slots.
    Orm,
    /// glTF metallic-roughness (G roughness, B metallic) when it is not an [`Self::Orm`].
    MetallicRoughness,
    /// glTF occlusion when it is not packed into [`Self::Orm`].
    Occlusion,
    /// Emissive colour. Cook slot `emissive_texture`.
    Emissive,
}

impl MapSlot {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Albedo => "albedo",
            Self::Normal => "normal",
            Self::Orm => "orm",
            Self::MetallicRoughness => "metallic_roughness",
            Self::Occlusion => "occlusion",
            Self::Emissive => "emissive",
        }
    }

    pub(crate) const fn order(self) -> u8 {
        match self {
            Self::Albedo => 0,
            Self::Normal => 1,
            Self::Orm => 2,
            Self::MetallicRoughness => 3,
            Self::Occlusion => 4,
            Self::Emissive => 5,
        }
    }

    pub(crate) fn parse(text: &str) -> Result<Self, SourceError> {
        Ok(match text {
            "albedo" => Self::Albedo,
            "normal" => Self::Normal,
            "orm" => Self::Orm,
            "metallic_roughness" => Self::MetallicRoughness,
            "occlusion" => Self::Occlusion,
            "emissive" => Self::Emissive,
            _ => return Err(bad(format!("slot {text}"))),
        })
    }
}

/// A texture reference on one slot.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotRef {
    pub slot: MapSlot,
    /// `None` is the explicit factor default: no texture, the material factors apply.
    pub texture: Option<String>,
    /// `TEXCOORD_n`.
    pub set: u32,
    /// Normal scale or occlusion strength. `1` on albedo, ORM, and emissive.
    pub scale: f32,
    pub sampler: Sampler,
}

/// Factors and texture slots for one material.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceMaterial {
    pub id: String,
    pub name: Option<String>,
    /// Linear RGBA.
    pub albedo: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Linear RGB, before `emissive_strength`.
    pub emissive: [f32; 3],
    pub emissive_strength: f32,
    pub alpha: AlphaMode,
    pub double_sided: bool,
    pub slots: Vec<SlotRef>,
}

/// RGBA8 pixels, row-major, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTexture {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// One indexed triangle list.
#[derive(Clone, Debug, PartialEq)]
pub struct SourcePrimitive {
    pub id: String,
    pub material: Option<String>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Present sets. An empty entry is a gap below a later set.
    pub uvs: Vec<Vec<[f32; 2]>>,
    pub tangents: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

/// One mesh, a list of primitives.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceMesh {
    pub id: String,
    pub name: Option<String>,
    pub primitives: Vec<SourcePrimitive>,
}

/// One joint. `parent` is an index into the same rig, or −1.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceJoint {
    pub name: String,
    pub parent: i32,
    pub translation: [f32; 3],
    /// Quaternion x, y, z, w.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    /// Column-major inverse bind.
    pub inverse_bind: [f32; 16],
    /// Column-major product of the non-joint nodes between the parent joint and this joint.
    pub ancestor: [f32; 16],
    pub node: usize,
}

/// One skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceRig {
    pub id: String,
    pub name: Option<String>,
    pub joints: Vec<SourceJoint>,
    /// Notes the skin decoder attached to this rig (a missing inverse bind, and so on).
    pub notes: Vec<String>,
}

/// One animation channel.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceChannel {
    pub joint: u16,
    pub path: ChannelPath,
    pub interpolation: Interpolation,
    pub times: Vec<f32>,
    /// Tightly packed keys. The stride is [`ChannelPath::stride`].
    pub values: Vec<f32>,
}

/// One animation clip. This is a skin clip, not a PCM clip.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceClip {
    pub id: String,
    pub name: String,
    pub rig: String,
    pub duration: f32,
    pub animation: usize,
    pub channels: Vec<SourceChannel>,
}

/// One placed mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceInstance {
    pub mesh: String,
    pub rig: Option<String>,
    pub node: Option<String>,
    /// Column-major object-to-world matrix.
    pub transform: [f32; 16],
}

/// One import note, kept so the cook still lists a dropped feature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceNote {
    pub support: Support,
    pub path: String,
    pub feature: String,
}

/// Raw JSON of a dropped glTF feature, keyed by the note path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptJson {
    pub path: String,
    pub json: String,
}

/// The editable source of one asset.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceAsset {
    pub name: String,
    pub meshes: Vec<SourceMesh>,
    pub materials: Vec<SourceMaterial>,
    pub textures: Vec<SourceTexture>,
    pub rigs: Vec<SourceRig>,
    pub clips: Vec<SourceClip>,
    pub instances: Vec<SourceInstance>,
    pub notes: Vec<SourceNote>,
    pub kept: Vec<KeptJson>,
    /// Features the skin path dropped or repaired, in the order the importer recorded them.
    pub skin_notes: Vec<String>,
}

impl Default for SourceAsset {
    fn default() -> Self {
        Self {
            name: "asset".to_owned(),
            meshes: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            rigs: Vec::new(),
            clips: Vec::new(),
            instances: Vec::new(),
            notes: Vec::new(),
            kept: Vec::new(),
            skin_notes: Vec::new(),
        }
    }
}

impl SourceAsset {
    /// Counts an agent can print without opening the geometry.
    #[must_use]
    pub fn summary(&self) -> String {
        let primitives: usize = self.meshes.iter().map(|mesh| mesh.primitives.len()).sum();
        let vertices: usize = self
            .meshes
            .iter()
            .flat_map(|mesh| mesh.primitives.iter())
            .map(|primitive| primitive.positions.len())
            .sum();
        let joints: usize = self.rigs.iter().map(|rig| rig.joints.len()).sum();
        let channels: usize = self.clips.iter().map(|clip| clip.channels.len()).sum();
        format!(
            "gsrc name={} meshes={} primitives={} vertices={} materials={} textures={} rigs={} joints={} clips={} channels={} notes={}",
            self.name,
            self.meshes.len(),
            primitives,
            vertices,
            self.materials.len(),
            self.textures.len(),
            self.rigs.len(),
            joints,
            self.clips.len(),
            channels,
            self.notes.len()
        )
    }
}

pub(crate) fn prepared(asset: &SourceAsset) -> Result<SourceAsset, SourceError> {
    validate(asset)?;
    let mut asset = asset.clone();
    sort_ids(&mut asset.meshes, |mesh| mesh.id.as_str());
    sort_ids(&mut asset.materials, |material| material.id.as_str());
    sort_ids(&mut asset.textures, |texture| texture.id.as_str());
    sort_ids(&mut asset.rigs, |rig| rig.id.as_str());
    sort_ids(&mut asset.clips, |clip| clip.id.as_str());
    for material in &mut asset.materials {
        material.slots.sort_by_key(|slot| slot.slot.order());
    }
    Ok(asset)
}

pub(crate) fn sort_ids<T>(items: &mut [T], id: impl Fn(&T) -> &str) {
    items.sort_by(|left, right| {
        id_number(id(left))
            .cmp(&id_number(id(right)))
            .then_with(|| id(left).cmp(id(right)))
    });
}

/// Refuse a document that cannot become a cook input.
///
/// # Errors
///
/// A bad id, a missing reference, a length mismatch, or a non-finite number.
pub fn validate(asset: &SourceAsset) -> Result<(), SourceError> {
    if asset.name.is_empty() {
        return Err(bad("name"));
    }
    let mesh_ids = unique_ids(asset.meshes.iter().map(|mesh| mesh.id.as_str()), "mesh")?;
    let material_ids = unique_ids(
        asset.materials.iter().map(|material| material.id.as_str()),
        "material",
    )?;
    let texture_ids = unique_ids(
        asset.textures.iter().map(|texture| texture.id.as_str()),
        "texture",
    )?;
    let rig_ids = unique_ids(asset.rigs.iter().map(|rig| rig.id.as_str()), "rig")?;
    let _clips = unique_ids(asset.clips.iter().map(|clip| clip.id.as_str()), "clip")?;
    for mesh in &asset.meshes {
        let mut primitive_ids = BTreeSet::new();
        for primitive in &mesh.primitives {
            if !primitive_ids.insert(primitive.id.as_str()) || !is_id(&primitive.id) {
                return Err(bad(format!("primitive {}", primitive.id)));
            }
            check_primitive(primitive, &material_ids)?;
        }
    }
    for material in &asset.materials {
        check_material(material, &texture_ids)?;
    }
    for texture in &asset.textures {
        let texels = u64::from(texture.width) * u64::from(texture.height) * 4;
        if texture.width == 0
            || texture.height == 0
            || u64::try_from(texture.rgba.len()).ok() != Some(texels)
        {
            return Err(bad(format!("texture {}", texture.id)));
        }
    }
    for rig in &asset.rigs {
        check_rig(rig)?;
    }
    for clip in &asset.clips {
        if !rig_ids.contains(clip.rig.as_str()) {
            return Err(bad(format!("clip {} rig", clip.id)));
        }
        let joints = asset
            .rigs
            .iter()
            .find(|rig| rig.id == clip.rig)
            .map(|rig| rig.joints.len())
            .ok_or_else(|| bad("rig"))?;
        if !clip.duration.is_finite() {
            return Err(bad("duration"));
        }
        for channel in &clip.channels {
            if usize::from(channel.joint) >= joints {
                return Err(bad("channel joint"));
            }
            let stride = channel.path.stride();
            if channel.times.len().checked_mul(stride) != Some(channel.values.len()) {
                return Err(bad("channel keys"));
            }
            if channel.times.iter().any(|time| !time.is_finite())
                || channel.values.iter().any(|value| !value.is_finite())
            {
                return Err(bad("channel number"));
            }
        }
    }
    for instance in &asset.instances {
        if !mesh_ids.contains(instance.mesh.as_str()) {
            return Err(bad("instance mesh"));
        }
        if let Some(rig) = &instance.rig {
            if !rig_ids.contains(rig.as_str()) {
                return Err(bad("instance rig"));
            }
        }
        if instance.transform.iter().any(|value| !value.is_finite()) {
            return Err(bad("transform"));
        }
    }
    Ok(())
}

fn unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &str,
) -> Result<BTreeSet<&'a str>, SourceError> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !is_id(id) || !seen.insert(id) {
            return Err(bad(format!("{kind} id {id}")));
        }
    }
    Ok(seen)
}

fn check_primitive(
    primitive: &SourcePrimitive,
    materials: &BTreeSet<&str>,
) -> Result<(), SourceError> {
    let count = primitive.positions.len();
    if count == 0 || primitive.indices.is_empty() || !primitive.indices.len().is_multiple_of(3) {
        return Err(bad("primitive topology"));
    }
    for index in &primitive.indices {
        let Some(at) = usize::try_from(*index).ok() else {
            return Err(bad("index"));
        };
        if at >= count {
            return Err(bad("index"));
        }
    }
    if let Some(material) = &primitive.material {
        if !materials.contains(material.as_str()) {
            return Err(bad("primitive material"));
        }
    }
    same_or_empty(primitive.normals.len(), count, "normal")?;
    same_or_empty(primitive.tangents.len(), count, "tangent")?;
    same_or_empty(primitive.joints.len(), count, "joints")?;
    same_or_empty(primitive.weights.len(), count, "weights")?;
    if primitive.joints.len() != primitive.weights.len() {
        return Err(bad("weights"));
    }
    if primitive.uvs.len() > 8 {
        return Err(bad("uv sets"));
    }
    for set in &primitive.uvs {
        if !set.is_empty() && set.len() != count {
            return Err(bad("uv"));
        }
    }
    if !finite_vec(&primitive.positions)
        || !finite_vec(&primitive.normals)
        || !finite_vec(&primitive.tangents)
        || primitive.uvs.iter().any(|set| !finite_vec(set))
        || primitive
            .weights
            .iter()
            .flatten()
            .any(|value| !value.is_finite())
    {
        return Err(bad("non-finite geometry"));
    }
    Ok(())
}

fn check_material(material: &SourceMaterial, textures: &BTreeSet<&str>) -> Result<(), SourceError> {
    if material.id == "none" {
        return Err(bad("material id none"));
    }
    if !finite_slice(&material.albedo)
        || !material.metallic.is_finite()
        || !material.roughness.is_finite()
        || !finite_slice(&material.emissive)
        || !material.emissive_strength.is_finite()
    {
        return Err(bad("material factor"));
    }
    if let AlphaMode::Mask(cutoff) = material.alpha {
        if !cutoff.is_finite() {
            return Err(bad("alpha"));
        }
    }
    let mut seen = BTreeSet::new();
    for slot in &material.slots {
        if !seen.insert(slot.slot.order()) {
            return Err(bad("duplicate slot"));
        }
        match &slot.texture {
            Some(id) if id == "factor" || !textures.contains(id.as_str()) => {
                return Err(bad("slot"));
            }
            Some(_) | None => {}
        }
        if !slot.scale.is_finite() {
            return Err(bad("slot"));
        }
        if slot.slot == MapSlot::Orm && slot.scale.to_bits() != 1.0f32.to_bits() {
            return Err(bad("orm scale"));
        }
    }
    let orm = material.slots.iter().any(|slot| slot.slot == MapSlot::Orm);
    let split = material
        .slots
        .iter()
        .any(|slot| slot.slot == MapSlot::MetallicRoughness || slot.slot == MapSlot::Occlusion);
    if orm && split {
        return Err(bad("orm and split maps"));
    }
    Ok(())
}

fn check_rig(rig: &SourceRig) -> Result<(), SourceError> {
    let count = i32::try_from(rig.joints.len()).map_err(|_| bad("joints"))?;
    for (index, joint) in rig.joints.iter().enumerate() {
        if joint.name.is_empty() {
            return Err(bad("joint name"));
        }
        if joint.parent < -1 || joint.parent >= count {
            return Err(bad("joint parent"));
        }
        let at = i32::try_from(index).map_err(|_| bad("joint"))?;
        if joint.parent == at {
            return Err(bad("joint parent"));
        }
        if !finite_slice(&joint.translation)
            || !finite_slice(&joint.rotation)
            || !finite_slice(&joint.scale)
            || !finite_slice(&joint.inverse_bind)
            || !finite_slice(&joint.ancestor)
        {
            return Err(bad("joint number"));
        }
    }
    Ok(())
}

fn same_or_empty(len: usize, count: usize, what: &str) -> Result<(), SourceError> {
    if len == 0 || len == count {
        Ok(())
    } else {
        Err(bad(what))
    }
}

fn finite_slice(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

fn finite_vec<const N: usize>(values: &[[f32; N]]) -> bool {
    values.iter().flatten().all(|value| value.is_finite())
}
