//! Lossless little-endian snapshot of a loaded scene. The enclosing package owns integrity checks.
use std::mem::size_of;

use crate::{
    cooked::R, AlphaMode, Channel, ChannelPath, Clip, CookedError, CookedError::Corrupt, GltfMesh,
    GltfScene, Image, Interpolation, Joint, MeshInstance, PbrMaterial, Primitive, Sampler, Skin,
    TextureSlot,
};

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};
pub const MIN_TREE_FACES: usize = 128;
pub const TREE_TAG: &[u8; 4] = b"BVH1";
// A miss only causes a local rebuild. Limit retained words independently of scene count.
const CACHE_WORDS: usize = (64 << 20) / size_of::<u32>();
#[derive(Default)]
struct Topologies {
    trees: HashMap<u64, Arc<[u32]>>,
    words: usize,
}
static TREES: LazyLock<RwLock<Topologies>> = LazyLock::new(Default::default);

/// Index by ordered local vertices so split or edited meshes take the fallback.
/// A hit still needs a permutation check and a full refit to the actual faces.
pub fn triangle_key(points: impl Iterator<Item = [f32; 3]>) -> u64 {
    points.flatten().fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
        (h ^ u64::from(v.to_bits())).wrapping_mul(0x0100_0000_01b3)
    })
}
#[must_use]
pub fn topology(points: &[[[f32; 3]; 3]]) -> Option<Arc<[u32]>> {
    if points.len() < MIN_TREE_FACES {
        return None;
    }
    let key = triangle_key(points.iter().flatten().copied());
    TREES.read().ok()?.trees.get(&key).cloned()
}

fn read_topologies(r: &mut R<'_>) -> Result<(), CookedError> {
    if r.take(4)? != TREE_TAG {
        return Err(Corrupt("runtime scene trailing bytes"));
    }
    let mut entries = Vec::new();
    while r.at < r.b.len() {
        let key = u64::read(r)?;
        let n = usize::try_from(u32::read(r)?).map_err(|_| Corrupt("tree"))?;
        let bytes = r.take(n.checked_mul(4).ok_or(Corrupt("tree"))?)?;
        if (MIN_TREE_FACES..=CACHE_WORDS).contains(&n) {
            entries.push((key, bytes));
        }
    }
    for (key, bytes) in entries {
        let words = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|w| u32::from_le_bytes(*w))
            .collect::<Arc<[u32]>>();
        if let Ok(mut cache) = TREES.write() {
            if cache.trees.contains_key(&key) {
                continue;
            }
            if cache.words + words.len() > CACHE_WORDS {
                *cache = Topologies::default();
            }
            cache.words += words.len();
            cache.trees.insert(key, words);
        }
    }
    Ok(())
}

const MAGIC: &[u8; 4] = b"GRS1";

#[must_use]
pub fn encode(scene: &GltfScene) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    scene.meshes.write(&mut out);
    scene.materials.write(&mut out);
    scene.images.write(&mut out);
    scene.image_uris.write(&mut out);
    scene.instances.write(&mut out);
    // The glTF importer derives every mip from the full-resolution pixels.
    // Use the same filter on load instead of storing a second image pyramid.
    scene.resident_bytes.write(&mut out);
    scene.mip_fallback.write(&mut out);
    scene.skins.write(&mut out);
    scene.clips.write(&mut out);
    scene.skin_notes.write(&mut out);
    out
}

/// # Errors
/// Returns a corruption error for malformed data or an unsupported snapshot version.
pub fn decode(bytes: &[u8]) -> Result<GltfScene, CookedError> {
    let mut r = R { b: bytes, at: 0 };
    if r.take(4)? != MAGIC {
        return Err(Corrupt("runtime scene version"));
    }
    let meshes = Vec::read(&mut r)?;
    let materials = Vec::read(&mut r)?;
    let images = Vec::<Image>::read(&mut r)?;
    let image_uris = Vec::read(&mut r)?;
    let instances = Vec::read(&mut r)?;
    let mips = crate::gltf::cook_mips(&images, &materials);
    let scene = GltfScene {
        meshes,
        materials,
        images,
        image_uris,
        instances,
        mips,
        resident_bytes: u64::read(&mut r)?,
        mip_fallback: Vec::read(&mut r)?,
        skins: Vec::read(&mut r)?,
        clips: Vec::read(&mut r)?,
        skin_notes: Vec::read(&mut r)?,
    };
    validate(&scene)?;
    if r.at != bytes.len() {
        read_topologies(&mut r)?;
    }
    Ok(scene)
}

