//! Runtime read of a cooked package (ADR 0035).
//!
//! The cook (`genos-cook`) writes the bytes. This module checks the manifest
//! and decodes `.gcook` geometry and `.gtex` block payloads. It does not
//! encode, simplify, or transcode.

use std::path::{Path, PathBuf};

use crate::cluster_dag::{decode_cluster_dag, ClusterDag};
use crate::lod::MeshLod;
use crate::{hex, object_path, sha256, GltfMesh, MeshInstance, Primitive};

const GCOOK_MAGIC: &[u8; 4] = b"GCK1";
/// `.gcook` format. The cook writes this same constant (`FORMAT_VERSION` is a re-export).
pub const GCOOK_VERSION: u32 = 3;
const GCOOK_VERSION_V2: u32 = 2;
const GTEX_MAGIC: &[u8; 4] = b"GTX1";
const GTEX_VERSION: u32 = 1;
const NONE: u32 = u32::MAX;
const MANIFEST_HEADER: &str = "genos-package 1";
const KTX_ID: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];
const KTX_HEADER: usize = 12 + 9 * 4 + 4 * 4 + 2 * 8;
const KTX_LEVEL: usize = 3 * 8;

/// Why a cooked package could not be used.
#[derive(Debug)]
pub enum CookedError {
    Io(std::io::Error),
    /// Magic, version, length, or a hash did not match.
    Corrupt(&'static str),
}

impl std::fmt::Display for CookedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io: {e}"),
            Self::Corrupt(why) => write!(f, "corrupt package: {why}"),
        }
    }
}

impl std::error::Error for CookedError {}

impl From<std::io::Error> for CookedError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Geometry and instances from one `.gcook`. Materials stay in the source.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedGeometry {
    pub inputs: Vec<(String, [u8; 32])>,
    pub asset_id: [u8; 32],
    /// Level 0 of each mesh. The draw path reads this.
    pub meshes: Vec<GltfMesh>,
    /// One chain per mesh, parallel to [`Self::meshes`].
    pub lods: Vec<Vec<MeshLod>>,
    pub instances: Vec<MeshInstance>,
    /// One Nanite Cluster DAG per mesh (`.gcook` v3), or empty for v2 records.
    pub cluster_dags: Vec<ClusterDag>,
}

/// One cooked image: KTX2 blocks, finest mip first. `format` is a `VkFormat`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CookedImage {
    pub image: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub levels: Vec<Vec<u8>>,
}

/// Textures from one `.gtex`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CookedImages {
    pub asset_id: [u8; 32],
    pub images: Vec<CookedImage>,
}

/// `DIR/package.manifest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub lines: Vec<String>,
}

impl Package {
    ///
    /// # Errors
    ///
    /// A missing header is corrupt.
    pub fn parse(text: &str) -> Result<Self, CookedError> {
        let mut lines = text.lines();
        if lines.next() != Some(MANIFEST_HEADER) {
            return Err(CookedError::Corrupt("manifest header"));
        }
        Ok(Self {
            lines: lines
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
        })
    }

    /// Read `dir/package.manifest`.
    ///
    /// # Errors
    ///
    /// A missing file or a bad header.
    pub fn open(dir: &Path) -> Result<Self, CookedError> {
        let text = std::fs::read_to_string(dir.join("package.manifest"))?;
        Self::parse(&text)
    }

    /// Every named record, texture record, material record, and source object
    /// is present and hashes to the manifest. A line without `mat=` does not
    /// look for a `.gmat`. A `mat=` file is decoded and its asset id is checked.
    /// Returns the asset count.
    ///
    /// # Errors
    ///
    /// A missing file is I/O. A hash that differs is corrupt.
    pub fn verify(&self, dir: &Path) -> Result<usize, CookedError> {
        self.verify_parts(dir, true)
    }

