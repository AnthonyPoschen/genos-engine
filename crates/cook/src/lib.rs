//! The offline cook (ADR 0020, docs/systems/assets/plan.md step 7).
//!
//! `cook` turns an [`ImportDoc`] into a [`Cooked`] record: the scene triangles
//! and instances, plus the existing `.gbake` key per mesh from
//! `genos_bake::load_or_bake`. The cook builds no SDF of its own.
//!
//! Each mesh also gets the geometry-LOD stage 1 chain: four levels from
//! `meshopt_simplify` (100/50/25/12.5 %), object-space error in metres.
//!
//! The record is a `.gcook` file named by the source `AssetId`. Its header lists
//! every input hash and the settings hash, so an unchanged input is skipped
//! without decoding it. A SHA-256 trailer covers the whole file, so a load that
//! returns a record has checked it. The cook also writes a `.gmat` material
//! record. A manifest line with `mat=` can be loaded without the source file.
//! The draw still reads materials from the source until a later change.

mod cluster_dag;
mod format;
pub mod ktx2;
mod lod;
mod lod_check;
mod package;
mod parallel;
mod texture;

use std::path::{Path, PathBuf};

use genos_bake::{load_or_bake, BakeMesh, BakeSettings};
use genos_load::{
    decode_materials, decode_skin, encode_materials, encode_skin, hex, materials_path,
    primitive_shades, sha256, skin_path, ByteSource, ClusterDag, ClusterLimits, GltfMesh,
    ImportDoc, LoadError, MeshInstance, Sha256, SkinCook, SkinPrimitive,
};

pub use cluster_dag::{
    build_cluster_dag, build_primitive_cluster_dag, STREAM_PAGE_TARGET_BYTES,
};
pub use format::{decode, encode, Input, FORMAT_VERSION, MAGIC};
pub use lod::{
    lod_chain, lod_cover_budget_hits, LOD_COUNT, LOD_COVER_QUERY_BUDGET, LOD_COVER_STOP_M,
    LOD_RATIOS, LOD_TARGET_ERROR_M,
};
pub use lod_check::check_sidecar_lods;
pub use package::{manifest, package, package_files, Manifest, PackageFile};
pub use parallel::{map_by_cost, Threads};
pub use texture::{
    cook_textures, cook_textures_file, cook_textures_with, decode_textures, encode_image,
    encode_textures, load_textures, texture_settings_hash, textures_path, CookedTexture,
    CookedTextures, TEXTURE_MAGIC, TEXTURE_VERSION,
};

/// One cooked mesh: the glTF primitives as imported, the bake key, and the LOD chain.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedMesh {
    /// Level 0. The draw path still reads this until a later stage selects a level.
    pub mesh: GltfMesh,
    /// `BakeMesh::content_key` for the cook's bake settings.
    pub bake_key: u64,
    /// Four levels. Level 0 matches `mesh` and its error is 0.
    pub lods: Vec<genos_load::MeshLod>,
}

/// A cooked source file.
#[derive(Clone, Debug, PartialEq)]
pub struct Cooked {
    pub asset_id: [u8; 32],
    /// [`settings_hash`] of the settings this record was cooked with.
    pub settings: [u8; 32],
    /// Every file the cook read, the source first.
    pub inputs: Vec<Input>,
    pub meshes: Vec<CookedMesh>,
    pub instances: Vec<MeshInstance>,
    /// Import notes the runtime does not use, one line each.
    pub unsupported: Vec<String>,
    /// One Nanite Cluster DAG per mesh, parallel to [`Self::meshes`].
    pub cluster_dags: Vec<ClusterDag>,
}

/// Why a cook or a cooked load failed.
#[derive(Debug)]
pub enum CookError {
    Load(LoadError),
    /// The import kept the file and has no drawable scene (an unsupported required extension).
    NoScene,
    Bake(genos_bake::BakeError),
    Io(std::io::Error),
    /// The `.gcook` bytes are not a record of this version, or its hash does not match.
    Corrupt(&'static str),
    /// A `gsrc` directory did not read.
    Source(String),
}

impl std::fmt::Display for CookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(e) => write!(f, "import: {e}"),
            Self::NoScene => f.write_str("import has no drawable scene"),
            Self::Bake(e) => write!(f, "bake: {e}"),
            Self::Io(e) => write!(f, "io: {e}"),
            Self::Corrupt(why) => write!(f, "corrupt .gcook: {why}"),
            Self::Source(why) => write!(f, "source: {why}"),
        }
    }
}