trait Binary: Sized {
    const STRIDE: usize = 0;
    fn write(&self, out: &mut Vec<u8>);
    fn read(r: &mut R<'_>) -> Result<Self, CookedError>;
}

macro_rules! record {
    ($ty:ident { $($field:ident),+ $(,)? }) => {
        impl Binary for $ty {
            fn write(&self, out: &mut Vec<u8>) {
                $(self.$field.write(out);)+
            }
            fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
                Ok(Self { $($field: Binary::read(r)?),+ })
            }
        }
    }
}

record!(GltfMesh { name, primitives });
record!(MeshInstance {
    mesh,
    node_name,
    transform,
    skin
});
record!(Sampler {
    mag_filter,
    min_filter,
    wrap_s,
    wrap_t
});
record!(TextureSlot {
    image,
    texcoord,
    sampler,
    scale
});
record!(PbrMaterial {
    name,
    base_color,
    base_color_texture,
    height_in_base_alpha,
    height_span_mm,
    metallic,
    roughness,
    metallic_roughness_texture,
    normal_texture,
    occlusion_texture,
    emissive,
    emissive_texture,
    emissive_strength,
    alpha_mode,
    double_sided,
});
record!(Skin {
    name,
    joints,
    notes
});
record!(Joint {
    name,
    parent,
    inverse_bind,
    translation,
    rotation,
    scale,
    ancestor,
    node
});
record!(Channel {
    joint,
    path,
    interpolation,
    times,
    values
});
record!(Clip {
    name,
    duration,
    skin,
    animation,
    channels
});

impl Binary for Primitive {
    fn write(&self, out: &mut Vec<u8>) {
        self.positions.write(out);
        self.normals.write(out);
        self.colors.write(out);
        self.texcoord_sets.write(out);
        let shared = self.texcoord_sets.first().is_some_and(|set| {
            set.len() == self.texcoords.len()
                && set
                    .iter()
                    .flatten()
                    .zip(self.texcoords.iter().flatten())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
        });
        shared.write(out);
        if !shared {
            self.texcoords.write(out);
        }
        self.tangents.write(out);
        self.indices.write(out);
        self.material.write(out);
        self.joints.write(out);
        self.weights.write(out);
    }

    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        let positions = Vec::read(r)?;
        let normals = Vec::read(r)?;
        let colors = Vec::read(r)?;
        let texcoord_sets = Vec::<Vec<[f32; 2]>>::read(r)?;
        let texcoords = if bool::read(r)? {
            texcoord_sets.first().ok_or(Corrupt("missing UV0"))?.clone()
        } else {
            Vec::read(r)?
        };
        Ok(Self {
            positions,
            normals,
            colors,
            texcoord_sets,
            texcoords,
            tangents: Vec::read(r)?,
            indices: Vec::read(r)?,
            material: Option::read(r)?,
            joints: Vec::read(r)?,
            weights: Vec::read(r)?,
        })
    }
}

// Store each channel as a stream of differences. Red and blue are relative
// to green, so neutral pixels need only the green and alpha streams.
impl Binary for Image {
    fn write(&self, out: &mut Vec<u8>) {
        self.width.write(out);
        self.height.write(out);
        for channel in 0..4 {
            let mut previous = 0;
            for pixel in self.pixels.as_chunks::<4>().0 {
                let value = if channel == 0 || channel == 2 {
                    pixel[channel].wrapping_sub(pixel[1])
                } else {
                    pixel[channel]
                };
                out.push(value.wrapping_sub(previous));
                previous = value;
            }
        }
    }

    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        let width = r.u32()?;
        let height = r.u32()?;
        let count = width
            .checked_mul(height)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n != 0)
            .ok_or(Corrupt("runtime image dimensions"))?;
        let len = count.checked_mul(4).ok_or(Corrupt("runtime image size"))?;
        let planes = r.take(len)?;
        let mut pixels = Vec::with_capacity(len);
        let mut previous = [0u8; 4];
        for i in 0..count {
            for (channel, value) in previous.iter_mut().enumerate() {
                *value = value.wrapping_add(planes[channel * count + i]);
            }
            let [red, green, blue, alpha] = previous;
            pixels.extend([
                red.wrapping_add(green),
                green,
                blue.wrapping_add(green),
                alpha,
            ]);
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
}
impl Binary for AlphaMode {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Opaque => out.push(0),
            Self::Mask(cutoff) => {
                out.push(1);
                cutoff.write(out);
            }
            Self::Blend => out.push(2),
        }
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        match r.u8()? {
            0 => Ok(Self::Opaque),
            1 => Ok(Self::Mask(r.f32()?)),
            2 => Ok(Self::Blend),
            _ => Err(Corrupt("alpha mode")),
        }
    }
}