    /// Geometry, textures, material records, and source objects. A `skin=` token
    /// is recognized and not checked, so a bad `.gskin` can keep the rigid mesh.
    /// A `mat=` token is checked, so a bad `.gmat` fails this load.
    ///
    /// # Errors
    ///
    /// A missing geometry file is I/O. A hash that differs is corrupt.
    pub fn verify_geometry(&self, dir: &Path) -> Result<usize, CookedError> {
        self.verify_parts(dir, false)
    }

    fn verify_parts(&self, dir: &Path, check_skin: bool) -> Result<usize, CookedError> {
        for line in &self.lines {
            verify_line(dir, line, check_skin)?;
        }
        Ok(self.lines.len())
    }
}

fn verify_line(dir: &Path, line: &str, check_skin: bool) -> Result<(), CookedError> {
    let parsed = parse_manifest_line(line)?;
    let id = unhex(parsed.asset)?;
    if hex(&sha256(&std::fs::read(cooked_path(dir, &id))?)) != parsed.cook {
        return Err(CookedError::Corrupt(
            "record hash differs from the manifest",
        ));
    }
    if let Some(gtex) = parsed.gtex {
        if hex(&sha256(&std::fs::read(textures_path(dir, &id))?)) != gtex {
            return Err(CookedError::Corrupt(
                "texture hash differs from the manifest",
            ));
        }
    }
    if let Some(mat) = parsed.mat {
        let bytes = std::fs::read(crate::materials_path(dir, &id))?;
        if hex(&sha256(&bytes)) != mat {
            return Err(CookedError::Corrupt(
                "material hash differs from the manifest",
            ));
        }
        let decoded = crate::decode_materials(&bytes)?;
        if decoded.asset_id != id {
            return Err(CookedError::Corrupt("gmat asset id"));
        }
    }
    if let Some(skin) = parsed.skin.filter(|_| check_skin) {
        let path = crate::skin_path(dir, &id);
        let bytes = std::fs::read(&path)?;
        if hex(&sha256(&bytes)) != skin {
            return Err(CookedError::Corrupt("skin hash differs from the manifest"));
        }
        crate::decode_skin(&bytes)?;
    }
    for input in parsed.inputs.split(',') {
        let bytes = std::fs::read(object_path(dir, &unhex(input)?))?;
        if hex(&sha256(&bytes)) != input {
            return Err(CookedError::Corrupt("object hash differs from its name"));
        }
    }
    Ok(())
}

/// One `package.manifest` line. Hashes are lowercase hex. A repeated token or
/// an unknown token is corrupt.
pub(crate) struct ManifestLine<'a> {
    pub asset: &'a str,
    pub cook: &'a str,
    pub inputs: &'a str,
    pub gtex: Option<&'a str>,
    pub mat: Option<&'a str>,
    pub skin: Option<&'a str>,
}

pub(crate) fn parse_manifest_line(line: &str) -> Result<ManifestLine<'_>, CookedError> {
    let mut parts = line.split(' ');
    let asset = parts
        .next()
        .filter(|token| !token.is_empty())
        .ok_or(CookedError::Corrupt("manifest line"))?;
    let cook = parts
        .next()
        .and_then(|token| token.strip_prefix("cook="))
        .ok_or(CookedError::Corrupt("manifest line"))?;
    let inputs = parts
        .next()
        .and_then(|token| token.strip_prefix("inputs="))
        .ok_or(CookedError::Corrupt("manifest line"))?;
    let mut gtex = None;
    let mut mat = None;
    let mut skin = None;
    for token in parts {
        if let Some(hash) = token.strip_prefix("gtex=") {
            if gtex.replace(hash).is_some() {
                return Err(CookedError::Corrupt("manifest line"));
            }
        } else if let Some(hash) = token.strip_prefix("mat=") {
            if mat.replace(hash).is_some() {
                return Err(CookedError::Corrupt("manifest line"));
            }
        } else if let Some(hash) = token.strip_prefix("skin=") {
            if skin.replace(hash).is_some() {
                return Err(CookedError::Corrupt("manifest line"));
            }
        } else {
            return Err(CookedError::Corrupt("manifest line"));
        }
    }
    unhex(asset)?;
    unhex(cook)?;
    for token in [gtex, mat, skin].into_iter().flatten() {
        unhex(token)?;
    }
    for input in inputs.split(',') {
        unhex(input)?;
    }
    Ok(ManifestLine {
        asset,
        cook,
        inputs,
        gtex,
        mat,
        skin,
    })
}

