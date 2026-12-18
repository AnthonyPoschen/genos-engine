//! A mesh document as the editor's viewer reads it: plain data, no handles.
//!
//! The program that holds the documents builds one of these for a document
//! and the editor draws it. The editor never edits through it.

/// Which shading or diagnostic channel the mesh viewer displays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewChannel {
    #[default]
    Lit,
    Albedo,
    Normal,
    Ao,
    Roughness,
}

impl ViewChannel {
    pub const ALL: [Self; 5] = [Self::Lit, Self::Albedo, Self::Normal, Self::Ao, Self::Roughness];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lit => "lit",
            Self::Albedo => "albedo",
            Self::Normal => "normal",
            Self::Ao => "ao",
            Self::Roughness => "roughness",
        }
    }

    /// # Errors
    /// `text` is not a viewer channel name.
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|c| c.name() == text)
            .ok_or_else(|| format!("{text} is not a viewer channel; use lit, albedo, normal, ao or roughness"))
    }
}

/// The surface the preview draws every face with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewMaterial {
    /// Linear base colour.
    pub base: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
}

impl Default for PreviewMaterial {
    fn default() -> Self {
        Self { base: [0.72, 0.74, 0.78], metallic: 0.0, roughness: 0.6 }
    }
}

/// One bone at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotBone {
    pub name: String,
    pub head: [f32; 3],
    pub tail: Option<[f32; 3]>,
    /// Index of the parent in [`MeshSnapshot::bones`].
    pub parent: Option<u32>,
}

/// A bone-driven corrective shape as the viewer applies it after skinning:
/// the driver bone's turn about `axis` (from its parent, in the rest frame)
/// sets the weight, and each offset turns with the parent's skinning.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotCorrective {
    /// Index of the driver bone in [`MeshSnapshot::bones`].
    pub bone: u32,
    /// Index of the driver's parent, or `None` for a root driver.
    pub parent: Option<u32>,
    pub axis: [f32; 3],
    /// The full weight angle; a negative angle triggers on the other turn.
    pub trigger_deg: f32,
    /// The weight rises (smoothstep) over this many degrees up to the trigger.
    pub falloff_deg: f32,
    /// Offsets in the rest frame of the driver's parent: (index into `positions`, offset).
    pub deltas: Vec<(u32, [f32; 3])>,
}

impl SnapshotCorrective {
    /// Parent rotation and effective shape weight shared by CPU and GPU skinning.
    #[must_use]
    pub fn driver(&self, dqs: &[[[f32; 4]; 2]]) -> ([f32; 4], f32) {
        let real = |at: Option<u32>| -> [f32; 4] {
            at.and_then(|at| usize::try_from(at).ok()).and_then(|at| dqs.get(at)).map_or([0.0, 0.0, 0.0, 1.0], |dq| dq[0])
        };
        let parent = real(self.parent);
        let local = quat_mul(quat_conj(parent), real(Some(self.bone)));
        let weight = corrective_weight(self, local);
        (parent, if weight <= 1e-6 { 0.0 } else { weight })
    }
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
    /// R occlusion, G roughness, B metallic in one image (`<stem>_orm.png`).
    pub orm: Option<std::path::PathBuf>,
}

/// Look beside `anchor` (a mesh file or albedo image) for sibling PNGs named
/// `<stem>_albedo.png`, `<stem>_normal.png`, `<stem>_ao.png` (or
/// `<stem>_occlusion.png`), `<stem>_roughness.png`, `<stem>_metallic.png`, and
/// `<stem>_orm.png` (the mesh build's packed map).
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
        orm: find(&["_orm"]),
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

/// One slot: its options, the parts each shows, and the one the document wears.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotSlot {
    pub name: String,
    /// Inside to outside.
    pub order: u32,
    /// Option names.
    pub options: Vec<String>,
    /// The parts of this document each option shows, beside `options`. A mesh
    /// or material option shows none here.
    pub option_parts: Vec<Vec<String>>,
    pub optional: bool,
    pub active: Option<String>,
    /// The regions (parts of this document) each option hides, beside `options`.
    pub option_hides: Vec<Vec<String>>,
    /// The slot shapes each option drives, with their weights, beside `options`.
    pub option_shapes: Vec<Vec<(String, f32)>>,
    /// Why each option is not drawn in full (a mesh file that does not
    /// load, a missing socket), beside `options`; empty when it is.
    pub option_notes: Vec<String>,
    /// What the slot does while it wears nothing (`none`): the regions it
    /// hides and the slot shapes it drives (a vest fitted to the bare body).
    pub none_hides: Vec<String>,
    pub none_shapes: Vec<(String, f32)>,
}