impl std::error::Error for CookError {}

impl From<LoadError> for CookError {
    fn from(e: LoadError) -> Self {
        Self::Load(e)
    }
}

impl From<std::io::Error> for CookError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// SHA-256 of the format version and every bake setting that changes the result.
/// The cache mode and path are not part of it.
#[must_use]
pub fn settings_hash(s: &BakeSettings) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(&FORMAT_VERSION.to_le_bytes());
    lod::stamp_settings(&mut h);
    cluster_dag::stamp_settings(&mut h);
    for v in [s.voxels_per_side, s.voxel_min, s.voxel_max, s.card_texel] {
        h.update(&v.to_bits().to_le_bytes());
    }
    h.update(&s.card_max_texels.to_le_bytes());
    h.finish()
}

/// Cook an import on every core. Each mesh goes through `load_or_bake`, so the
/// bake cache is filled or reused.
///
/// # Errors
///
/// No scene, or a bake that fails, is an error.
pub fn cook(doc: &ImportDoc, settings: &BakeSettings) -> Result<Cooked, CookError> {
    cook_with(doc, settings, Threads::all())
}

/// [`cook`] with the meshes spread over `threads`, largest first. The record is
/// the same for any thread count.
///
/// # Errors
///
/// No scene, or a bake that fails, is an error.
pub fn cook_with(
    doc: &ImportDoc,
    settings: &BakeSettings,
    threads: Threads,
) -> Result<Cooked, CookError> {
    let scene = doc.scene.as_ref().ok_or(CookError::NoScene)?;
    let indices: Vec<usize> = (0..scene.meshes.len()).collect();
    let cooked_meshes = map_by_cost(
        &indices,
        threads,
        |&i| {
            scene.meshes[i]
                .primitives
                .iter()
                .map(|p| p.indices.len())
                .sum()
        },
        |&i| {
            let baked =
                load_or_bake(&BakeMesh::from_gltf(scene, i), settings).map_err(CookError::Bake)?;
            let mesh = scene.meshes[i].clone();
            let dag = build_cluster_dag(&mesh, ClusterLimits::default());
            let cooked = CookedMesh {
                lods: lod::lod_chain(&mesh),
                mesh,
                bake_key: baked.key,
            };
            Ok((cooked, dag))
        },
    )
    .into_iter()
    .collect::<Result<Vec<_>, CookError>>()?;
    let (meshes, cluster_dags): (Vec<_>, Vec<_>) = cooked_meshes.into_iter().unzip();
    Ok(Cooked {
        asset_id: doc.asset_id,
        settings: settings_hash(settings),
        inputs: inputs_of(doc),
        meshes,
        instances: scene.instances.clone(),
        unsupported: doc
            .notes
            .iter()
            .filter(|n| n.support == genos_load::Support::LoadedUnsupported)
            .map(ToString::to_string)
            .collect(),
        cluster_dags,
    })
}

/// Where the record for a source lives under a cook directory.
#[must_use]
pub fn cooked_path(out: &Path, asset_id: &[u8; 32]) -> PathBuf {
    out.join("cooked").join(format!("{}.gcook", hex(asset_id)))
}

/// What [`cook_file`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Cooked,
    UpToDate,
}

/// Cook a glTF file into `out`, unless the record there already matches every
/// input hash and the settings. The up-to-date check reads and hashes the
/// inputs; it does not decode them.
///
/// # Errors
///
/// A source that does not import, a failed bake, or a failed write.
pub fn cook_file(
    source: &Path,
    out: &Path,
    settings: &BakeSettings,
) -> Result<(Outcome, PathBuf), CookError> {
    Ok(cook_asset(source, out, settings, false, Threads::all())?.record)
}