impl Package {
    /// The manifest line whose asset id is `id`, if the package lists it.
    #[must_use]
    pub fn line_for(&self, id: &[u8; 32]) -> Option<&str> {
        let key = hex(id);
        self.lines
            .iter()
            .find(|l| l.starts_with(&key))
            .map(String::as_str)
    }
}

#[must_use]
pub fn cooked_path(dir: &Path, asset_id: &[u8; 32]) -> PathBuf {
    dir.join("cooked").join(format!("{}.gcook", hex(asset_id)))
}

#[must_use]
pub fn textures_path(dir: &Path, asset_id: &[u8; 32]) -> PathBuf {
    dir.join("cooked").join(format!("{}.gtex", hex(asset_id)))
}

/// Decode a `.gcook` after checking its trailer.
///
/// # Errors
///
/// A bad magic, version, length, or trailer.
pub fn decode_geometry(bytes: &[u8]) -> Result<CookedGeometry, CookedError> {
    read_geometry(bytes, false)
}

pub(crate) fn read_geometry(bytes: &[u8], compact: bool) -> Result<CookedGeometry, CookedError> {
    if bytes.starts_with(crate::runtime_model::MAGIC) {
        let inner = crate::runtime_model::Model::open(bytes)?.geometry()?;
        if !inner.starts_with(GCOOK_MAGIC) { return Err(CookedError::Corrupt("inner record")); }
        return read_geometry(&inner, compact);
    }
    let body = checked_body(bytes)?;
    let mut r = R { b: body, at: 0 };
    if r.take(4)? != GCOOK_MAGIC {
        return Err(CookedError::Corrupt("gcook magic"));
    }
    let version = r.u32()?;
    if version != GCOOK_VERSION && version != GCOOK_VERSION_V2 {
        return Err(CookedError::Corrupt("gcook version"));
    }
    let asset_id = r.array()?;
    let _settings = r.array::<32>()?;
    let mut inputs = Vec::new();
    for _ in 0..r.len()? {
        inputs.push((r.str()?, r.array::<32>()?));
    }
    let mut meshes = Vec::new();
    let mut chains = Vec::new();
    for _ in 0..r.len()? {
        let _bake_key = r.array::<8>()?;
        let name = r.opt_str()?;
        let mut lods = Vec::new();
        for _ in 0..r.len()? {
            let error_m = f32::from_bits(r.u32()?);
            let mut primitives = Vec::new();
            for _ in 0..r.len()? {
                primitives.push(r.primitive()?);
            }
            lods.push(MeshLod {
                error_m,
                primitives,
            });
        }
        let primitives = lods
            .first()
            .map(|level| level.primitives.clone())
            .ok_or(CookedError::Corrupt("gcook lod"))?;
        chains.push(lods);
        meshes.push(GltfMesh { name, primitives });
    }
    let mut instances = Vec::new();
    for _ in 0..r.len()? {
        let mesh = r.len()?;
        let node_name = r.opt_str()?;
        let mut transform = [0.0; 16];
        for v in &mut transform {
            *v = f32::from_bits(r.u32()?);
        }
        instances.push(MeshInstance {
            mesh,
            node_name,
            transform,
            skin: None,
        });
    }
    let notes = r.len()?;
    for _ in 0..notes {
        let _ = r.str()?;
    }
    let mut cluster_dags = Vec::new();
    if version == GCOOK_VERSION {
        let dag_count = r.len()?;
        cluster_dags.reserve(dag_count);
        for _ in 0..dag_count {
            cluster_dags.push(decode_cluster_dag(&mut r, compact)?);
        }
    }
    if r.at != body.len() {
        return Err(CookedError::Corrupt("gcook trailing"));
    }
    Ok(CookedGeometry {
        inputs,
        asset_id,
        meshes,
        lods: chains,
        instances,
        cluster_dags,
    })
}