impl SnapshotSlot {
    /// The parts option `name` shows.
    #[must_use]
    pub fn parts_of(&self, name: &str) -> &[String] {
        self.options.iter().position(|o| o == name).and_then(|i| self.option_parts.get(i)).map_or(&[], Vec::as_slice)
    }

    /// The regions option `name` hides.
    #[must_use]
    pub fn hides_of(&self, name: &str) -> &[String] {
        self.options.iter().position(|o| o == name).and_then(|i| self.option_hides.get(i)).map_or(&[], Vec::as_slice)
    }

    /// Why option `name` is not drawn in full, or `""`.
    #[must_use]
    pub fn note_of(&self, name: &str) -> &str {
        self.options.iter().position(|o| o == name).and_then(|i| self.option_notes.get(i)).map_or("", String::as_str)
    }

    /// The slot shapes option `name` drives, with their weights.
    #[must_use]
    pub fn shapes_of(&self, name: &str) -> &[(String, f32)] {
        self.options.iter().position(|o| o == name).and_then(|i| self.option_shapes.get(i)).map_or(&[], Vec::as_slice)
    }
}

/// The clip a document with an animator (`set_anim`) lists first. It has no
/// length: the animator plays on from time 0 for as long as it plays.
pub const ANIMATOR_CLIP: &str = "animator";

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

/// The document posed by a clip at one time: optional CPU-skinned positions in
/// the snapshot's vertex order, bones in its bone order, and per-bone dual
/// quaternions `(real, dual)` in GLSL `[x, y, z, w]` layout for GPU skinning.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotPose {
    pub positions: Vec<[f32; 3]>,
    pub bones: Vec<SnapshotBone>,
    pub bone_dual_quats: Vec<[[f32; 4]; 2]>,
    /// The joint-limit draw of the bones chosen for it, in this pose.
    pub limit_lines: Vec<SnapshotLimitLine>,
}

/// One segment of a joint-limit draw (a bone's swing range, twist arc or
/// current direction), world metres, with its colour (linear 0 to 1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapshotLimitLine {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub colour: [f32; 3],
}

/// One set of PBR maps: the document's own, or a held mesh's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotMaps {
    pub texture: Option<std::sync::Arc<SnapshotTexture>>,
    pub normal_map: Option<std::sync::Arc<SnapshotTexture>>,
    pub ao_map: Option<std::sync::Arc<SnapshotTexture>>,
    pub roughness_map: Option<std::sync::Arc<SnapshotTexture>>,
    pub metallic_map: Option<std::sync::Arc<SnapshotTexture>>,
}

impl SnapshotMaps {
    /// It has at least one map.
    #[must_use]
    pub fn any(&self) -> bool {
        self.texture.is_some() || self.normal_map.is_some() || self.ao_map.is_some() || self.roughness_map.is_some() || self.metallic_map.is_some()
    }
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
    /// Per vertex, up to 4 normalized `(joints, weights)` for GPU skinning.
    pub skin_influences: Vec<([u16; 4], [f32; 4])>,
    /// Current pose per-bone dual quaternions `(real, dual)` in `[x, y, z, w]` layout.
    pub bone_dual_quats: Vec<[[f32; 4]; 2]>,
    /// True when the mesh has pose-space corrective blendshapes requiring CPU vertex poses.
    pub has_correctives: bool,
    /// The bone-driven corrective shapes, applied after skinning on the CPU.
    pub bone_correctives: Vec<SnapshotCorrective>,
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
    /// The maps of each held mesh (a slot option that shows another mesh
    /// document), read beside that document. `face_maps` points here.
    pub held_maps: Vec<SnapshotMaps>,
    /// Per face, the maps it reads: 0 the document's own (`texture` and the
    /// maps after it), `k` `held_maps[k - 1]`. Empty (all 0), or one per face.
    pub face_maps: Vec<u16>,
    /// Clothing slots, inside to outside.
    pub slots: Vec<SnapshotSlot>,
    /// The faces (indices into `faces`) of each part a slot can show or hide.
    pub part_faces: std::collections::BTreeMap<String, Vec<u32>>,
    /// Each slot shape: its offsets as (index into `positions`, offset).
    pub slot_shapes: std::collections::BTreeMap<String, Vec<(u32, [f32; 3])>>,
    pub clips: Vec<SnapshotClip>,
    pub checkpoints: Vec<SnapshotCheckpoint>,
    /// The joint-limit draw of the bones chosen for it, at rest or in the shown pose.
    pub limit_lines: Vec<SnapshotLimitLine>,
}

