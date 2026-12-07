//! A mesh document as the editor's viewer reads it: plain data, no handles.
//!
//! The program that holds the documents builds one of these for a document
//! and the editor draws it. The editor never edits through it.

/// One bone at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotBone {
    pub name: String,
    pub head: [f32; 3],
    pub tail: Option<[f32; 3]>,
    /// Index of the parent in [`MeshSnapshot::bones`].
    pub parent: Option<u32>,
}

/// One check and what it found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotCheck {
    pub name: String,
    pub ok: bool,
    /// The summary when it passes, the first failure when it does not.
    pub detail: String,
}

/// The image a document is painted with, decoded for the viewer: RGBA8 in
/// sRGB, rows top to bottom (a UV's v runs down the image, as in glTF).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapshotTexture {
    /// The file it was read from.
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl SnapshotTexture {
    /// The linear colour at `uv`, filtered between the four nearest texels.
    /// UVs outside the unit square wrap. An image wider or taller than 65535
    /// texels, or short of pixels, samples white.
    #[must_use]
    pub fn sample(&self, uv: [f32; 2]) -> [f32; 3] {
        self.sample_with(uv, linear)
    }

    /// The raw linear channels at `uv` without sRGB decoding (for normal, AO,
    /// roughness, and metallic maps).
    #[must_use]
    pub fn sample_linear(&self, uv: [f32; 2]) -> [f32; 3] {
        self.sample_with(uv, |byte| f32::from(byte) / 255.0)
    }

    fn sample_with(&self, uv: [f32; 2], decode: fn(u8) -> f32) -> [f32; 3] {
        let (Ok(wide), Ok(tall)) = (u16::try_from(self.width), u16::try_from(self.height)) else {
            return [1.0; 3];
        };
        let (width, height) = (usize::from(wide), usize::from(tall));
        if width == 0 || height == 0 || self.rgba.len() < width * height * 4 {
            return [1.0; 3];
        }
        // Texel centres sit at half steps; wrapping the floor and the one past it covers the seam.
        let place = |coord: f32, size: u16| {
            let along = coord.rem_euclid(1.0) * f32::from(size) - 0.5 + f32::from(size);
            let low = floor_index(along, usize::from(size) * 2);
            let blend = along - f32::from(u16::try_from(low).unwrap_or(u16::MAX));
            (low % usize::from(size), (low + 1) % usize::from(size), blend.clamp(0.0, 1.0))
        };
        let (left, right, across) = place(uv[0], wide);
        let (top, bottom, down) = place(uv[1], tall);
        let texel = |column: usize, row: usize| {
            let at = (row * width + column) * 4;
            [0, 1, 2].map(|channel| decode(self.rgba[at + channel]))
        };
        let (upper_left, upper_right) = (texel(left, top), texel(right, top));
        let (lower_left, lower_right) = (texel(left, bottom), texel(right, bottom));
        [0, 1, 2].map(|i| {
            let upper = upper_left[i] * (1.0 - across) + upper_right[i] * across;
            let lower = lower_left[i] * (1.0 - across) + lower_right[i] * across;
            upper * (1.0 - down) + lower * down
        })
    }
}

/// Sibling PBR texture files found beside a mesh or albedo image.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiblingMaps {
    pub albedo: Option<std::path::PathBuf>,
    pub normal: Option<std::path::PathBuf>,
    pub ao: Option<std::path::PathBuf>,
    pub roughness: Option<std::path::PathBuf>,
    pub metallic: Option<std::path::PathBuf>,
}

