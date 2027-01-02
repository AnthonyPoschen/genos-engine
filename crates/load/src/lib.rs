#![expect(
    clippy::missing_errors_doc,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

//! Load images, textures, meshes, animations, audio samples, and fonts.
//!
//! Decoders read bytes. They do not open a window, an audio device, or a socket.
//! [`FileSource`] and [`MemorySource`] share one decode path.

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub mod page_file;
mod adpcm;
mod bin;
mod cache;
mod cluster_dag;
mod cluster_stream;
mod cooked;
mod cooked_material;
mod emitters;
mod error;
mod gltf;
mod gskin;
mod import;
mod inflate;
mod jpeg;
mod lod;
mod material;
mod mesh;
mod mips;
mod pages;
mod png;
pub mod runtime_model;
pub mod runtime_scene;
mod sha256;
mod shade;
mod shade_mean;
mod sidecar;
mod object_lods;
pub use object_lods::{ObjectLevels, ObjectTemplate, load_object_levels};
mod skin;
mod source;
mod stream;
mod texture;
mod ttf;
mod vram;
mod wav;

pub use adpcm::{
    audio_cook_fallbacks, cook_ima, load_audio, parse_cooked, resident_clip, CookedAudio, ImaCursor,
};
pub use cache::{object_path, store_import, store_object, write_atomic};
pub use cluster_dag::{
    AssemblyPartRef, BackfaceCone, BoundingSphere, ClusterBvhNode, ClusterDag, ClusterGroup,
    ClusterHeader, ClusterLimits, ClusterPage, CookedWindBone, LIMITS_128_128, LIMITS_64_128,
    LIMITS_64_64,
};
pub use cluster_stream::{
    ClusterStreamBudget, ClusterStreamPool, ClusterStreamSnapshot, ClusterStreamStats, GroupDeps,
    PageKey, PageRequest, UploadOutcome, UploadTask,
};
pub use cooked::{
    cooked_path, decode_geometry, decode_images, textures_path, CookedError, CookedGeometry,
    CookedImage, CookedImages, Package, GCOOK_VERSION,
};
pub use cooked_material::{
    decode_materials, encode_materials, load_covered, load_covered_or_source, materials_path,
    CookedMaterials, CoveredAsset, CoveredFallback, PrimitiveShade, MATERIAL_MAGIC,
    MATERIAL_VERSION,
};
pub use emitters::{
    double_count, furnace_wall, material_flag_needs_value, settled_wall, should_promote, Enclosure,
    Anisotropy, MaterialSettings, PromoteBudget, PromotePreset, SettingEnv, TextureQuality, CELL_EDGE_M,
};
pub use error::LoadError;
pub use gltf::{
    gltf_buffer_uris, gltf_external_uris,
    image_spaces, transform_point, AlphaMode, GltfMesh, GltfScene, LoadPhases, MeshInstance,
    PbrMaterial, Primitive, Sampler, TextureSlot,
};
pub use gskin::{
    decode_skin, encode_skin, skin_path, DecodedSkin, EncodedSkin, SkinCook, SkinPrimitive,
    GSKIN_MAGIC, GSKIN_VERSION,
};
pub use import::{import_bytes, import_file, ImportDoc, Note, Support};
pub use lod::{
    max_axis_scale, nearest_view_depth, screen_error_px, select_lod, view_for_instance,
    LodInstance, LodView, MeshLod, LOD_BIAS_LOW, LOD_ERROR_PX_HIGH, LOD_ERROR_PX_LOW,
    LOD_ERROR_PX_MED, LOD_HYSTERESIS,
};
pub use material::Material;
pub use mesh::{Mesh, Triangle};
pub use mips::{mip_chain, normal_from_bytes, Mip, MipSpace};
pub use pages::{mib_f32, miss_colour, HotReload, MaterialWatch};
pub use png::{encode_rgb, Image};
pub use sha256::{hex, sha256, AssetId, Sha256};
pub use shade::{shade_sets, shade_uv, ShadeSample};
pub use shade_mean::primitive_shades;
pub use sidecar::{
    load_sidecar_gcook, lookup_sidecar_dag, model_path, primitive_dag_key, register_sidecar_dag,
    sidecar_path_for, SidecarLease,
};
pub use skin::{
    joint_index, pack_influences, rest_model, sample_channel, sample_clip, Channel, ChannelPath,
    Clip, InfluenceFlags, Interpolation, Joint, PackedInfluences, Skin, IDENTITY_BIND,
};
pub use source::{ByteSource, FileSource, MemorySource};
pub use stream::{
    gate_rows, texel_rho, wanted_mip, BusMeter, Derivatives, GateRows, PendingCopy, Sampled,
    Streamer, TextureView, DEFAULT_DWELL, EVICT_LEVELS, EVICT_PER_FRAME,
};
pub use texture::{MapClip, MapFrame, Rect, Texture, TextureMap};
pub use ttf::{Font, Glyph, OutlinePoint};
pub use vram::{
    headroom_bytes, is_device_oom, retry_device_alloc, AllocError, Budget as VramBudget, Headroom,
    HeapSlice, DEFAULT_HEADROOM_FLOOR_MB, DEFAULT_HEADROOM_PERCENT, DEVICE_OOM,
    FALLBACK_HEAP_DIVISOR,
};
pub use wav::Pcm;

fn read(source: &dyn ByteSource) -> Result<Vec<u8>, LoadError> {
    source.read_bytes()
}