impl MeshSnapshot {
    /// Resolve the visible faces and the shaped bind pose together. An explicit
    /// CPU pose already includes shape offsets, so never apply those twice.
    #[must_use]
    pub fn outfit(
        &self,
        wearing: &std::collections::BTreeMap<String, String>,
        off: &std::collections::BTreeSet<String>,
        pose: Option<&SnapshotPose>,
    ) -> (Self, Vec<[f32; 3]>) {
        let (hidden, weights) = self.worn(wearing, off);
        let rest = self.worn_positions(&weights);
        let mut shown = self.shown(|at| u32::try_from(at).is_ok_and(|at| !hidden.contains(&at)), pose);
        if pose.is_none_or(|p| p.positions.len() != self.positions.len()) {
            shown.positions.clone_from(&rest);
        }
        (shown, rest)
    }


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

    /// What the viewer draws for a choice of options: the faces it does not
    /// draw (the parts of options not worn and of slots switched off, and
    /// the regions the worn options hide) and the slot shape weights.
    /// `wearing` overrides a slot's active option (an unknown name keeps
    /// the active one, `none` wears nothing); a slot in `off` wears nothing,
    /// so its options' hides and shapes do not apply, and its `none` hides
    /// and shapes do.
    #[must_use]
    pub fn worn(
        &self,
        wearing: &std::collections::BTreeMap<String, String>,
        off: &std::collections::BTreeSet<String>,
    ) -> (std::collections::BTreeSet<u32>, std::collections::BTreeMap<String, f32>) {
        let mut hidden = std::collections::BTreeSet::new();
        let mut weights: std::collections::BTreeMap<String, f32> = std::collections::BTreeMap::new();
        for slot in &self.slots {
            let bare = wearing.get(&slot.name).is_some_and(|o| o == "none");
            let option = if bare { None } else { wearing.get(&slot.name).filter(|option| slot.options.contains(option)).or(slot.active.as_ref()) };
            let slot_off = off.contains(&slot.name) || bare;
            let worn = option.map_or(&[][..], |option| slot.parts_of(option));
            for part in slot.option_parts.iter().flatten() {
                if slot_off || !worn.contains(part) {
                    hidden.extend(self.part_faces.get(part).into_iter().flatten().copied());
                }
            }
            let Some(option) = option.filter(|_| !slot_off) else {
                for region in &slot.none_hides {
                    hidden.extend(self.part_faces.get(region).into_iter().flatten().copied());
                }
                for (shape, w) in &slot.none_shapes {
                    let total = weights.entry(shape.clone()).or_insert(0.0);
                    *total = (*total + w).min(1.0);
                }
                continue;
            };
            for region in slot.hides_of(option) {
                hidden.extend(self.part_faces.get(region).into_iter().flatten().copied());
            }
            for (shape, w) in slot.shapes_of(option) {
                let total = weights.entry(shape.clone()).or_insert(0.0);
                *total = (*total + w).min(1.0);
            }
        }
        (hidden, weights)
    }

    /// `positions` with the slot shapes at `weights` on (each clamped to
    /// 0..=1): the rest pose a worn option skins from.
    #[must_use]
    pub fn worn_positions(&self, weights: &std::collections::BTreeMap<String, f32>) -> Vec<[f32; 3]> {
        let mut out = self.positions.clone();
        for (name, weight) in weights {
            let w = weight.clamp(0.0, 1.0);
            if w <= 0.0 {
                continue;
            }
            for (at, delta) in self.slot_shapes.get(name).map_or(&[][..], Vec::as_slice) {
                if let Some(p) = usize::try_from(*at).ok().and_then(|i| out.get_mut(i)) {
                    for (c, d) in p.iter_mut().zip(delta) {
                        *c += w * d;
                    }
                }
            }
        }
        out
    }

    /// The map set face `face` reads (see `face_maps`).
    #[must_use]
    pub fn map_set_of(&self, face: usize) -> u16 {
        self.face_maps.get(face).copied().unwrap_or(0)
    }

