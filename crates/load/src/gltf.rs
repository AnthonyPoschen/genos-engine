#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_lossless,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_sign_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::chunks_exact_to_as_chunks,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::doc_markdown,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::many_single_char_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::match_same_arms,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::needless_pass_by_value,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::single_match_else,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_lines,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

//! glTF 2.0: `.gltf` (JSON with external or `data:` buffers and images) and `.glb`.
//!
//! The loader returns flat arrays: meshes made of indexed triangle primitives,
//! metallic-roughness materials, decoded images (PNG or JPEG), and one instance
//! per node that carries a mesh, with the node's world matrix. Triangle strips
//! and fans become lists; points and lines are skipped. A primitive without
//! normals gets flat normals, as the specification asks. `TEXCOORD_0` through
//! `TEXCOORD_7` are kept. A slot's `texCoord` selects the set.
//!
//! Supported extensions: `KHR_materials_emissive_strength`. A file that
//! requires any other extension (Draco, meshopt, KHR_texture_basisu, ...) is
//! refused rather than drawn wrong.

use genos_json::Value;

use crate::error::LoadError;
use crate::mips::{mip_chain, Mip, MipSpace};
use crate::pages::miss_colour;
use crate::png::Image;
use crate::skin::{
    joint_index, pack_influences, Channel, ChannelPath, Clip, InfluenceFlags, InfluenceSet,
    Interpolation, Joint, PackedInfluences, Skin, IDENTITY_BIND,
};

/// glTF allows `TEXCOORD_0` through `TEXCOORD_7`.
const TEXCOORD_KEYS: [&str; 8] = [
    "TEXCOORD_0",
    "TEXCOORD_1",
    "TEXCOORD_2",
    "TEXCOORD_3",
    "TEXCOORD_4",
    "TEXCOORD_5",
    "TEXCOORD_6",
    "TEXCOORD_7",
];

/// A loaded glTF scene.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GltfScene {
    pub meshes: Vec<GltfMesh>,
    pub materials: Vec<PbrMaterial>,
    pub images: Vec<Image>,
    /// File URI of each image, parallel to [`Self::images`].
    ///
    /// `None` is a buffer image or a `data:` URI. The pixels stay on
    /// [`Self::images`]. A hand-built scene leaves this empty.
    pub image_uris: Vec<Option<String>>,
    /// Every node with a mesh in the chosen scene, in depth-first node order.
    pub instances: Vec<MeshInstance>,
    /// Mip chain for each image, finest first, down to 1×1. Parallel to
    /// [`Self::images`] after a file load. A scene built by hand leaves this empty.
    pub mips: Vec<Vec<Mip>>,
    /// Bytes still resident after the material cap. 0 on a scene built by hand.
    pub resident_bytes: u64,
    /// Colour a sample uses when the finest mip of that image was dropped.
    /// Parallel to [`Self::images`] after a file load.
    pub mip_fallback: Vec<[f32; 4]>,
    /// Skins in file order. Empty when the file has none.
    pub skins: Vec<Skin>,
    /// Clips whose channels target a joint in [`Self::skins`].
    pub clips: Vec<Clip>,
    /// Features the skin path dropped or repaired (cubic-spline, a fifth weight, a morph channel).
    pub skin_notes: Vec<String>,
}

/// One glTF mesh: a list of primitives, each with one material.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GltfMesh {
    pub name: Option<String>,
    pub primitives: Vec<Primitive>,
}

/// Indexed triangles with one material. Every attribute array has one entry per vertex.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Primitive {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Linear RGB from source `COLOR_0`. Vertex alpha is unused.
    pub colors: Vec<[f32; 3]>,
    /// `TEXCOORD_0`, or empty. Set 0 of [`Self::texcoord_sets`] when that set is present.
    pub texcoords: Vec<[f32; 2]>,
    /// `TEXCOORD_0` through `TEXCOORD_7`, indexed by set number.
    /// An absent set is an empty vec, including a gap below a later set.
    /// A present set has one UV per vertex.
    pub texcoord_sets: Vec<Vec<[f32; 2]>>,
    /// `TANGENT` (xyz and handedness w), or empty.
    pub tangents: Vec<[f32; 4]>,
    /// Three per triangle.
    pub indices: Vec<u32>,
    /// Index into [`GltfScene::materials`]; `None` is the default material.
    pub material: Option<usize>,
    /// `JOINTS_0`, four joint indices per vertex. Empty when the primitive is rigid.
    pub joints: Vec<[u16; 4]>,
    /// `WEIGHTS_0`, four weights per vertex, parallel to [`Self::joints`].
    pub weights: Vec<[f32; 4]>,
}

/// A placed mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshInstance {
    pub mesh: usize,
    pub node_name: Option<String>,
    /// Column-major object-to-world matrix (glTF's layout).
    pub transform: [f32; 16],
    /// Index into [`GltfScene::skins`] when this node's mesh is skinned.
    pub skin: Option<usize>,
}

/// How alpha is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    Opaque,
    /// Discard below the cutoff.
    Mask(f32),
    Blend,
}

/// Texture filters and wrap modes, as glTF numbers them (0 when unset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sampler {
    pub mag_filter: u32,
    pub min_filter: u32,
    pub wrap_s: u32,
    pub wrap_t: u32,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            mag_filter: 0,
            min_filter: 0,
            wrap_s: 10497,
            wrap_t: 10497,
        }
    }
}

/// A material's use of an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureSlot {
    /// Index into [`GltfScene::images`].
    pub image: usize,
    pub texcoord: u32,
    pub sampler: Sampler,
    /// Normal map scale or occlusion strength; 1 elsewhere.
    pub scale: f32,
}

/// glTF metallic-roughness material.
#[derive(Clone, Debug, PartialEq)]
pub struct PbrMaterial {
    pub name: Option<String>,
    /// Linear RGBA factor.
    pub base_color: [f32; 4],
    /// sRGB-encoded.
    pub base_color_texture: Option<TextureSlot>,
    /// Direct glTF only. Opaque dielectrics can store linear height in base color alpha.
    pub height_in_base_alpha: bool,
    pub height_span_mm: u16,
    pub metallic: f32,
    pub roughness: f32,
    /// Roughness in G, metallic in B (linear).
    pub metallic_roughness_texture: Option<TextureSlot>,
    pub normal_texture: Option<TextureSlot>,
    pub occlusion_texture: Option<TextureSlot>,
    /// Linear RGB factor, before `emissive_strength`.
    pub emissive: [f32; 3],
    pub emissive_texture: Option<TextureSlot>,
    pub emissive_strength: f32,
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
}

impl Default for PbrMaterial {
    fn default() -> Self {
        Self {
            name: None,
            base_color: [1.0; 4],
            base_color_texture: None,
            height_in_base_alpha: false,
            height_span_mm: Self::DEFAULT_HEIGHT_SPAN_MM,
            metallic: 1.0,
            roughness: 1.0,
            metallic_roughness_texture: None,
            normal_texture: None,
            occlusion_texture: None,
            emissive: [0.0; 3],
            emissive_texture: None,
            emissive_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
        }
    }
}

impl PbrMaterial {
    pub const DEFAULT_HEIGHT_SPAN_MM: u16 = 16;