/// What [`cook_asset`] did with each record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetCook {
    /// The `.gcook`.
    pub record: (Outcome, PathBuf),
    /// The `.gtex`, when textures were asked for.
    pub textures: Option<(Outcome, PathBuf)>,
    /// The `.gmat`. A fresh geometry cook rewrites it, because a changed input
    /// can change a shade. Bake settings alone do not.
    pub materials: (Outcome, PathBuf),
    /// The `.gskin`, when the source has a skin.
    pub skin: Option<(Outcome, PathBuf)>,
}

/// Cook a glTF file's `.gcook` and, with `textures`, its `.gtex`. Each record
/// follows the up-to-date rule of [`cook_file`] and [`cook_textures_file`].
/// The source is imported once, and only when a record is stale. With more
/// than one thread the bake and the texture encode run side by side.
///
/// # Errors
///
/// A source that does not import, a failed bake, or a failed write.
pub fn cook_asset(
    source: &Path,
    out: &Path,
    settings: &BakeSettings,
    textures: bool,
    threads: Threads,
) -> Result<AssetCook, CookError> {
    let bytes = std::fs::read(source).map_err(|_| LoadError::NotFound {
        path: source.to_path_buf(),
    })?;
    let dir = source.parent().unwrap_or(Path::new("."));
    cook_imported(&bytes, dir, out, settings, textures, threads, || {
        genos_load::import_bytes(&bytes, &|uri| {
            genos_load::FileSource::new(dir.join(uri)).read_bytes()
        })
        .map_err(CookError::Load)
    })
}

/// Cook a `gsrc` directory. The manifest is the source of record. Textures and,
/// when the asset has a rig, the skin record are always written.
///
/// # Errors
///
/// The directory does not read, a bake fails, or a write fails.
pub fn cook_source(
    dir: &Path,
    out: &Path,
    settings: &BakeSettings,
    threads: Threads,
) -> Result<AssetCook, CookError> {
    let bytes = std::fs::read(dir.join("asset.gsrc"))?;
    cook_imported(&bytes, dir, out, settings, true, threads, || {
        let asset =
            genos_source::read_dir(dir).map_err(|err| CookError::Source(err.to_string()))?;
        genos_source::to_import(&asset).map_err(|err| CookError::Source(err.to_string()))
    })
}

fn cook_imported(
    bytes: &[u8],
    dir: &Path,
    out: &Path,
    settings: &BakeSettings,
    textures: bool,
    threads: Threads,
    load: impl FnOnce() -> Result<ImportDoc, CookError>,
) -> Result<AssetCook, CookError> {
    let id = sha256(bytes);
    let path = cooked_path(out, &id);
    let tex_path = textures_path(out, &id);
    let mat_path = materials_path(out, &id);
    let skin_file = skin_path(out, &id);
    let mesh_fresh =
        std::fs::read(&path).is_ok_and(|existing| up_to_date(&existing, bytes, dir, settings));
    let tex_fresh = !textures || texture::textures_fresh(&tex_path, bytes, dir);
    let mat_fresh = materials_fresh(&mat_path, &id);
    // A shade follows the source inputs. Bake settings change `.gcook` only.
    let mesh_inputs = mesh_inputs_match(&path, bytes, dir);
    let skin_bytes = std::fs::read(&skin_file).ok();
    let skin_fresh = skin_bytes
        .as_deref()
        .is_some_and(|existing| skin_up_to_date(existing, bytes, dir, settings));
    let outcome = |fresh: bool| {
        if fresh {
            Outcome::UpToDate
        } else {
            Outcome::Cooked
        }
    };
    let mut result = AssetCook {
        record: (outcome(mesh_fresh), path.clone()),
        textures: textures.then(|| (outcome(tex_fresh), tex_path.clone())),
        materials: (outcome(mat_fresh && mesh_inputs), mat_path.clone()),
        skin: skin_bytes
            .is_some()
            .then(|| (outcome(skin_fresh), skin_file.clone())),
    };
    // A rigid source has no skin file. A source that names a rig or a glTF
    // skin must rewrite a missing `.gskin` even when the mesh is current.
    let missing_skin_is_rigid = skin_bytes.is_none() && !source_may_have_skin(bytes);
    if mesh_fresh && tex_fresh && mat_fresh && mesh_inputs && (skin_fresh || missing_skin_is_rigid)
    {
        return Ok(result);
    }
    let doc = load()?;
    let write_mesh = || -> Result<(), CookError> {
        if !mesh_fresh {
            let cooked = cook_with(&doc, settings, threads)?;
            genos_load::store_import(out, &doc)?;
            genos_load::write_atomic(&path, &encode(&cooked))?;
        }
        Ok(())
    };
    let write_tex = || -> Result<(), CookError> {
        if !tex_fresh {
            let t = cook_textures_with(&doc, threads)?;
            genos_load::write_atomic(&tex_path, &encode_textures(&t))?;
        }
        Ok(())
    };
    let write_skin = || -> Result<Option<(Outcome, PathBuf)>, CookError> {
        let Some(scene) = doc.scene.as_ref() else {
            return Ok(None);
        };
        if scene.skins.is_empty() {
            return Ok(None);
        }
        let encoded = encode_skin(&skin_of(&doc, settings)?).map_err(skin_error)?;
        genos_load::write_atomic(&skin_file, &encoded.bytes)?;
        Ok(Some((Outcome::Cooked, skin_file.clone())))
    };
    if threads.get() > 1 && !mesh_fresh && !tex_fresh {
        std::thread::scope(|scope| {
            let tex = scope.spawn(write_tex);
            let mesh = write_mesh();
            tex.join()
                .map_err(|_| CookError::Corrupt("texture encode panicked"))??;
            mesh
        })?;
    } else {
        write_mesh()?;
        write_tex()?;
    }
    if !skin_fresh {
        result.skin = write_skin()?;
        if result.skin.is_none() {
            let _ = std::fs::remove_file(&skin_file);
        }
    }
    if !mat_fresh || !mesh_inputs {
        write_materials(&doc, &id, &mat_path)?;
    }
    Ok(result)
}