/// Decode a `.gtex` after checking its trailer.
///
/// # Errors
///
/// A bad magic, version, trailer, or KTX2.
pub fn decode_images(bytes: &[u8]) -> Result<CookedImages, CookedError> {
    let body = checked_body(bytes)?;
    let mut r = R { b: body, at: 0 };
    if r.take(4)? != GTEX_MAGIC {
        return Err(CookedError::Corrupt("gtex magic"));
    }
    if r.u32()? != GTEX_VERSION {
        return Err(CookedError::Corrupt("gtex version"));
    }
    let asset_id = r.array()?;
    let _settings = r.array::<32>()?;
    for _ in 0..r.len()? {
        let _uri = r.str()?;
        let _hash = r.array::<32>()?;
    }
    let mut images = Vec::new();
    for _ in 0..r.len()? {
        let image = r.u32()?;
        let n = r.len()?;
        let ktx = r.take(n)?;
        let ktx = read_ktx2(ktx)?;
        images.push(CookedImage {
            image,
            format: ktx.format,
            width: ktx.width,
            height: ktx.height,
            levels: ktx.levels,
        });
    }
    if r.at != body.len() {
        return Err(CookedError::Corrupt("gtex trailing"));
    }
    Ok(CookedImages { asset_id, images })
}

struct Ktx {
    format: u32,
    width: u32,
    height: u32,
    levels: Vec<Vec<u8>>,
}

fn read_ktx2(b: &[u8]) -> Result<Ktx, CookedError> {
    if b.get(..12) != Some(&KTX_ID[..]) {
        return Err(CookedError::Corrupt("ktx2 identifier"));
    }
    let format = word(b, 12)?;
    if word(b, 44)? != 0 {
        return Err(CookedError::Corrupt("ktx2 supercompression"));
    }
    let count = usize::try_from(word(b, 40)?.max(1)).unwrap_or(0);
    let mut levels = Vec::new();
    for i in 0..count {
        let at = KTX_HEADER + KTX_LEVEL * i;
        let offset = dword(b, at)?;
        let len = dword(b, at + 8)?;
        let end = offset
            .checked_add(len)
            .ok_or(CookedError::Corrupt("ktx2 level"))?;
        levels.push(
            b.get(offset..end)
                .ok_or(CookedError::Corrupt("ktx2 level"))?
                .to_vec(),
        );
    }
    Ok(Ktx {
        format,
        width: word(b, 20)?,
        height: word(b, 24)?,
        levels,
    })
}

fn word(b: &[u8], at: usize) -> Result<u32, CookedError> {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or(CookedError::Corrupt("ktx2 truncated"))
}

fn dword(b: &[u8], at: usize) -> Result<usize, CookedError> {
    b.get(at..at + 8)
        .and_then(|s| s.try_into().ok())
        .map(u64::from_le_bytes)
        .and_then(|v| usize::try_from(v).ok())
        .ok_or(CookedError::Corrupt("ktx2 truncated"))
}

fn checked_body(bytes: &[u8]) -> Result<&[u8], CookedError> {
    let split = bytes
        .len()
        .checked_sub(32)
        .ok_or(CookedError::Corrupt("short"))?;
    let (body, trailer) = bytes.split_at(split);
    if sha256(body) != trailer {
        return Err(CookedError::Corrupt("content hash mismatch"));
    }
    Ok(body)
}