    /// Authored road drainage shared by collision and rendering. A node
    /// tag overrides the material, including an explicit zero.
    #[must_use]
    pub fn drain_percent(node: &str, material: Option<&Self>) -> u8 {
        let name = material.and_then(|m| m.name.as_deref()).unwrap_or_default();
        node.split('.')
            .chain(name.split_whitespace())
            .find_map(|token| {
                if token == "drained" {
                    return Some(100);
                }
                token
                    .strip_prefix("drain=")?
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v <= 100)
            })
            .unwrap_or(0)
    }

    /// Diffuse albedo with no textures: base colour times (1 - metallic).
    ///
    /// Textured hits use [`crate::shade_uv`], which is this product per texel.
    pub fn diffuse_albedo(&self) -> [f32; 3] {
        crate::shade_uv(self, &[], [0.0, 0.0]).diffuse_albedo()
    }
}

impl PbrMaterial {
    /// Factors only, as a [`genos_math::brdf::Material`]: what an untextured
    /// hit shades with. Textured hits use [`crate::ShadeSample::brdf_material`].
    #[must_use]
    pub fn brdf_material(&self) -> genos_math::brdf::Material {
        crate::shade_uv(self, &[], [0.0, 0.0]).brdf_material()
    }

    /// The alpha cutoff, or `None` when the mode is not `MASK`.
    #[must_use]
    pub fn alpha_cutoff(&self) -> Option<f32> {
        match self.alpha_mode {
            AlphaMode::Mask(cutoff) => Some(cutoff),
            AlphaMode::Opaque | AlphaMode::Blend => None,
        }
    }
}

impl GltfScene {
    /// Every triangle of every instance in world space, with its material.
    pub fn world_triangles(&self) -> Vec<([[f32; 3]; 3], Option<usize>)> {
        let mut out = Vec::new();
        for instance in &self.instances {
            let Some(mesh) = self.meshes.get(instance.mesh) else {
                continue;
            };
            for primitive in &mesh.primitives {
                for tri in primitive.indices.chunks_exact(3) {
                    let corner = |i: u32| {
                        transform_point(&instance.transform, primitive.positions[i as usize])
                    };
                    out.push((
                        [corner(tri[0]), corner(tri[1]), corner(tri[2])],
                        primitive.material,
                    ));
                }
            }
        }
        out
    }
}

/// Apply a column-major 4x4 matrix to a point.
pub fn transform_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];
pub(crate) const SUPPORTED_EXTENSIONS: &[&str] = &["KHR_materials_emissive_strength"];
const GLB_MAGIC: u32 = 0x4654_6C67;
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;

/// Decode a `.gltf` or `.glb`. `resolve` reads a relative URI (an external
/// buffer or image next to the file); `data:` URIs are decoded here.
pub(crate) fn decode_gltf(
    bytes: &[u8],
    resolve: &dyn Fn(&str) -> Result<Vec<u8>, LoadError>,
) -> Result<GltfScene, LoadError> {
    decode_gltf_phased(bytes, resolve, &mut LoadPhases::default())
}

/// Wall time of each glTF load phase, for the cook tools' timing output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadPhases {
    /// Reading the file, the JSON, buffers and image bytes.
    pub import: std::time::Duration,
    /// PNG and JPEG decode.
    pub decode: std::time::Duration,
    /// Accessors, primitives, materials and the node tree.
    pub meshes: std::time::Duration,
    /// The mip chains.
    pub mips: std::time::Duration,
}