    /// Map set `set`: 0 the document's own, `k` `held_maps[k - 1]`.
    #[must_use]
    pub fn maps(&self, set: u16) -> SnapshotMaps {
        if set == 0 {
            return SnapshotMaps {
                texture: self.texture.clone(),
                normal_map: self.normal_map.clone(),
                ao_map: self.ao_map.clone(),
                roughness_map: self.roughness_map.clone(),
                metallic_map: self.metallic_map.clone(),
            };
        }
        self.held_maps.get(usize::from(set - 1)).cloned().unwrap_or_default()
    }

    /// The map sets the faces read, each once, in order.
    #[must_use]
    pub fn map_sets(&self) -> Vec<u16> {
        if self.face_maps.is_empty() {
            return if self.faces.is_empty() { Vec::new() } else { vec![0] };
        }
        let mut sets: Vec<u16> = self.face_maps.clone();
        sets.sort_unstable();
        sets.dedup();
        sets
    }

    /// The faces that read map set `set`, with those maps as the document's
    /// own: what a renderer with one material per draw takes. Positions,
    /// bones and skin stay as they are.
    #[must_use]
    pub fn of_map_set(&self, set: u16) -> Self {
        let keep: Vec<usize> = (0..self.faces.len()).filter(|f| self.map_set_of(*f) == set).collect();
        let maps = self.maps(set);
        Self {
            faces: keep.iter().filter_map(|f| self.faces.get(*f).cloned()).collect(),
            face_colors: keep.iter().filter_map(|f| self.face_colors.get(*f).copied()).collect(),
            face_uvs: keep.iter().filter_map(|f| self.face_uvs.get(*f).cloned()).collect(),
            face_maps: Vec::new(),
            held_maps: Vec::new(),
            part_faces: std::collections::BTreeMap::new(),
            texture: maps.texture,
            normal_map: maps.normal_map,
            ao_map: maps.ao_map,
            roughness_map: maps.roughness_map,
            metallic_map: maps.metallic_map,
            ..self.clone()
        }
    }

    /// The same document showing only the faces `keep` accepts, with their
    /// colours and UVs, and posed by `pose` when it fits.
    #[must_use]
    pub fn shown(&self, keep: impl Fn(usize) -> bool, pose: Option<&SnapshotPose>) -> Self {
        let mut out = Self {
            faces: Vec::new(),
            face_colors: Vec::new(),
            face_uvs: Vec::new(),
            face_maps: Vec::new(),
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
            if let Some(maps) = self.face_maps.get(at) {
                out.face_maps.push(*maps);
            }
        }
        if let Some(pose) = pose {
            if pose.positions.len() == self.positions.len() {
                out.positions.clone_from(&pose.positions);
            }
            if pose.bones.len() == self.bones.len() {
                out.bones.clone_from(&pose.bones);
            }
            if pose.bone_dual_quats.len() == self.bones.len() {
                out.bone_dual_quats.clone_from(&pose.bone_dual_quats);
            } else {
                out.bone_dual_quats.clear();
            }
            out.limit_lines.clone_from(&pose.limit_lines);
        } else {
            out.bone_dual_quats.clear();
        }
        out
    }