impl Binary for ChannelPath {
    fn write(&self, out: &mut Vec<u8>) {
        out.push(match self {
            Self::Translation => 0,
            Self::Rotation => 1,
            Self::Scale => 2,
        });
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        match r.u8()? {
            0 => Ok(Self::Translation),
            1 => Ok(Self::Rotation),
            2 => Ok(Self::Scale),
            _ => Err(Corrupt("channel path")),
        }
    }
}

impl Binary for Interpolation {
    fn write(&self, out: &mut Vec<u8>) {
        out.push(match self {
            Self::Linear => 0,
            Self::Step => 1,
        });
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        Ok(if bool::read(r)? {
            Self::Step
        } else {
            Self::Linear
        })
    }
}

macro_rules! number {
    ($ty:ty) => {
        impl Binary for $ty {
            const STRIDE: usize = size_of::<Self>();
            fn write(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
                Ok(Self::from_le_bytes(r.array()?))
            }
        }
    };
}
number!(f32);
number!(u16);
number!(u32);
number!(i32);
number!(u64);

impl Binary for usize {
    fn write(&self, out: &mut Vec<u8>) {
        u64::try_from(*self).unwrap_or(u64::MAX).write(out);
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        Self::try_from(u64::read(r)?).map_err(|_| Corrupt("runtime index"))
    }
}

impl Binary for bool {
    fn write(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        match r.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Corrupt("boolean")),
        }
    }
}

impl Binary for String {
    fn write(&self, out: &mut Vec<u8>) {
        self.len().write(out);
        out.extend_from_slice(self.as_bytes());
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        let len = r.len()?;
        Self::from_utf8(r.take(len)?.to_vec()).map_err(|_| Corrupt("runtime string"))
    }
}

impl<T: Binary> Binary for Option<T> {
    fn write(&self, out: &mut Vec<u8>) {
        self.is_some().write(out);
        if let Some(v) = self {
            v.write(out);
        }
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        bool::read(r)?.then(|| T::read(r)).transpose()
    }
}

impl<T: Binary + Default + Copy, const N: usize> Binary for [T; N] {
    const STRIDE: usize = N * T::STRIDE;
    fn write(&self, out: &mut Vec<u8>) {
        for value in self {
            value.write(out);
        }
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        let mut result = [T::default(); N];
        for value in &mut result {
            *value = T::read(r)?;
        }
        Ok(result)
    }
}

// Group corresponding bytes of nearby vertices for the package compressor.
const BLOCK_ROWS: usize = 1024;

fn write_slice<T: Binary>(slice: &[T], out: &mut Vec<u8>) {
    slice.len().write(out);
    if T::STRIDE != 0 && !slice.is_empty() {
        let mut block = Vec::new();
        for rows in slice.chunks(BLOCK_ROWS) {
            block.clear();
            for value in rows {
                value.write(&mut block);
            }
            for lane in 0..T::STRIDE {
                out.extend(block[lane..].iter().step_by(T::STRIDE));
            }
        }
        return;
    }
    for value in slice {
        value.write(out);
    }
}

impl<T: Binary> Binary for Vec<T> {
    fn write(&self, out: &mut Vec<u8>) {
        write_slice(self, out);
    }
    fn read(r: &mut R<'_>) -> Result<Self, CookedError> {
        let len = r.len()?;
        let remaining = r.b.len() - r.at;
        if len > remaining {
            return Err(Corrupt("runtime sequence length"));
        }
        let mut values = Self::with_capacity(len.min(remaining / size_of::<T>()));
        if T::STRIDE != 0 {
            let bytes = r.take(len.checked_mul(T::STRIDE).ok_or(Corrupt("vertex bytes"))?)?;
            let mut block = vec![0; bytes.len().min(BLOCK_ROWS * T::STRIDE)];
            for chunk in bytes.chunks(BLOCK_ROWS * T::STRIDE) {
                let rows = chunk.len() / T::STRIDE;
                for (lane, column) in chunk.chunks_exact(rows).enumerate() {
                    for (dst, src) in block[lane..].iter_mut().step_by(T::STRIDE).zip(column) {
                        *dst = *src;
                    }
                }
                let mut reader = R {
                    b: &block[..chunk.len()],
                    at: 0,
                };
                for _ in 0..rows {
                    values.push(T::read(&mut reader)?);
                }
            }
            return Ok(values);
        }
        for _ in 0..len {
            values.push(T::read(r)?);
        }
        Ok(values)
    }
}