/// Decode a glTF 2.0 scene (`.gltf` or `.glb`). `resolve` reads a URI relative
/// to the file (external buffers and images); `data:` URIs never reach it.
pub fn load_gltf(
    source: &dyn ByteSource,
    resolve: &dyn Fn(&str) -> Result<Vec<u8>, LoadError>,
) -> Result<GltfScene, LoadError> {
    gltf::decode_gltf(&read(source)?, resolve)
}

pub type ModelObserver = Box<dyn Fn(&std::path::Path) + Send + Sync>;

static MODEL_OBSERVER: std::sync::RwLock<Option<ModelObserver>> = std::sync::RwLock::new(None);

/// Observe successful file loads across scene and streaming threads.
/// The callback runs on the loader thread and must not reenter the loader.
pub fn set_model_observer(observer: Option<ModelObserver>) {
    *MODEL_OBSERVER.write().unwrap_or_else(std::sync::PoisonError::into_inner) = observer;
}

fn notify_model_loaded(path: &std::path::Path) {
    if let Some(observer) = MODEL_OBSERVER.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
        observer(path);
    }
}

/// Decode a glTF 2.0 file; relative URIs are read from the file's directory.
/// When a verified `<file>.gcook` sits beside `path`, registers its
/// per-primitive Nanite [`ClusterDag`]s for automatic streaming. A GCR4 file
/// can supply the entire scene if the source file is absent.
pub fn load_gltf_file(path: impl AsRef<std::path::Path>) -> Result<GltfScene, LoadError> {
    load_model(path.as_ref(), None)
}

/// Load a model without registering its cooked geometry globally.
/// Call [`SidecarLease::with_dags`] around the renderer import.
pub fn load_gltf_file_scoped(
    path: impl AsRef<std::path::Path>,
) -> Result<(GltfScene, SidecarLease), LoadError> {
    let mut lease = SidecarLease::default();
    let scene = load_model(path.as_ref(), Some(&mut lease))?;
    Ok((scene, lease))
}

fn load_model(
    path: &std::path::Path,
    lease: Option<&mut SidecarLease>,
) -> Result<GltfScene, LoadError> {
    let resolved = model_path(path);
    if resolved.extension().is_some_and(|e| e.eq_ignore_ascii_case("gcook")) {
        return sidecar::load_runtime(&resolved, lease);
    }
    let dir = path
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    let bytes = read(&FileSource::new(path))?;
    let scene = gltf::decode_gltf(&bytes, &|uri| {
        FileSource::new(dir.join(uri)).read_bytes()
    })?;
    sidecar::load_sidecar(path, &bytes, &scene, lease);
    notify_model_loaded(path);
    Ok(scene)
}

/// Decode a PNG or a JPEG into an RGBA8 image. The format comes from the bytes.
pub fn load_image(source: &dyn ByteSource) -> Result<Image, LoadError> {
    decode_image(&read(source)?)
}

/// [`load_gltf_file`] that adds each load phase's wall time to `phases`.
pub fn load_gltf_file_phased(
    path: impl AsRef<std::path::Path>,
    phases: &mut LoadPhases,
) -> Result<GltfScene, LoadError> {
    let path = path.as_ref();
    let resolved = model_path(path);
    if resolved.extension().is_some_and(|e| e.eq_ignore_ascii_case("gcook")) {
        let start = std::time::Instant::now();
        let scene = sidecar::load_runtime(&resolved, None);
        phases.import += start.elapsed();
        return scene;
    }
    let dir = path
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    let start = std::time::Instant::now();
    let bytes = read(&FileSource::new(path))?;
    phases.import += start.elapsed();
    let scene = gltf::decode_gltf_phased(
        &bytes,
        &|uri| FileSource::new(dir.join(uri)).read_bytes(),
        phases,
    )?;
    let _ = sidecar::load_sidecar_gcook(path, &bytes, &scene);
    notify_model_loaded(path);
    Ok(scene)
}

/// Decode PNG or JPEG bytes into an RGBA8 image.
pub fn decode_image(bytes: &[u8]) -> Result<Image, LoadError> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        jpeg::decode_jpeg(bytes)
    } else {
        png::decode_png(bytes)
    }
}

/// Decode a PNG or a JPEG and keep `name` as the texture's reference.
pub fn load_texture(source: &dyn ByteSource, name: &str) -> Result<Texture, LoadError> {
    if name.is_empty() {
        return Err(LoadError::Unrecognized);
    }
    Ok(Texture {
        name: name.to_string(),
        image: load_image(source)?,
    })
}

/// Decode one image and a texture-map description.
pub fn load_texture_map(
    image: &dyn ByteSource,
    description: &dyn ByteSource,
) -> Result<TextureMap, LoadError> {
    let image = load_image(image)?;
    texture::decode_map(image, &read(description)?)
}

/// Decode a Wavefront OBJ into triangles.
pub fn load_mesh(source: &dyn ByteSource) -> Result<Mesh, LoadError> {
    mesh::decode_obj(&read(source)?)
}

/// Decode a text material description.
pub fn load_material(source: &dyn ByteSource) -> Result<Material, LoadError> {
    material::decode_material(&read(source)?)
}

/// Decode a 16-bit PCM WAV.
pub fn load_pcm(source: &dyn ByteSource) -> Result<Pcm, LoadError> {
    wav::decode_wav(&read(source)?)
}

/// Decode a TrueType font.
pub fn load_font(source: &dyn ByteSource) -> Result<Font, LoadError> {
    ttf::decode_font(&read(source)?)
}