    /// Evaluate DQS on CPU into `dst` from bind-pose `rest` positions and `bone_dual_quats`
    /// (used only when CPU overlays or the software viewer need posed vertices).
    pub fn skin_positions_cpu(
        rest: &[[f32; 3]],
        influences: &[([u16; 4], [f32; 4])],
        dqs: &[[[f32; 4]; 2]],
        dst: &mut Vec<[f32; 3]>,
    ) {
        dst.resize(rest.len(), [0.0; 3]);
        if dqs.is_empty() || influences.len() != rest.len() {
            dst.copy_from_slice(rest);
            return;
        }
        let max_j = dqs.len().saturating_sub(1);
        for (i, (&p, &(joints, weights))) in rest.iter().zip(influences).enumerate() {
            let wsum = weights[0] + weights[1] + weights[2] + weights[3];
            if wsum <= 1e-6 {
                dst[i] = p;
                continue;
            }
            let inv = 1.0 / wsum;
            let j0 = usize::from(joints[0]).min(max_j);
            let [q0, d0] = dqs[j0];
            let w0 = weights[0] * inv;
            let mut br = [q0[0] * w0, q0[1] * w0, q0[2] * w0, q0[3] * w0];
            let mut bd = [d0[0] * w0, d0[1] * w0, d0[2] * w0, d0[3] * w0];
            for k in 1..4 {
                let wk = weights[k] * inv;
                if wk <= 0.0 {
                    continue;
                }
                let jk = usize::from(joints[k]).min(max_j);
                let [qk, dk] = dqs[jk];
                let dot4 = q0[0] * qk[0] + q0[1] * qk[1] + q0[2] * qk[2] + q0[3] * qk[3];
                let s = if dot4 < 0.0 { -wk } else { wk };
                for c in 0..4 {
                    br[c] += qk[c] * s;
                    bd[c] += dk[c] * s;
                }
            }
            let len = (br[0] * br[0] + br[1] * br[1] + br[2] * br[2] + br[3] * br[3])
                .max(1e-12)
                .sqrt();
            let inv_l = 1.0 / len;
            let qr = [br[0] * inv_l, br[1] * inv_l, br[2] * inv_l, br[3] * inv_l];
            let qd = [bd[0] * inv_l, bd[1] * inv_l, bd[2] * inv_l, bd[3] * inv_l];
            let tx = 2.0 * (qr[3] * qd[0] - qd[3] * qr[0] + (qr[1] * qd[2] - qr[2] * qd[1]));
            let ty = 2.0 * (qr[3] * qd[1] - qd[3] * qr[1] + (qr[2] * qd[0] - qr[0] * qd[2]));
            let tz = 2.0 * (qr[3] * qd[2] - qd[3] * qr[2] + (qr[0] * qd[1] - qr[1] * qd[0]));
            let cx = qr[1] * p[2] - qr[2] * p[1] + qr[3] * p[0];
            let cy = qr[2] * p[0] - qr[0] * p[2] + qr[3] * p[1];
            let cz = qr[0] * p[1] - qr[1] * p[0] + qr[3] * p[2];
            let rx = p[0] + 2.0 * (qr[1] * cz - qr[2] * cy) + tx;
            let ry = p[1] + 2.0 * (qr[2] * cx - qr[0] * cz) + ty;
            let rz = p[2] + 2.0 * (qr[0] * cy - qr[1] * cx) + tz;
            dst[i] = [rx, ry, rz];
        }
    }

    /// Add the bone-driven corrective shapes to skinned positions `dst`, as
    /// the mesh kernel does (`apply_correctives`): the weight is the driver's
    /// turn from its parent about the shape's axis, and each offset turns by
    /// the parent's skinning rotation. `dqs` is the pose's bone palette.
    pub fn apply_bone_correctives(correctives: &[SnapshotCorrective], dqs: &[[[f32; 4]; 2]], dst: &mut [[f32; 3]]) {
        for shape in correctives {
            let (parent, weight) = shape.driver(dqs);
            if weight == 0.0 {
                continue;
            }
            for &(at, delta) in &shape.deltas {
                if let Some(p) = usize::try_from(at).ok().and_then(|at| dst.get_mut(at)) {
                    let offset = quat_rotate(parent, delta);
                    for k in 0..3 {
                        p[k] += weight * offset[k];
                    }
                }
            }
        }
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

/// `[x, y, z, w]` quaternion product `a * b`.
fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn quat_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// `v` turned by the unit quaternion `q` (`[x, y, z, w]`).
fn quat_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let p = quat_mul(quat_mul(q, [v[0], v[1], v[2], 0.0]), quat_conj(q));
    [p[0], p[1], p[2]]
}

/// The kernel's corrective weight: the signed turn about the axis (twice the
/// atan of the axis projection over w), smoothstepped up to the trigger.
fn corrective_weight(shape: &SnapshotCorrective, local: [f32; 4]) -> f32 {
    let a = shape.axis;
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len <= 1e-9 || !shape.trigger_deg.is_finite() || shape.trigger_deg.abs() <= 1e-9 {
        return 0.0;
    }
    let norm = (local[0] * local[0] + local[1] * local[1] + local[2] * local[2] + local[3] * local[3]).sqrt().max(1e-12);
    let mut q = local.map(|c| c / norm);
    if q[3] < 0.0 {
        q = q.map(|c| -c);
    }
    let proj = (q[0] * a[0] + q[1] * a[1] + q[2] * a[2]) / len;
    let angle = (2.0 * proj.atan2(q[3])).to_degrees();
    let (signed, target) = if shape.trigger_deg < 0.0 { (-angle, -shape.trigger_deg) } else { (angle, shape.trigger_deg) };
    let falloff = shape.falloff_deg.abs();
    if falloff <= 1e-9 {
        return if signed >= target - 1e-6 { 1.0 } else { 0.0 };
    }
    let u = ((signed - (target - falloff)) / falloff).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}