/// [`decode_gltf`] that adds each phase's wall time to `phases`.
pub(crate) fn decode_gltf_phased(
    bytes: &[u8],
    resolve: &dyn Fn(&str) -> Result<Vec<u8>, LoadError>,
    phases: &mut LoadPhases,
) -> Result<GltfScene, LoadError> {
    let mut clock = std::time::Instant::now();
    let mut lap = |slot: &mut std::time::Duration| {
        let now = std::time::Instant::now();
        *slot += now - clock;
        clock = now;
    };
    let (json, bin) = split_glb(bytes)?;
    let text = std::str::from_utf8(json).map_err(|_| LoadError::Unrecognized)?;
    let doc = genos_json::parse(text).map_err(|_| LoadError::Unrecognized)?;
    if !doc
        .get("asset")
        .and_then(|a| a.get("version"))
        .and_then(Value::as_str)
        .is_some_and(|v| v.starts_with("2."))
    {
        return Err(LoadError::Unrecognized);
    }
    for ext in list(&doc, "extensionsRequired") {
        if !ext
            .as_str()
            .is_some_and(|e| SUPPORTED_EXTENSIONS.contains(&e))
        {
            return Err(LoadError::Unrecognized);
        }
    }
    let mut buffers = Vec::new();
    for (i, buffer) in list(&doc, "buffers").iter().enumerate() {
        let length = usize_of(buffer, "byteLength")?;
        let data = match buffer.get("uri").and_then(Value::as_str) {
            Some(uri) => read_uri(uri, resolve)?,
            None if i == 0 => bin.ok_or(LoadError::Unrecognized)?.to_vec(),
            None => return Err(LoadError::Unrecognized),
        };
        if data.len() < length {
            return Err(LoadError::Truncated);
        }
        buffers.push(data);
    }
    let reader = Reader {
        doc: &doc,
        buffers: &buffers,
    };

    // Read every image's bytes here (`resolve` is not Sync), then decode them
    // on all cores. Embedded images are decoded straight from the buffer.
    let mut image_uris = Vec::new();
    let mut encoded: Vec<std::borrow::Cow<'_, [u8]>> = Vec::new();
    for image in list(&doc, "images") {
        let uri = image.get("uri").and_then(Value::as_str);
        image_uris.push(match uri {
            Some(uri) if !uri.starts_with("data:") => Some(percent_decode_str(uri)),
            _ => None,
        });
        encoded.push(
            match (uri, image.get("bufferView")) {
                (Some(uri), _) => read_uri(uri, resolve)?.into(),
                (None, Some(view)) => reader.view(index(view)?)?.into(),
                _ => return Err(LoadError::Unrecognized),
            },
        );
    }
    lap(&mut phases.import);
    let images = parallel_map(&encoded, |data| crate::decode_image(data))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    drop(encoded);
    lap(&mut phases.decode);
    let materials = list(&doc, "materials")
        .iter()
        .enumerate()
        .map(|(index, m)| material(&doc, index, m, images.len()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut skin_notes = Vec::new();
    let mut meshes = Vec::new();
    for (mesh_index, mesh) in list(&doc, "meshes").iter().enumerate() {
        let mut primitives = Vec::new();
        for (primitive_index, p) in list(mesh, "primitives").iter().enumerate() {
            let path = format!("meshes[{mesh_index}].primitives[{primitive_index}]");
            if let Some(primitive) = reader.primitive(p, materials.len(), &path, &mut skin_notes)? {
                primitives.push(primitive);
            }
        }
        meshes.push(GltfMesh {
            name: mesh.get("name").and_then(Value::as_str).map(str::to_string),
            primitives,
        });
    }
    let skins = reader.skins()?;

    let nodes = list(&doc, "nodes");
    let roots: Vec<usize> =
        match doc
            .get("scene")
            .map(index)
            .transpose()?
            .or(if list(&doc, "scenes").is_empty() {
                None
            } else {
                Some(0)
            }) {
            Some(scene) => {
                let scene = list(&doc, "scenes")
                    .get(scene)
                    .ok_or(LoadError::Unrecognized)?;
                list(scene, "nodes")
                    .iter()
                    .map(index)
                    .collect::<Result<_, _>>()?
            }
            None => {
                // No scene: every node that is nobody's child is a root.
                let mut child = vec![false; nodes.len()];
                for node in nodes {
                    for c in list(node, "children") {
                        if let Some(flag) = child.get_mut(index(c)?) {
                            *flag = true;
                        }
                    }
                }
                (0..nodes.len()).filter(|&i| !child[i]).collect()
            }
        };
    let mut instances = Vec::new();
    let mut stack: Vec<(usize, [f32; 16], usize)> =
        roots.into_iter().rev().map(|r| (r, IDENTITY, 0)).collect();
    while let Some((n, parent, depth)) = stack.pop() {
        let node = nodes.get(n).ok_or(LoadError::Unrecognized)?;
        if depth > 256 {
            return Err(LoadError::Unrecognized);
        }
        let world = mul(&parent, &local_matrix(node)?);
        if let Some(mesh) = node.get("mesh") {
            let mesh = index(mesh)?;
            if mesh >= meshes.len() {
                return Err(LoadError::Unrecognized);
            }
            let skin = opt_usize(node, "skin")?;
            if let Some(skin) = skin {
                if skin >= skins.len() {
                    return Err(LoadError::Unrecognized);
                }
            }
            instances.push(MeshInstance {
                mesh,
                node_name: node.get("name").and_then(Value::as_str).map(str::to_string),
                transform: world,
                skin,
            });
        }
        for c in list(node, "children").iter().rev() {
            stack.push((index(c)?, world, depth + 1));
        }
    }
    for instance in &instances {
        let mesh = &meshes[instance.mesh];
        let has_joints = mesh
            .primitives
            .iter()
            .any(|primitive| !primitive.joints.is_empty());
        let Some(skin) = instance.skin else {
            if has_joints {
                return Err(LoadError::Unrecognized);
            }
            continue;
        };
        reader.joint_indices_fit(instance.mesh, skins[skin].joints.len())?;
    }
    let (clips, clip_notes) = reader.clips(&skins)?;
    skin_notes.extend(clip_notes);
    lap(&mut phases.meshes);
    let mips = cook_mips(&images, &materials);
    let (resident_bytes, mip_fallback) = fit_mips(&mips);
    lap(&mut phases.mips);
    Ok(GltfScene {
        meshes,
        materials,
        images,
        image_uris,
        instances,
        mips,
        resident_bytes,
        mip_fallback,
        skins,
        clips,
        skin_notes,
    })
}

/// The coarsest mip is resident at load. Finer mips wait for the view.
fn fit_mips(mips: &[Vec<Mip>]) -> (u64, Vec<[f32; 4]>) {
    let mut bytes = 0u64;
    let fallback = mips
        .iter()
        .map(|chain| {
            let Some(mip) = chain.last() else {
                return [1.0; 4];
            };
            bytes = bytes.saturating_add(u64::try_from(mip.pixels.len()).unwrap_or(0));
            miss_colour(&[Some(level_colour(mip))], 0, [1.0; 4])
        })
        .collect();
    (bytes, fallback)
}

fn level_colour(mip: &Mip) -> [f32; 4] {
    if mip.pixels.len() < 4 {
        return [1.0; 4];
    }
    [
        f32::from(mip.pixels[0]) / 255.0,
        f32::from(mip.pixels[1]) / 255.0,
        f32::from(mip.pixels[2]) / 255.0,
        f32::from(mip.pixels[3]) / 255.0,
    ]
}

pub(crate) fn cook_mips(images: &[Image], materials: &[PbrMaterial]) -> Vec<Vec<Mip>> {
    let jobs: Vec<(&Image, MipSpace)> = images
        .iter()
        .zip(image_spaces(images.len(), materials))
        .collect();
    parallel_map(&jobs, |&(image, space)| mip_chain(image, space))
}

/// `f` over `items` on every core, in order. One item per job: images are few
/// and uneven, so the threads take the next one as they finish.
fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZeroUsize::get)
        .min(items.len());
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break };
                        out.push((i, f(item)));
                    }
                    out
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| match w.join() {
                Ok(out) => out,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    });
    done.sort_unstable_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// How each image is filtered, from the material slots that name it. An image
/// no material names is `Linear`. A later slot wins: normal over colour over data.
#[must_use]
pub fn image_spaces(images: usize, materials: &[PbrMaterial]) -> Vec<MipSpace> {
    let mut spaces = vec![MipSpace::Linear; images];
    for material in materials {
        paint_space(
            &mut spaces,
            material.metallic_roughness_texture,
            MipSpace::Linear,
        );
        paint_space(&mut spaces, material.occlusion_texture, MipSpace::Linear);
        paint_space(&mut spaces, material.base_color_texture, MipSpace::Srgb);
        paint_space(&mut spaces, material.emissive_texture, MipSpace::Srgb);
        paint_space(&mut spaces, material.normal_texture, MipSpace::Normal);
    }
    spaces
}

fn paint_space(spaces: &mut [MipSpace], slot: Option<TextureSlot>, space: MipSpace) {
    let Some(slot) = slot else {
        return;
    };
    if let Some(entry) = spaces.get_mut(slot.image) {
        *entry = space;
    }
}

pub(crate) fn split_glb(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>), LoadError> {
    if bytes.len() < 4 || u32_le(bytes, 0)? != GLB_MAGIC {
        return Ok((bytes, None));
    }
    if u32_le(bytes, 4)? != 2 {
        return Err(LoadError::Unrecognized);
    }
    let total = (u32_le(bytes, 8)? as usize).min(bytes.len());
    let mut at = 12;
    let (mut json, mut bin) = (None, None);
    while at + 8 <= total {
        let len = u32_le(bytes, at)? as usize;
        let kind = u32_le(bytes, at + 4)?;
        let body = bytes
            .get(at + 8..at + 8 + len)
            .ok_or(LoadError::Truncated)?;
        match kind {
            CHUNK_JSON if json.is_none() => json = Some(body),
            CHUNK_BIN if bin.is_none() => bin = Some(body),
            _ => {}
        }
        at += 8 + len;
    }
    Ok((json.ok_or(LoadError::Unrecognized)?, bin))
}

fn u32_le(b: &[u8], at: usize) -> Result<u32, LoadError> {
    let s = b.get(at..at + 4).ok_or(LoadError::Truncated)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// List the files resolved by the glTF reader in first-use order.
///
/// # Errors
/// Returns a load error for a malformed container or JSON document.
pub fn gltf_external_uris(bytes: &[u8]) -> Result<Vec<String>, LoadError> {
    external_uris(bytes, false)
}

/// External geometry buffers that are not also referenced by images.
pub fn gltf_buffer_uris(bytes: &[u8]) -> Result<Vec<String>, LoadError> {
    external_uris(bytes, true)
}

fn external_uris(bytes: &[u8], buffers_only: bool) -> Result<Vec<String>, LoadError> {
    let (json, _) = split_glb(bytes)?;
    let text = std::str::from_utf8(json).map_err(|_| LoadError::Unrecognized)?;
    let doc = genos_json::parse(text).map_err(|_| LoadError::Unrecognized)?;
    let mut files = Vec::new();
    let buffers = list(&doc, "buffers");
    for (i, item) in buffers.iter().chain(list(&doc, "images")).enumerate() {
        if let Some(uri) = item.get("uri").and_then(Value::as_str) {
            if !uri.starts_with("data:") {
                let name = percent_decode_str(uri);
                if buffers_only && i >= buffers.len() {
                    files.retain(|path| path != &name);
                } else if !files.contains(&name) {
                    files.push(name);
                }
            }
        }
    }
    Ok(files)
}

fn read_uri(
    uri: &str,
    resolve: &dyn Fn(&str) -> Result<Vec<u8>, LoadError>,
) -> Result<Vec<u8>, LoadError> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',').ok_or(LoadError::Unrecognized)?;
        return if meta.ends_with(";base64") {
            base64(data)
        } else {
            Ok(percent_decode(data))
        };
    }
    resolve(&percent_decode_str(uri))
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn percent_decode_str(s: &str) -> String {
    String::from_utf8(percent_decode(s)).unwrap_or_else(|_| s.to_string())
}