fn mesh_inputs_match(path: &Path, source: &[u8], dir: &Path) -> bool {
    std::fs::read(path).is_ok_and(|existing| {
        format::decode_header(&existing)
            .is_ok_and(|header| inputs_match(&header.inputs, source, dir))
    })
}

fn materials_fresh(path: &Path, asset_id: &[u8; 32]) -> bool {
    std::fs::read(path).is_ok_and(|bytes| {
        decode_materials(&bytes).is_ok_and(|decoded| decoded.asset_id == *asset_id)
    })
}

fn write_materials(doc: &ImportDoc, asset_id: &[u8; 32], path: &Path) -> Result<(), CookError> {
    let scene = doc.scene.as_ref().ok_or(CookError::NoScene)?;
    let record = genos_load::CookedMaterials {
        asset_id: *asset_id,
        image_size: scene
            .images
            .iter()
            .map(|image| [image.width, image.height])
            .collect(),
        materials: scene.materials.clone(),
        primitive_shade: primitive_shades(scene),
    };
    let bytes = encode_materials(&record).map_err(skin_error)?;
    genos_load::write_atomic(path, &bytes)?;
    Ok(())
}

fn skin_error(err: genos_load::CookedError) -> CookError {
    match err {
        genos_load::CookedError::Corrupt(why) => CookError::Corrupt(why),
        genos_load::CookedError::Io(err) => CookError::Io(err),
    }
}

fn skin_of(doc: &ImportDoc, settings: &BakeSettings) -> Result<SkinCook, CookError> {
    let scene = doc.scene.as_ref().ok_or(CookError::NoScene)?;
    let mut primitives = Vec::new();
    let mut primitive_mesh = Vec::new();
    for (mesh_index, mesh) in scene.meshes.iter().enumerate() {
        for primitive in &mesh.primitives {
            primitives.push(SkinPrimitive {
                joints: primitive.joints.clone(),
                weights: primitive.weights.clone(),
            });
            primitive_mesh.push(mesh_index);
        }
    }
    let mut mesh_skin = vec![None; scene.meshes.len()];
    for instance in &scene.instances {
        if instance.skin.is_some() && mesh_skin.get(instance.mesh) == Some(&None) {
            mesh_skin[instance.mesh] = instance.skin;
        }
    }
    Ok(SkinCook {
        asset_id: doc.asset_id,
        settings: settings_hash(settings),
        inputs: inputs_of(doc)
            .into_iter()
            .map(|input| (input.uri, input.hash))
            .collect(),
        skins: scene.skins.clone(),
        clips: scene.clips.clone(),
        instance_skins: scene
            .instances
            .iter()
            .map(|instance| instance.skin)
            .collect(),
        mesh_skin,
        primitives,
        primitive_mesh,
        notes: scene.skin_notes.clone(),
    })
}