fn unhex(s: &str) -> Result<[u8; 32], CookedError> {
    let mut out = [0u8; 32];
    if s.len() != 64 {
        return Err(CookedError::Corrupt("hash length"));
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(i * 2..i * 2 + 2).unwrap_or("zz"), 16)
            .map_err(|_| CookedError::Corrupt("hash digit"))?;
    }
    Ok(out)
}

pub(crate) struct R<'a> {
    pub(crate) b: &'a [u8],
    pub(crate) at: usize,
}

impl<'a> R<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], CookedError> {
        let end = self
            .at
            .checked_add(n)
            .ok_or(CookedError::Corrupt("short"))?;
        let s = self
            .b
            .get(self.at..end)
            .ok_or(CookedError::Corrupt("short"))?;
        self.at = end;
        Ok(s)
    }
    pub(crate) fn u8(&mut self) -> Result<u8, CookedError> {
        Ok(self.take(1)?[0])
    }
    pub(crate) fn u16(&mut self) -> Result<u16, CookedError> {
        Ok(u16::from_le_bytes(
            self.take(2)?
                .try_into()
                .map_err(|_| CookedError::Corrupt("short"))?,
        ))
    }
    pub(crate) fn u32(&mut self) -> Result<u32, CookedError> {
        Ok(u32::from_le_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| CookedError::Corrupt("short"))?,
        ))
    }
    pub(crate) fn i32(&mut self) -> Result<i32, CookedError> {
        Ok(i32::from_le_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| CookedError::Corrupt("short"))?,
        ))
    }
    pub(crate) fn f32(&mut self) -> Result<f32, CookedError> {
        Ok(f32::from_bits(self.u32()?))
    }
    pub(crate) fn len(&mut self) -> Result<usize, CookedError> {
        let n = u64::from_le_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| CookedError::Corrupt("short"))?,
        );
        let n = usize::try_from(n).map_err(|_| CookedError::Corrupt("length"))?;
        if n > self.b.len() {
            return Err(CookedError::Corrupt("length"));
        }
        Ok(n)
    }
    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], CookedError> {
        self.take(N)?
            .try_into()
            .map_err(|_| CookedError::Corrupt("short"))
    }
    fn str(&mut self) -> Result<String, CookedError> {
        let n = self.len()?;
        let s = self.take(n)?;
        String::from_utf8(s.to_vec()).map_err(|_| CookedError::Corrupt("utf8"))
    }
    fn opt_str(&mut self) -> Result<Option<String>, CookedError> {
        let some = self.take(1)?[0] != 0;
        let s = self.str()?;
        Ok(some.then_some(s))
    }
    fn primitive(&mut self) -> Result<Primitive, CookedError> {
        let material = self.u32()?;
        let positions = self.vecs::<3>()?;
        let normals = self.vecs::<3>()?;
        let texcoords = self.vecs::<2>()?;
        let mut texcoord_sets = Vec::new();
        for _ in 0..self.len()? {
            texcoord_sets.push(self.vecs::<2>()?);
        }
        let tangents = self.vecs::<4>()?;
        let mut indices = Vec::new();
        for _ in 0..self.len()? {
            indices.push(self.u32()?);
        }
        Ok(Primitive {
            positions,
            normals,
            texcoords,
            texcoord_sets,
            colors: Vec::new(),
            tangents,
            indices,
            material: (material != NONE)
                .then(|| usize::try_from(material).ok())
                .flatten(),
            joints: Vec::new(),
            weights: Vec::new(),
        })
    }
    pub(crate) fn vecs<const N: usize>(&mut self) -> Result<Vec<[f32; N]>, CookedError> {
        let n = self.len()?;
        let mut out = Vec::with_capacity(n.min(self.b.len() / 4));
        for _ in 0..n {
            let mut v = [0.0; N];
            for x in &mut v {
                *x = f32::from_bits(self.u32()?);
            }
            out.push(v);
        }
        Ok(out)
    }
}