fn validate(scene: &GltfScene) -> Result<(), CookedError> {
    for instance in &scene.instances {
        if instance.mesh >= scene.meshes.len()
            || instance.skin.is_some_and(|id| id >= scene.skins.len())
        {
            return Err(Corrupt("runtime instance reference"));
        }
    }
    for p in scene.meshes.iter().flat_map(|mesh| &mesh.primitives) {
        let count = p.positions.len();
        let invalid = |n| n != 0 && n != count;
        if [
            p.normals.len(),
            p.texcoords.len(),
            p.colors.len(),
            p.tangents.len(),
            p.joints.len(),
        ]
        .into_iter()
        .any(invalid)
            || p.weights.len() != p.joints.len()
            || p.texcoord_sets.len() > 8
            || p.texcoord_sets.iter().any(|set| invalid(set.len()))
            || p.material.is_some_and(|id| id >= scene.materials.len())
            || !p.indices.len().is_multiple_of(3)
            || p.indices
                .iter()
                .any(|&i| usize::try_from(i).map_or(true, |id| id >= count))
        {
            return Err(Corrupt("runtime primitive"));
        }
    }
    for m in &scene.materials {
        if [
            m.base_color_texture,
            m.normal_texture,
            m.metallic_roughness_texture,
            m.occlusion_texture,
            m.emissive_texture,
        ]
        .into_iter()
        .flatten()
        .any(|slot| slot.image >= scene.images.len())
        {
            return Err(Corrupt("runtime image reference"));
        }
    }
    for clip in &scene.clips {
        let skin = scene
            .skins
            .get(clip.skin)
            .ok_or(Corrupt("runtime clip skin"))?;
        if clip.channels.iter().any(|c| {
            usize::from(c.joint) >= skin.joints.len()
                || c.times.len().checked_mul(c.path.stride()) != Some(c.values.len())
        }) {
            return Err(Corrupt("runtime channel"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};
    use crate::{
        load_gltf_file, Channel, ChannelPath, Clip, Interpolation, Joint, Skin, IDENTITY_BIND,
    };
    use std::path::Path;

    #[test]
    fn decoded_scenes_match_the_loader() -> Result<(), Box<dyn std::error::Error>> {
        for name in ["quad.glb", "cube.gltf", "tri.gltf", "materials.gltf"] {
            let scene = load_gltf_file(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("fixtures")
                    .join(name),
            )?;
            assert_eq!(decode(&encode(&scene))?, scene, "{name}");
        }
        Ok(())
    }

    #[test]
    fn animated_scene_preserves_keys_and_vertex_data() -> Result<(), Box<dyn std::error::Error>> {
        let mut scene =
            load_gltf_file(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/quad.glb"))?;
        let p = &mut scene.meshes[0].primitives[0];
        let n = p.positions.len();
        p.colors = vec![[0.1, 0.7, 1.0]; n];
        p.joints = vec![[0; 4]; n];
        p.weights = vec![[1.0, 0.0, 0.0, 0.0]; n];
        p.texcoord_sets = vec![p.texcoords.clone(), vec![], vec![[0.4, 0.6]; n]];
        scene.instances[0].skin = Some(0);
        scene.skins.push(Skin {
            name: Some("Rig".into()),
            notes: vec!["joint note".into()],
            joints: vec![Joint {
                name: "root".into(),
                parent: -1,
                inverse_bind: IDENTITY_BIND,
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                ancestor: IDENTITY_BIND,
                node: 12,
            }],
        });
        scene.skin_notes.push("skin note".into());
        scene.clips.push(Clip {
            name: "walk".into(),
            duration: 1500.0,
            skin: 0,
            animation: 3,
            channels: vec![Channel {
                joint: 0,
                path: ChannelPath::Translation,
                interpolation: Interpolation::Step,
                times: (0..=1500u16).map(f32::from).collect(),
                values: (0..4503u16).map(f32::from).collect(),
            }],
        });
        assert_eq!(decode(&encode(&scene))?, scene);
        Ok(())
    }

    #[test]
    fn rejects_truncation_excess_data_and_dangling_references() -> Result<(), crate::LoadError> {
        let mut scene =
            load_gltf_file(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/tri.gltf"))?;
        let mut bytes = encode(&scene);
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end]).is_err());
        }
        bytes.push(0);
        assert!(decode(&bytes).is_err());
        scene.instances[0].mesh = scene.meshes.len();
        assert!(decode(&encode(&scene)).is_err());
        Ok(())
    }
}