fn skin_up_to_date(existing: &[u8], source: &[u8], dir: &Path, settings: &BakeSettings) -> bool {
    let Ok(decoded) = decode_skin(existing) else {
        return false;
    };
    if decoded.asset_id != sha256(source) || decoded.settings != settings_hash(settings) {
        return false;
    }
    let inputs = decoded
        .inputs
        .into_iter()
        .map(|(uri, hash)| Input { uri, hash })
        .collect::<Vec<_>>();
    inputs_match(&inputs, source, dir)
}

/// A `gsrc` manifest names a rig, or the source bytes contain a glTF `"skins"` key.
///
/// A rigid source takes the fresh-mesh path when `.gskin` is absent. A source
/// that may have a skin does not, so a deleted skin file is written again.
fn source_may_have_skin(bytes: &[u8]) -> bool {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if text.starts_with("gsrc ") {
            return text.lines().any(|line| line.starts_with("rig "));
        }
    }
    bytes.windows(7).any(|window| window == b"\"skins\"")
}

fn up_to_date(existing: &[u8], source: &[u8], dir: &Path, settings: &BakeSettings) -> bool {
    let Ok(header) = format::decode_header(existing) else {
        return false;
    };
    header.settings == settings_hash(settings) && inputs_match(&header.inputs, source, dir)
}

/// The source and every external it read, with their hashes.
pub(crate) fn inputs_of(doc: &ImportDoc) -> Vec<Input> {
    let mut inputs = vec![Input {
        uri: String::new(),
        hash: doc.asset_id,
    }];
    inputs.extend(doc.externals.iter().map(|(uri, bytes)| Input {
        uri: uri.clone(),
        hash: sha256(bytes),
    }));
    inputs
}

/// Every recorded input still hashes the same. Reads files; decodes nothing.
pub(crate) fn inputs_match(inputs: &[Input], source: &[u8], dir: &Path) -> bool {
    inputs.iter().all(|input| {
        if input.uri.is_empty() {
            sha256(source) == input.hash
        } else {
            std::fs::read(dir.join(&input.uri)).is_ok_and(|bytes| sha256(&bytes) == input.hash)
        }
    })
}

/// Read and check a `.gcook`: magic, version and the SHA-256 trailer.
///
/// # Errors
///
/// A read failure or a record that does not check.
pub fn load_cooked(path: &Path) -> Result<Cooked, CookError> {
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(genos_load::runtime_model::MAGIC) {
        return decode(&geometry(&bytes)?);
    }
    decode(&bytes)
}

/// Settings hash for per-primitive sidecar `.gcook` v3 Nanite Cluster DAG records.
#[must_use]
pub fn sidecar_settings_hash() -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(&FORMAT_VERSION.to_le_bytes());
    cluster_dag::stamp_settings(&mut h);
    h.update(b"sidecar-prim-dag-v1-bvh1");
    h.finish()
}

/// Files to watch in addition to the model and its generated sidecar.
///
/// # Errors
/// Returns an error if the source cannot be read or its URI list cannot be parsed.
pub fn sidecar_dependencies(source: &Path) -> Result<Vec<PathBuf>, CookError> {
    dependencies(source, genos_load::gltf_external_uris)
}

/// Return external buffers that can be omitted from a cooked release.
///
/// # Errors
/// Returns an error for an unreadable or malformed model.
pub fn sidecar_buffers(source: &Path) -> Result<Vec<PathBuf>, CookError> {
    dependencies(source, genos_load::gltf_buffer_uris)
}