/// Standard base64 with optional padding; whitespace ignored.
pub(crate) fn base64(text: &str) -> Result<Vec<u8>, LoadError> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err(LoadError::Unrecognized),
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).unwrap_or(&[])
}

fn index(v: &Value) -> Result<usize, LoadError> {
    v.as_u64()
        .map(|i| i as usize)
        .ok_or(LoadError::Unrecognized)
}

fn usize_of(v: &Value, key: &str) -> Result<usize, LoadError> {
    index(v.get(key).ok_or(LoadError::Unrecognized)?)
}

fn opt_usize(v: &Value, key: &str) -> Result<Option<usize>, LoadError> {
    v.get(key).map(index).transpose()
}

fn f32_of(v: &Value, key: &str, default: f32) -> Result<f32, LoadError> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x.as_f64().map(|x| x as f32).ok_or(LoadError::Unrecognized),
    }
}

fn floats<const N: usize>(v: &Value, key: &str, default: [f32; N]) -> Result<[f32; N], LoadError> {
    let Some(a) = v.get(key) else {
        return Ok(default);
    };
    let a = a.as_array().ok_or(LoadError::Unrecognized)?;
    if a.len() != N {
        return Err(LoadError::Unrecognized);
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(a) {
        *o = x.as_f64().ok_or(LoadError::Unrecognized)? as f32;
    }
    Ok(out)
}

fn local_matrix(node: &Value) -> Result<[f32; 16], LoadError> {
    if node.get("matrix").is_some() {
        return floats(node, "matrix", IDENTITY);
    }
    let t = floats(node, "translation", [0.0; 3])?;
    let [x, y, z, w] = floats(node, "rotation", [0.0, 0.0, 0.0, 1.0])?;
    let s = floats(node, "scale", [1.0; 3])?;
    let n = (x * x + y * y + z * z + w * w).sqrt();
    let (x, y, z, w) = if n > 0.0 {
        (x / n, y / n, z / n, w / n)
    } else {
        (0.0, 0.0, 0.0, 1.0)
    };
    // Columns of R * S, then the translation.
    Ok([
        (1.0 - 2.0 * (y * y + z * z)) * s[0],
        (2.0 * (x * y + z * w)) * s[0],
        (2.0 * (x * z - y * w)) * s[0],
        0.0,
        (2.0 * (x * y - z * w)) * s[1],
        (1.0 - 2.0 * (x * x + z * z)) * s[1],
        (2.0 * (y * z + x * w)) * s[1],
        0.0,
        (2.0 * (x * z + y * w)) * s[2],
        (2.0 * (y * z - x * w)) * s[2],
        (1.0 - 2.0 * (x * x + y * y)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ])
}

fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    out
}

fn texture_slot(
    doc: &Value,
    slot: Option<&Value>,
    images: usize,
    scale_key: &str,
) -> Result<Option<TextureSlot>, LoadError> {
    let Some(slot) = slot else {
        return Ok(None);
    };
    let texture = list(doc, "textures")
        .get(usize_of(slot, "index")?)
        .ok_or(LoadError::Unrecognized)?;
    let Some(image) = opt_usize(texture, "source")? else {
        // Only extension sources (basisu, webp, ...): no image we can use.
        return Ok(None);
    };
    if image >= images {
        return Err(LoadError::Unrecognized);
    }
    let sampler = match opt_usize(texture, "sampler")? {
        None => Sampler::default(),
        Some(s) => {
            let s = list(doc, "samplers")
                .get(s)
                .ok_or(LoadError::Unrecognized)?;
            Sampler {
                mag_filter: opt_usize(s, "magFilter")?.unwrap_or(0) as u32,
                min_filter: opt_usize(s, "minFilter")?.unwrap_or(0) as u32,
                wrap_s: opt_usize(s, "wrapS")?.unwrap_or(10497) as u32,
                wrap_t: opt_usize(s, "wrapT")?.unwrap_or(10497) as u32,
            }
        }
    };
    Ok(Some(TextureSlot {
        image,
        texcoord: opt_usize(slot, "texCoord")?.unwrap_or(0) as u32,
        sampler,
        scale: if scale_key.is_empty() {
            1.0
        } else {
            f32_of(slot, scale_key, 1.0)?
        },
    }))
}

fn material(doc: &Value, index: usize, m: &Value, images: usize) -> Result<PbrMaterial, LoadError> {
    let default_pbr = Value::Object(Vec::new());
    let pbr = m.get("pbrMetallicRoughness").unwrap_or(&default_pbr);
    let invalid_height = |reason| LoadError::InvalidHeightInBaseAlpha { material: index, reason };
    let extras = m.get("extras");
    let height_in_base_alpha = match extras.and_then(|e| e.get("genosHeightInBaseAlpha")) {
        None => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(invalid_height("must be a boolean")),
    };
    let invalid_span = |reason| LoadError::InvalidHeightSpan { material: index, reason };
    let height_span_mm = match extras.and_then(|e| e.get("genosHeightSpanMm")) {
        None => PbrMaterial::DEFAULT_HEIGHT_SPAN_MM,
        Some(_) if !height_in_base_alpha => {
            return Err(invalid_span("requires genosHeightInBaseAlpha true"));
        }
        Some(value) => value
            .as_u64()
            .and_then(|mm| u16::try_from(mm).ok())
            .filter(|mm| (1..=1000).contains(mm))
            .ok_or_else(|| invalid_span("must be an integer from 1 to 1000"))?,
    };
    if height_in_base_alpha {
        if m.get("alphaMode").is_some_and(|mode| mode.as_str() != Some("OPAQUE")) {
            return Err(invalid_height("requires alphaMode OPAQUE"));
        }
        if pbr.get("metallicFactor").and_then(Value::as_f64) != Some(0.0) {
            return Err(invalid_height("requires metallicFactor 0"));
        }
    }
    let base_color_texture = match texture_slot(doc, pbr.get("baseColorTexture"), images, "") {
        Ok(None) | Err(_) if height_in_base_alpha => {
            return Err(invalid_height("requires a valid baseColorTexture"));
        }
        slot => slot?,
    };
    let alpha_mode = match m
        .get("alphaMode")
        .and_then(Value::as_str)
        .unwrap_or("OPAQUE")
    {
        "OPAQUE" => AlphaMode::Opaque,
        "MASK" => AlphaMode::Mask(f32_of(m, "alphaCutoff", 0.5)?),
        "BLEND" => AlphaMode::Blend,
        _ => return Err(LoadError::Unrecognized),
    };
    let emissive_strength = match m
        .get("extensions")
        .and_then(|e| e.get("KHR_materials_emissive_strength"))
    {
        Some(ext) => f32_of(ext, "emissiveStrength", 1.0)?,
        None => 1.0,
    };
    Ok(PbrMaterial {
        name: m.get("name").and_then(Value::as_str).map(str::to_string),
        base_color: floats(pbr, "baseColorFactor", [1.0; 4])?,
        base_color_texture,
        height_in_base_alpha,
        height_span_mm,
        metallic: f32_of(pbr, "metallicFactor", 1.0)?,
        roughness: f32_of(pbr, "roughnessFactor", 1.0)?,
        metallic_roughness_texture: texture_slot(
            doc,
            pbr.get("metallicRoughnessTexture"),
            images,
            "",
        )?,
        normal_texture: texture_slot(doc, m.get("normalTexture"), images, "scale")?,
        occlusion_texture: texture_slot(doc, m.get("occlusionTexture"), images, "strength")?,
        emissive: floats(m, "emissiveFactor", [0.0; 3])?,
        emissive_texture: texture_slot(doc, m.get("emissiveTexture"), images, "")?,
        emissive_strength,
        alpha_mode,
        double_sided: m
            .get("doubleSided")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

struct Reader<'a> {
    doc: &'a Value,
    buffers: &'a [Vec<u8>],
}

impl Reader<'_> {
    /// A whole buffer view (for images).
    fn view(&self, view: usize) -> Result<&[u8], LoadError> {
        let v = list(self.doc, "bufferViews")
            .get(view)
            .ok_or(LoadError::Unrecognized)?;
        let buffer = self
            .buffers
            .get(usize_of(v, "buffer")?)
            .ok_or(LoadError::Unrecognized)?;
        let offset = opt_usize(v, "byteOffset")?.unwrap_or(0);
        let length = usize_of(v, "byteLength")?;
        buffer
            .get(offset..offset + length)
            .ok_or(LoadError::Truncated)
    }

    /// An accessor as `count` rows of `N` floats (normalized integers become 0..1 or -1..1).
    fn floats<const N: usize>(&self, accessor: usize) -> Result<Vec<[f32; N]>, LoadError> {
        let rows = self.read(accessor, N)?;
        Ok(rows
            .chunks_exact(N)
            .map(|c| std::array::from_fn(|i| c[i] as f32))
            .collect())
    }

    fn read(&self, accessor: usize, want: usize) -> Result<Vec<f64>, LoadError> {
        let a = list(self.doc, "accessors")
            .get(accessor)
            .ok_or(LoadError::Unrecognized)?;
        let count = usize_of(a, "count")?;
        let comps = match a
            .get("type")
            .and_then(Value::as_str)
            .ok_or(LoadError::Unrecognized)?
        {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT2" => 4,
            "MAT3" => 9,
            "MAT4" => 16,
            _ => return Err(LoadError::Unrecognized),
        };
        if comps != want {
            return Err(LoadError::Unrecognized);
        }
        let ctype = usize_of(a, "componentType")?;
        let normalized = a
            .get("normalized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let size = component_size(ctype)?;
        let row_bytes = size.checked_mul(comps).ok_or(LoadError::Unrecognized)?;
        let elements = count.checked_mul(comps).ok_or(LoadError::Unrecognized)?;
        if let Some(view) = opt_usize(a, "bufferView")? {
            let v = list(self.doc, "bufferViews")
                .get(view)
                .ok_or(LoadError::Unrecognized)?;
            let stride = opt_usize(v, "byteStride")?.unwrap_or(0).max(row_bytes);
            let data = self.view(view)?;
            let base = opt_usize(a, "byteOffset")?.unwrap_or(0);
            if count > 0 {
                let end = (count - 1)
                    .checked_mul(stride)
                    .and_then(|start| start.checked_add(base))
                    .and_then(|start| start.checked_add(row_bytes))
                    .ok_or(LoadError::Unrecognized)?;
                if end > data.len() {
                    return Err(LoadError::Truncated);
                }
            }
        } else if elements > (1 << 20) {
            return Err(LoadError::Unrecognized);
        }
        let mut out = vec![0.0f64; elements];
        if let Some(view) = opt_usize(a, "bufferView")? {
            let v = list(self.doc, "bufferViews")
                .get(view)
                .ok_or(LoadError::Unrecognized)?;
            let stride = opt_usize(v, "byteStride")?.unwrap_or(0).max(size * comps);
            let data = self.view(view)?;
            let base = opt_usize(a, "byteOffset")?.unwrap_or(0);
            for i in 0..count {
                for c in 0..comps {
                    let at = base + i * stride + c * size;
                    out[i * comps + c] = component(data, at, ctype, normalized)?;
                }
            }
        }
        if let Some(sparse) = a.get("sparse") {
            let n = usize_of(sparse, "count")?;
            let idx = sparse.get("indices").ok_or(LoadError::Unrecognized)?;
            let val = sparse.get("values").ok_or(LoadError::Unrecognized)?;
            let idata = self.view(usize_of(idx, "bufferView")?)?;
            let ioff = opt_usize(idx, "byteOffset")?.unwrap_or(0);
            let itype = usize_of(idx, "componentType")?;
            let vdata = self.view(usize_of(val, "bufferView")?)?;
            let voff = opt_usize(val, "byteOffset")?.unwrap_or(0);
            let index_size = component_size(itype)?;
            let index_end = n
                .checked_mul(index_size)
                .and_then(|bytes| bytes.checked_add(ioff))
                .ok_or(LoadError::Unrecognized)?;
            let value_end = n
                .checked_mul(row_bytes)
                .and_then(|bytes| bytes.checked_add(voff))
                .ok_or(LoadError::Unrecognized)?;
            if index_end > idata.len() || value_end > vdata.len() {
                return Err(LoadError::Truncated);
            }
            for k in 0..n {
                let row =
                    component(idata, ioff + k * component_size(itype)?, itype, false)? as usize;
                if row >= count {
                    return Err(LoadError::Unrecognized);
                }
                for c in 0..comps {
                    out[row * comps + c] =
                        component(vdata, voff + (k * comps + c) * size, ctype, normalized)?;
                }
            }
        }
        Ok(out)
    }

    fn primitive(
        &self,
        p: &Value,
        materials: usize,
        path: &str,
        notes: &mut Vec<String>,
    ) -> Result<Option<Primitive>, LoadError> {
        let mode = opt_usize(p, "mode")?.unwrap_or(4);
        if !(4..=6).contains(&mode) {
            return Ok(None);
        }
        let attrs = p.get("attributes").ok_or(LoadError::Unrecognized)?;
        let positions: Vec<[f32; 3]> = self.floats(usize_of(attrs, "POSITION")?)?;
        let n = positions.len();
        let attr = |key: &str| -> Result<Option<usize>, LoadError> { opt_usize(attrs, key) };
        let mut normals: Vec<[f32; 3]> = attr("NORMAL")?
            .map(|a| self.floats(a))
            .transpose()?
            .unwrap_or_default();
        let tangents: Vec<[f32; 4]> = attr("TANGENT")?
            .map(|a| self.floats(a))
            .transpose()?
            .unwrap_or_default();
        let colors = if let Some(index) = attr("COLOR_0")? {
            let accessor = list(self.doc, "accessors")
                .get(index)
                .ok_or(LoadError::Unrecognized)?;
            if usize_of(accessor, "count")? != n {
                return Err(LoadError::Unrecognized);
            }
            match accessor.get("type").and_then(Value::as_str) {
                Some("VEC3") => self.floats(index)?,
                Some("VEC4") => self
                    .floats::<4>(index)?
                    .into_iter()
                    .map(|[r, g, b, _]| [r, g, b])
                    .collect(),
                _ => return Err(LoadError::Unrecognized),
            }
        } else {
            Vec::new()
        };
        for len in [normals.len(), tangents.len()] {
            if len != 0 && len != n {
                return Err(LoadError::Unrecognized);
            }
        }
        // A missing lower set stays an empty vec so the index is the set number.
        let mut texcoord_sets = Vec::new();
        for (set, key) in TEXCOORD_KEYS.iter().enumerate() {
            let Some(accessor) = attr(key)? else {
                continue;
            };
            let coords: Vec<[f32; 2]> = self.floats(accessor)?;
            if coords.len() != n {
                return Err(LoadError::Unrecognized);
            }
            while texcoord_sets.len() < set {
                texcoord_sets.push(Vec::new());
            }
            texcoord_sets.push(coords);
        }
        let texcoords = texcoord_sets
            .first()
            .filter(|set| !set.is_empty())
            .cloned()
            .unwrap_or_default();
        let raw: Vec<u32> = match opt_usize(p, "indices")? {
            Some(a) => self.read(a, 1)?.into_iter().map(|i| i as u32).collect(),
            None => (0..n as u32).collect(),
        };
        if raw.iter().any(|&i| i as usize >= n) {
            return Err(LoadError::Unrecognized);
        }
        let mut indices = Vec::with_capacity(raw.len());
        match mode {
            4 => indices.extend(raw.chunks_exact(3).flatten()),
            5 => {
                for i in 2..raw.len() {
                    let (a, b) = if i % 2 == 0 {
                        (raw[i - 2], raw[i - 1])
                    } else {
                        (raw[i - 1], raw[i - 2])
                    };
                    indices.extend([a, b, raw[i]]);
                }
            }
            _ => {
                for i in 2..raw.len() {
                    indices.extend([raw[0], raw[i - 1], raw[i]]);
                }
            }
        }
        let material = opt_usize(p, "material")?;
        if material.is_some_and(|m| m >= materials) {
            return Err(LoadError::Unrecognized);
        }
        let influences = self.influences(attrs, n, path, notes)?;
        let mut primitive = Primitive {
            positions,
            normals: Vec::new(),
            colors,
            texcoords,
            texcoord_sets,
            tangents,
            indices,
            material,
            joints: influences.joints,
            weights: influences.weights,
        };
        if normals.is_empty() {
            primitive = flat_shaded(primitive);
        } else {
            primitive.normals = std::mem::take(&mut normals);
        }
        Ok(Some(primitive))
    }

    fn influences(
        &self,
        attrs: &Value,
        count: usize,
        path: &str,
        notes: &mut Vec<String>,
    ) -> Result<PackedInfluences, LoadError> {
        if let Value::Object(pairs) = attrs {
            for (key, _) in pairs {
                let later = (key.starts_with("JOINTS_") || key.starts_with("WEIGHTS_"))
                    && !matches!(
                        key.as_str(),
                        "JOINTS_0"
                            | "WEIGHTS_0"
                            | "JOINTS_1"
                            | "WEIGHTS_1"
                            | "JOINTS_2"
                            | "WEIGHTS_2"
                            | "JOINTS_3"
                            | "WEIGHTS_3"
                    );
                if later {
                    notes.push(format!("{path} omitted {key}"));
                }
            }
        }
        let Some(joints_0) = opt_usize(attrs, "JOINTS_0")? else {
            if opt_usize(attrs, "WEIGHTS_0")?.is_some() {
                return Err(LoadError::Unrecognized);
            }
            return Ok(PackedInfluences {
                joints: Vec::new(),
                weights: Vec::new(),
                flags: InfluenceFlags::default(),
            });
        };
        let weights_0 = opt_usize(attrs, "WEIGHTS_0")?.ok_or(LoadError::Unrecognized)?;
        let joints: Vec<[f32; 4]> = self.floats(joints_0)?;
        let weights: Vec<[f32; 4]> = self.floats(weights_0)?;
        if joints.len() != count || weights.len() != count {
            return Err(LoadError::Unrecognized);
        }
        let extra_j = match opt_usize(attrs, "JOINTS_1")? {
            Some(accessor) => Some(self.floats::<4>(accessor)?),
            None => None,
        };
        let extra_w = match opt_usize(attrs, "WEIGHTS_1")? {
            Some(accessor) => Some(self.floats::<4>(accessor)?),
            None => None,
        };
        if extra_j.is_some() != extra_w.is_some() {
            return Err(LoadError::Unrecognized);
        }
        let mut further_j = Vec::new();
        let mut further_w = Vec::new();
        for (joints_key, weights_key) in [("JOINTS_2", "WEIGHTS_2"), ("JOINTS_3", "WEIGHTS_3")] {
            let joints_acc = opt_usize(attrs, joints_key)?;
            let weights_acc = opt_usize(attrs, weights_key)?;
            if joints_acc.is_some() != weights_acc.is_some() {
                return Err(LoadError::Unrecognized);
            }
            if let (Some(joints_acc), Some(weights_acc)) = (joints_acc, weights_acc) {
                further_j.push(self.floats::<4>(joints_acc)?);
                further_w.push(self.floats::<4>(weights_acc)?);
            }
        }
        let further: Vec<InfluenceSet> = further_j
            .iter()
            .zip(further_w.iter())
            .map(|(joints, weights)| (joints.as_slice(), weights.as_slice()))
            .collect();
        let packed = pack_influences(
            &joints,
            &weights,
            extra_j.as_deref(),
            extra_w.as_deref(),
            &further,
        )?;
        if packed.flags.reduced {
            notes.push(format!(
                "{path} kept the four largest influences and renormalized"
            ));
        } else if packed.flags.renormalized {
            notes.push(format!("{path} renormalized influence weights"));
        }
        if packed.flags.zero_sum {
            notes.push(format!("{path} zero weight sum wrote weight 1 on joint 0"));
        }
        Ok(packed)
    }

    fn joint_indices_fit(&self, mesh: usize, limit: usize) -> Result<(), LoadError> {
        let mesh = list(self.doc, "meshes")
            .get(mesh)
            .ok_or(LoadError::Unrecognized)?;
        for primitive in list(mesh, "primitives") {
            let Some(attrs) = primitive.get("attributes") else {
                continue;
            };
            for key in ["JOINTS_0", "JOINTS_1", "JOINTS_2", "JOINTS_3"] {
                let Some(accessor) = opt_usize(attrs, key)? else {
                    continue;
                };
                let rows: Vec<[f32; 4]> = self.floats(accessor)?;
                for row in &rows {
                    for joint in row {
                        if usize::from(joint_index(*joint)?) >= limit {
                            return Err(LoadError::Unrecognized);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn skins(&self) -> Result<Vec<Skin>, LoadError> {
        let nodes = list(self.doc, "nodes");
        let mut parent_of = vec![None; nodes.len()];
        for (node_index, node) in nodes.iter().enumerate() {
            for child in list(node, "children") {
                let child = index(child)?;
                if let Some(slot) = parent_of.get_mut(child) {
                    *slot = Some(node_index);
                }
            }
        }
        let mut skins = Vec::new();
        for (skin_index, skin) in list(self.doc, "skins").iter().enumerate() {
            let joint_nodes: Vec<usize> = list(skin, "joints")
                .iter()
                .map(index)
                .collect::<Result<_, _>>()?;
            if joint_nodes.iter().any(|node| *node >= nodes.len()) {
                return Err(LoadError::Unrecognized);
            }
            let mut seen = vec![false; nodes.len()];
            for node in &joint_nodes {
                if seen[*node] {
                    return Err(LoadError::Unrecognized);
                }
                seen[*node] = true;
            }
            let mut repairs = Vec::new();
            let inverse = match opt_usize(skin, "inverseBindMatrices")? {
                Some(accessor) => {
                    let mut matrices: Vec<[f32; 16]> = self.floats(accessor)?;
                    if matrices.len() < joint_nodes.len() {
                        return Err(LoadError::Unrecognized);
                    }
                    if matrices.len() > joint_nodes.len() {
                        let extra = matrices.len() - joint_nodes.len();
                        repairs.push(format!(
                            "skins[{skin_index}] inverse bind ignored {extra} extra matrices"
                        ));
                        matrices.truncate(joint_nodes.len());
                    }
                    matrices
                }
                None => {
                    repairs.push(format!("skins[{skin_index}] inverse bind missing"));
                    vec![IDENTITY_BIND; joint_nodes.len()]
                }
            };
            let mut joints = Vec::with_capacity(joint_nodes.len());
            for (joint_index, &node_index) in joint_nodes.iter().enumerate() {
                let node = &nodes[node_index];
                let pose = node_trs(node)?;
                joints.push(Joint {
                    name: node
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    parent: joint_parent(&parent_of, &joint_nodes, node_index)?,
                    inverse_bind: inverse[joint_index],
                    translation: pose.translation,
                    rotation: pose.rotation,
                    scale: pose.scale,
                    ancestor: ancestor_matrix(nodes, &parent_of, &joint_nodes, node_index)?,
                    node: node_index,
                });
            }
            skins.push(Skin {
                name: skin.get("name").and_then(Value::as_str).map(str::to_string),
                joints,
                notes: repairs,
            });
        }
        Ok(skins)
    }

    fn clips(&self, skins: &[Skin]) -> Result<(Vec<Clip>, Vec<String>), LoadError> {
        let mut clips = Vec::new();
        let mut notes = Vec::new();
        let animations = list(self.doc, "animations");
        if skins.is_empty() {
            if !animations.is_empty() {
                notes.push("animations omitted because the file has no skin".to_string());
            }
            return Ok((clips, notes));
        }
        for (anim_index, anim) in animations.iter().enumerate() {
            let samplers = list(anim, "samplers");
            let name = anim
                .get("name")
                .and_then(Value::as_str)
                .map_or_else(|| format!("animation_{anim_index}"), str::to_string);
            let mut by_skin: Vec<Vec<Channel>> = (0..skins.len()).map(|_| Vec::new()).collect();
            for (channel_index, channel) in list(anim, "channels").iter().enumerate() {
                let sampler_index = usize_of(channel, "sampler")?;
                let sampler = samplers.get(sampler_index).ok_or(LoadError::Unrecognized)?;
                let target = channel.get("target").ok_or(LoadError::Unrecognized)?;
                let path_name = target
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or(LoadError::Unrecognized)?;
                let where_ = format!("animations[{anim_index}].channels[{channel_index}]");
                let Some(node) = opt_usize(target, "node")? else {
                    notes.push(format!("{where_} omitted missing target node"));
                    continue;
                };
                let Some(path) = channel_path(path_name) else {
                    notes.push(format!("{where_} omitted path {path_name}"));
                    continue;
                };
                let interpolation = match sampler
                    .get("interpolation")
                    .and_then(Value::as_str)
                    .unwrap_or("LINEAR")
                {
                    "LINEAR" => Interpolation::Linear,
                    "STEP" => Interpolation::Step,
                    other => {
                        notes.push(format!("{where_} omitted interpolation {other}"));
                        continue;
                    }
                };
                let Some((skin, joint)) = joint_in(skins, node) else {
                    notes.push(format!("{where_} omitted node {node} is not in a skin"));
                    continue;
                };
                let times = scalar_times(self, usize_of(sampler, "input")?)?;
                let values = match path {
                    ChannelPath::Translation | ChannelPath::Scale => {
                        flatten(self.floats::<3>(usize_of(sampler, "output")?)?)
                    }
                    ChannelPath::Rotation => {
                        flatten(self.floats::<4>(usize_of(sampler, "output")?)?)
                    }
                };
                let stride = path.stride();
                if times.is_empty() || values.len() != times.len() * stride {
                    return Err(LoadError::Unrecognized);
                }
                if times.iter().any(|time| !time.is_finite()) {
                    return Err(LoadError::Unrecognized);
                }
                if times
                    .windows(2)
                    .any(|pair| pair[1].total_cmp(&pair[0]) != std::cmp::Ordering::Greater)
                {
                    return Err(LoadError::Unrecognized);
                }
                let joint = u16::try_from(joint).map_err(|_| LoadError::Unrecognized)?;
                by_skin[skin].push(Channel {
                    joint,
                    path,
                    interpolation,
                    times,
                    values,
                });
            }
            for (skin, channels) in by_skin.into_iter().enumerate() {
                if channels.is_empty() {
                    continue;
                }
                let duration = channels
                    .iter()
                    .filter_map(|channel| channel.times.last().copied())
                    .fold(0.0_f32, f32::max);
                clips.push(Clip {
                    name: name.clone(),
                    duration,
                    skin,
                    animation: anim_index,
                    channels,
                });
            }
        }
        Ok((clips, notes))
    }
}

fn channel_path(name: &str) -> Option<ChannelPath> {
    match name {
        "translation" => Some(ChannelPath::Translation),
        "rotation" => Some(ChannelPath::Rotation),
        "scale" => Some(ChannelPath::Scale),
        _ => None,
    }
}

fn joint_parent(
    parent_of: &[Option<usize>],
    joint_nodes: &[usize],
    node: usize,
) -> Result<i32, LoadError> {
    let mut cursor = parent_of.get(node).copied().flatten();
    let mut guard = 0usize;
    while let Some(current) = cursor {
        if let Some(found) = joint_nodes.iter().position(|joint| *joint == current) {
            return i32::try_from(found).map_err(|_| LoadError::Unrecognized);
        }
        cursor = parent_of.get(current).copied().flatten();
        guard += 1;
        if guard > parent_of.len() {
            return Err(LoadError::Unrecognized);
        }
    }
    Ok(-1)
}

fn ancestor_matrix(
    nodes: &[Value],
    parent_of: &[Option<usize>],
    joint_nodes: &[usize],
    node: usize,
) -> Result<[f32; 16], LoadError> {
    let mut chain = Vec::new();
    let mut cursor = parent_of.get(node).copied().flatten();
    let mut guard = 0usize;
    while let Some(current) = cursor {
        if joint_nodes.contains(&current) {
            break;
        }
        chain.push(local_matrix(
            nodes.get(current).ok_or(LoadError::Unrecognized)?,
        )?);
        cursor = parent_of.get(current).copied().flatten();
        guard += 1;
        if guard > nodes.len() {
            return Err(LoadError::Unrecognized);
        }
    }
    let mut composed = IDENTITY;
    for local in chain.iter().rev() {
        composed = mul(&composed, local);
    }
    Ok(composed)
}

fn joint_in(skins: &[Skin], node: usize) -> Option<(usize, usize)> {
    for (skin_index, skin) in skins.iter().enumerate() {
        if let Some(joint) = skin.joints.iter().position(|joint| joint.node == node) {
            return Some((skin_index, joint));
        }
    }
    None
}

fn scalar_times(reader: &Reader<'_>, accessor: usize) -> Result<Vec<f32>, LoadError> {
    let rows: Vec<[f32; 1]> = reader.floats(accessor)?;
    Ok(rows.into_iter().map(|row| row[0]).collect())
}

fn flatten<const N: usize>(rows: Vec<[f32; N]>) -> Vec<f32> {
    rows.into_iter().flatten().collect()
}

struct NodeTrs {
    translation: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
}

fn node_trs(node: &Value) -> Result<NodeTrs, LoadError> {
    if node.get("matrix").is_some() {
        return Ok(trs_from_matrix(&floats(node, "matrix", IDENTITY)?));
    }
    Ok(NodeTrs {
        translation: floats(node, "translation", [0.0; 3])?,
        rotation: floats(node, "rotation", [0.0, 0.0, 0.0, 1.0])?,
        scale: floats(node, "scale", [1.0; 3])?,
    })
}

fn trs_from_matrix(m: &[f32; 16]) -> NodeTrs {
    let column = |c: usize| [m[c * 4], m[c * 4 + 1], m[c * 4 + 2]];
    let length = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let c0 = column(0);
    let c1 = column(1);
    let c2 = column(2);
    let mut scale_x = length(c0);
    let scale_y = length(c1);
    let scale_z = length(c2);
    let cross = [
        c1[1] * c2[2] - c1[2] * c2[1],
        c1[2] * c2[0] - c1[0] * c2[2],
        c1[0] * c2[1] - c1[1] * c2[0],
    ];
    let det = c0[0] * cross[0] + c0[1] * cross[1] + c0[2] * cross[2];
    if det < 0.0 {
        scale_x = -scale_x;
    }
    let inv = |scale: f32| {
        if scale.abs() > 1.0e-8 {
            1.0 / scale
        } else {
            0.0
        }
    };
    let basis = |column: [f32; 3], scale: f32| {
        let scale = inv(scale);
        [column[0] * scale, column[1] * scale, column[2] * scale]
    };
    let rotation = quat_from_basis(basis(c0, scale_x), basis(c1, scale_y), basis(c2, scale_z));
    NodeTrs {
        translation: [m[12], m[13], m[14]],
        rotation,
        scale: [scale_x, scale_y, scale_z],
    }
}

fn quat_from_basis(c0: [f32; 3], c1: [f32; 3], c2: [f32; 3]) -> [f32; 4] {
    let trace = c0[0] + c1[1] + c2[2];
    let (x, y, z, w) = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        let inv = 1.0 / s;
        (
            (c1[2] - c2[1]) * inv,
            (c2[0] - c0[2]) * inv,
            (c0[1] - c1[0]) * inv,
            0.25 * s,
        )
    } else if c0[0] > c1[1] && c0[0] > c2[2] {
        let s = (1.0 + c0[0] - c1[1] - c2[2]).sqrt() * 2.0;
        let inv = 1.0 / s;
        (
            0.25 * s,
            (c0[1] + c1[0]) * inv,
            (c2[0] + c0[2]) * inv,
            (c1[2] - c2[1]) * inv,
        )
    } else if c1[1] > c2[2] {
        let s = (1.0 + c1[1] - c0[0] - c2[2]).sqrt() * 2.0;
        let inv = 1.0 / s;
        (
            (c0[1] + c1[0]) * inv,
            0.25 * s,
            (c1[2] + c2[1]) * inv,
            (c2[0] - c0[2]) * inv,
        )
    } else {
        let s = (1.0 + c2[2] - c0[0] - c1[1]).sqrt() * 2.0;
        let inv = 1.0 / s;
        (
            (c2[0] + c0[2]) * inv,
            (c1[2] + c2[1]) * inv,
            0.25 * s,
            (c0[1] - c1[0]) * inv,
        )
    };
    let length = (x * x + y * y + z * z + w * w).sqrt();
    if length > 0.0 {
        [x / length, y / length, z / length, w / length]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Unweld so every triangle has its own corners, with the face normal.
fn flat_shaded(p: Primitive) -> Primitive {
    let mut out = Primitive {
        material: p.material,
        texcoord_sets: vec![Vec::new(); p.texcoord_sets.len()],
        ..Primitive::default()
    };
    for tri in p.indices.chunks_exact(3) {
        let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| p.positions[i as usize]);
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let n = if len > 0.0 {
            n.map(|x| x / len)
        } else {
            [0.0, 1.0, 0.0]
        };
        for &i in tri {
            out.indices.push(out.positions.len() as u32);
            out.positions.push(p.positions[i as usize]);
            out.normals.push(n);
            if !p.colors.is_empty() {
                out.colors.push(p.colors[usize::try_from(i).unwrap_or(0)]);
            }
            if !p.texcoords.is_empty() {
                out.texcoords.push(p.texcoords[i as usize]);
            }
            for (set_index, set) in p.texcoord_sets.iter().enumerate() {
                if !set.is_empty() {
                    out.texcoord_sets[set_index].push(set[i as usize]);
                }
            }
            if !p.tangents.is_empty() {
                out.tangents.push(p.tangents[i as usize]);
            }
            if !p.joints.is_empty() {
                let slot = usize::try_from(i).unwrap_or(0);
                out.joints.push(p.joints[slot]);
                out.weights.push(p.weights[slot]);
            }
        }
    }
    out
}

fn component_size(ctype: usize) -> Result<usize, LoadError> {
    match ctype {
        5120 | 5121 => Ok(1),
        5122 | 5123 => Ok(2),
        5125 | 5126 => Ok(4),
        _ => Err(LoadError::Unrecognized),
    }
}

fn component(data: &[u8], at: usize, ctype: usize, normalized: bool) -> Result<f64, LoadError> {
    let b = data
        .get(at..at + component_size(ctype)?)
        .ok_or(LoadError::Truncated)?;
    Ok(match ctype {
        5120 => {
            let v = b[0] as i8 as f64;
            if normalized {
                (v / 127.0).max(-1.0)
            } else {
                v
            }
        }
        5121 => {
            let v = b[0] as f64;
            if normalized {
                v / 255.0
            } else {
                v
            }
        }
        5122 => {
            let v = i16::from_le_bytes([b[0], b[1]]) as f64;
            if normalized {
                (v / 32767.0).max(-1.0)
            } else {
                v
            }
        }
        5123 => {
            let v = u16::from_le_bytes([b[0], b[1]]) as f64;
            if normalized {
                v / 65535.0
            } else {
                v
            }
        }
        5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
    })
}