/// Look beside `anchor` (a mesh file or albedo image) for sibling PNGs named
/// `<stem>_albedo.png`, `<stem>_normal.png`, `<stem>_ao.png` (or
/// `<stem>_occlusion.png`), `<stem>_roughness.png`, and `<stem>_metallic.png`.
/// Strips common base-color suffixes (`_albedo`, `_basecolor`, `_base_color`,
/// `_diffuse`, `_color`) from `anchor`'s file stem before probing.
#[must_use]
pub fn discover_sibling_maps(anchor: &std::path::Path) -> SiblingMaps {
    let Some(dir) = anchor.parent() else {
        return SiblingMaps::default();
    };
    let Some(raw_stem) = anchor.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()) else {
        return SiblingMaps::default();
    };
    let stripped = ["_albedo", "_basecolor", "_base_color", "_diffuse", "_color"]
        .iter()
        .find_map(|suffix| raw_stem.strip_suffix(suffix))
        .filter(|stem| !stem.is_empty())
        .unwrap_or(raw_stem);
    let find = |suffixes: &[&str]| -> Option<std::path::PathBuf> {
        for stem in [stripped, raw_stem] {
            for suffix in suffixes {
                let candidate = dir.join(format!("{stem}{suffix}.png"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    };
    SiblingMaps {
        albedo: find(&["_albedo", "_basecolor", "_base_color"]),
        normal: find(&["_normal"]),
        ao: find(&["_ao", "_occlusion"]),
        roughness: find(&["_roughness"]),
        metallic: find(&["_metallic"]),
    }
}

/// The largest whole number below `limit` that is at most `value`, found by
/// halving (no float to integer cast). `limit` is at most 131070.
fn floor_index(value: f32, limit: usize) -> usize {
    let as_float = |at: usize| u32::try_from(at).map_or(f32::MAX, |at| f32::from(u16::try_from(at / 2).unwrap_or(u16::MAX)) * 2.0 + f32::from(u8::try_from(at % 2).unwrap_or(0)));
    let (mut low, mut high) = (0_usize, limit);
    while high - low > 1 {
        let mid = low + (high - low) / 2;
        if as_float(mid) <= value {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

/// One sRGB byte as a linear value.
fn linear(byte: u8) -> f32 {
    let c = f32::from(byte) / 255.0;
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// One clothing slot: the parts that can fill it and the one the document wears.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapshotSlot {
    pub name: String,
    /// Inside to outside.
    pub order: u32,
    pub alternatives: Vec<String>,
    pub active: Option<String>,
}

/// One animation clip by name and length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotClip {
    pub name: String,
    /// Seconds.
    pub duration: f32,
}

/// One checkpoint of the document, in the order they were made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapshotCheckpoint {
    pub name: String,
    /// What was tried since its parent.
    pub note: String,
    /// The one last made or gone back to.
    pub current: bool,
    /// Its mesh is kept, so it can be gone back to; a pruned one is only a log entry.
    pub kept: bool,
}

/// The document posed by a clip at one time: positions in the snapshot's
/// vertex order and bones in its bone order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotPose {
    pub positions: Vec<[f32; 3]>,
    pub bones: Vec<SnapshotBone>,
}

/// What the viewer draws for one document at one revision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshSnapshot {
    pub name: String,
    /// `native`, `asset` or `workbench`.
    pub kind: String,
    pub revision: u64,
    pub positions: Vec<[f32; 3]>,
    /// Each face as indices into `positions`.
    pub faces: Vec<Vec<u32>>,
    /// Edges the surface is cut along for unwrapping, as indices into `positions`.
    pub seams: Vec<[u32; 2]>,
    pub bones: Vec<SnapshotBone>,
    /// Per vertex, the bone that pulls it hardest and by how much.
    pub weights: Vec<Option<(u32, f32)>>,
    pub checks: Vec<SnapshotCheck>,
    /// Per face, its part's colour (linear), or `None` for the plain material.
    /// Empty, or one per face.
    pub face_colors: Vec<Option<[f32; 3]>>,
    /// Per face, a UV per corner. Empty, or one list per face, when the
    /// document has a texture and every corner has a UV.
    pub face_uvs: Vec<Vec<[f32; 2]>>,
    /// The image `face_uvs` index, shared between snapshots of one document.
    pub texture: Option<std::sync::Arc<SnapshotTexture>>,
    /// Tangent-space normal map (linear RGB), optional.
    pub normal_map: Option<std::sync::Arc<SnapshotTexture>>,
    /// Ambient occlusion map (linear grayscale in R), optional.
    pub ao_map: Option<std::sync::Arc<SnapshotTexture>>,
    /// Roughness map (linear grayscale in R), optional.
    pub roughness_map: Option<std::sync::Arc<SnapshotTexture>>,
    /// Metallic map (linear grayscale in R), optional.
    pub metallic_map: Option<std::sync::Arc<SnapshotTexture>>,
    /// Clothing slots, inside to outside.
    pub slots: Vec<SnapshotSlot>,
    /// The faces (indices into `faces`) of each part a slot can show.
    pub part_faces: std::collections::BTreeMap<String, Vec<u32>>,
    pub clips: Vec<SnapshotClip>,
    pub checkpoints: Vec<SnapshotCheckpoint>,
}

impl MeshSnapshot {
    /// The box round the points: its centre and its half diagonal.
    #[must_use]
    pub fn bounds(&self) -> ([f32; 3], f32) {
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        let tails = self.bones.iter().filter_map(|bone| bone.tail);
        let heads = self.bones.iter().map(|bone| bone.head);
        for point in self.positions.iter().copied().chain(heads).chain(tails) {
            for axis in 0..3 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        if low[0] > high[0] {
            return ([0.0; 3], 1.0);
        }
        let centre = [
            f32::midpoint(low[0], high[0]),
            f32::midpoint(low[1], high[1]),
            f32::midpoint(low[2], high[2]),
        ];
        let span = [high[0] - low[0], high[1] - low[1], high[2] - low[2]];
        let half = (span[0] * span[0] + span[1] * span[1] + span[2] * span[2]).sqrt() * 0.5;
        (centre, half.max(1.0e-3))
    }

    /// The same document showing only the faces `keep` accepts, with their
    /// colours and UVs, and posed by `pose` when it fits.
    #[must_use]
    pub fn shown(&self, keep: impl Fn(usize) -> bool, pose: Option<&SnapshotPose>) -> Self {
        let mut out = Self {
            faces: Vec::new(),
            face_colors: Vec::new(),
            face_uvs: Vec::new(),
            part_faces: std::collections::BTreeMap::new(),
            ..self.clone()
        };
        for (at, face) in self.faces.iter().enumerate() {
            if !keep(at) {
                continue;
            }
            out.faces.push(face.clone());
            if let Some(colour) = self.face_colors.get(at) {
                out.face_colors.push(*colour);
            }
            if let Some(uvs) = self.face_uvs.get(at) {
                out.face_uvs.push(uvs.clone());
            }
        }
        if let Some(pose) = pose.filter(|pose| pose.positions.len() == self.positions.len()) {
            out.positions.clone_from(&pose.positions);
            if pose.bones.len() == self.bones.len() {
                out.bones.clone_from(&pose.bones);
            }
        }
        out
    }

    /// The unique edges of the faces, as index pairs with the lower first.
    #[must_use]
    pub fn edges(&self) -> Vec<[u32; 2]> {
        let mut seen = std::collections::BTreeSet::new();
        for face in &self.faces {
            for (at, from) in face.iter().enumerate() {
                let to = face[(at + 1) % face.len()];
                seen.insert([(*from).min(to), (*from).max(to)]);
            }
        }
        seen.into_iter().collect()
    }
}