fn dependencies(source: &Path, list: fn(&[u8]) -> Result<Vec<String>, LoadError>) -> Result<Vec<PathBuf>, CookError> {
    use std::io::Read;
    // A GLB starts with a 12-byte header and the JSON chunk. The binary
    // payload can be hundreds of MiB and contains no dependency names.
    let mut file = std::fs::File::open(source)?;
    let mut bytes = Vec::new();
    file.by_ref().take(20).read_to_end(&mut bytes)?;
    if let Some(header) = bytes.get(..20).filter(|h| h.starts_with(b"glTF") && &h[16..] == b"JSON") {
        let length = u32::from_le_bytes([header[12], header[13], header[14], header[15]]);
        file.take(u64::from(length)).read_to_end(&mut bytes)?;
    } else {
        file.read_to_end(&mut bytes)?;
    }
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    Ok(list(&bytes)?
        .into_iter()
        .map(|uri| dir.join(uri))
        .collect())
}

fn sidecar_inputs(bytes: &[u8], dir: &Path) -> Result<Vec<Input>, CookError> {
    let mut inputs = vec![Input { uri: String::new(), hash: sha256(bytes) }];
    for uri in genos_load::gltf_external_uris(bytes)? {
        inputs.push(Input { hash: sha256(&std::fs::read(dir.join(&uri))?), uri });
    }
    Ok(inputs)
}

fn current(record: &Cooked, inputs: &[Input]) -> bool {
    record.settings == sidecar_settings_hash()
        && record.asset_id == inputs[0].hash
        && record.inputs == inputs
        && record.cluster_dags.iter().any(|dag| !dag.clusters.is_empty())
}

fn geometry(bytes: &[u8]) -> Result<Vec<u8>, CookError> {
    genos_load::runtime_model::Model::open(bytes)
        .and_then(|model| model.geometry())
        .map_err(|_| CookError::Corrupt("runtime geometry"))
}

/// Verify the runtime model selected by a release against its original inputs.
///
/// # Errors
/// Returns an error for missing, invalid or stale data.
pub fn verify_runtime_sidecar(source: &Path, staged: &Path) -> Result<(), CookError> {
    let bytes = std::fs::read(staged)?;
    let model = genos_load::runtime_model::Model::open(&bytes)
        .map_err(|_| CookError::Corrupt("runtime model"))?;
    let record = decode(&model.geometry().map_err(|_| CookError::Corrupt("geometry"))?)?;
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    if !current(&record, &sidecar_inputs(&std::fs::read(source)?, dir)?) {
        return Err(CookError::Corrupt("stale or empty sidecar"));
    }
    let scene = model.scene().map_err(|_| CookError::Corrupt("runtime scene"))?;
    if primitives(&scene).len() != record.cluster_dags.len() {
        return Err(CookError::Corrupt("cluster count"));
    }
    Ok(())
}

/// Verify the current runtime sidecar.
///
/// # Errors
/// Returns an error if a file is missing, corrupt or stale.
pub fn verify_sidecar(source: &Path) -> Result<(), CookError> {
    verify_runtime_sidecar(source, &genos_load::sidecar_path_for(source))
}

fn primitives(scene: &genos_load::GltfScene) -> Vec<&genos_load::Primitive> {
    scene.meshes.iter().flat_map(|m| &m.primitives)
        .filter(|p| !p.positions.is_empty() && p.indices.len() >= 3)
        .collect()
}

fn pack(data: &[u8], out: &mut Vec<u8>, threads: Threads) -> Result<(), CookError> {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;
    let size = |n: usize| u32::try_from(n).map_err(|_| CookError::Source("runtime section exceeds 4 GiB".into()));
    out.extend(size(data.len())?.to_le_bytes());
    let blocks: Vec<_> = data.chunks(genos_load::runtime_model::BLOCK).collect();
    let encoded = map_by_cost(&blocks, threads, |b| b.len(), |block| {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
        encoder.write_all(block)?;
        encoder.finish()
    });
    for block in encoded {
        let block = block?;
        out.extend(size(block.len())?.to_le_bytes());
        out.extend(block);
    }
    Ok(())
}

fn append_topologies(
    scene: &genos_load::GltfScene,
    snapshot: &mut Vec<u8>,
) -> Result<(), CookError> {
    snapshot.extend(genos_load::runtime_scene::TREE_TAG);
    for p in primitives(scene) {
        if p.indices.len() / 3 < genos_load::runtime_scene::MIN_TREE_FACES {
            continue;
        }
        let key = genos_load::runtime_scene::triangle_key(
            p.indices.iter().map(|&i| p.positions[usize::try_from(i).unwrap_or(usize::MAX)]),
        );
        let bounds: Vec<_> = p
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| {
                let mut b = genos_mesh::Aabb::EMPTY;
                for &i in tri {
                    b.grow(p.positions[usize::try_from(i).unwrap_or(usize::MAX)]);
                }
                b
            })
            .collect();
        let tree = genos_mesh::Bvh::from_bounds(&bounds);
        snapshot.extend(key.to_le_bytes());
        snapshot.extend(
            u32::try_from(bounds.len() + tree.node_count())
                .map_err(|_| CookError::Corrupt("tree length"))?
                .to_le_bytes(),
        );
        for (_, _, items) in tree.preorder() {
            for &i in items {
                snapshot.extend(i.to_le_bytes());
            }
        }
        for (_, _, items) in tree.preorder() {
            snapshot.extend(
                u32::try_from(items.len())
                    .map_err(|_| CookError::Corrupt("leaf length"))?
                    .to_le_bytes(),
            );
        }
    }
    Ok(())
}

/// Bake the complete scene and its Nanite geometry. Reuse matching v3 DAGs on upgrade.
///
/// # Errors
/// Returns an error for invalid geometry, missing inputs or a failed write.
pub fn cook_sidecar(source: &Path, threads: Threads) -> Result<(Outcome, PathBuf), CookError> {
    let out_path = genos_load::sidecar_path_for(source);
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    let source_bytes = std::fs::read(source)?;
    let inputs = sidecar_inputs(&source_bytes, dir)?;
    let mut legacy = None;
    if let Ok(bytes) = std::fs::read(&out_path) {
        if bytes.starts_with(genos_load::runtime_model::MAGIC) {
            if geometry(&bytes).and_then(|inner| decode(&inner)).is_ok_and(|record| current(&record, &inputs)) {
                return Ok((Outcome::UpToDate, out_path));
            }
        } else if decode(&bytes).is_ok_and(|record| current(&record, &inputs)) {
            legacy = Some(bytes);
        }
    }
    let scene = genos_load::load_gltf(&genos_load::MemorySource::new(&source_bytes), &|uri| {
        genos_load::FileSource::new(dir.join(uri)).read_bytes()
    })?;
    drop(source_bytes);
    let geometry = if let Some(previous) = legacy {
        previous
    } else {
        let limits = ClusterLimits::default();
        let cluster_dags = map_by_cost(&primitives(&scene), threads, |p| p.indices.len(), |p| {
            build_primitive_cluster_dag(p, limits)
        });
        if cluster_dags.iter().all(|dag| dag.clusters.is_empty()) {
            return Err(CookError::NoScene);
        }
        encode(&Cooked {
            asset_id: inputs[0].hash,
            settings: sidecar_settings_hash(),
            inputs: inputs.clone(),
            meshes: Vec::new(),
            instances: Vec::new(),
            unsupported: Vec::new(),
            cluster_dags,
        })
    };
    let mut out = genos_load::runtime_model::MAGIC.to_vec();
    out.extend([0; 4]);
    pack(&geometry, &mut out, threads)?;
    drop(geometry);
    let len = u32::try_from(out.len() - 8).map_err(|_| CookError::Corrupt("geometry length"))?;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    let mut snapshot = genos_load::runtime_scene::encode(&scene);
    append_topologies(&scene, &mut snapshot)?;
    drop(scene);
    pack(&snapshot, &mut out, threads)?;
    drop(snapshot);
    out.extend(genos_load::runtime_model::checksum(&out));
    if !inputs_match(&inputs, &std::fs::read(source)?, dir) {
        return Err(CookError::Source("model changed during cooking".into()));
    }
    genos_load::write_atomic(&out_path, &out)?;
    Ok((Outcome::Cooked, out_path))
}
