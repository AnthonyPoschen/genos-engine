#![expect(clippy::as_conversions, reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md")]
#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::struct_excessive_bools, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]

//! One byte budget for resident shape blocks and particle images.
//!
//! A draw admits the shapes and the particle image for that frame. Required
//! in-view shapes outrank unused blocks and optional particle images. When the
//! total would pass the budget, unused blocks drop first. The particle image
//! then shrinks or drops. A shape that fits on its own stays.

use std::collections::HashMap;

use crate::world::ParticleFrame;

pub(crate) const DEFAULT_BUDGET: u64 = 64 * 1024 * 1024;
const MESH_KEY_CACHE_MIN_VERTS: usize = 256;

pub(crate) struct MeshKeyInput<'a> {
    pub world_id: u64,
    pub object_index: usize,
    pub positions: &'a [[f32; 3]],
    pub plant_normals: &'a [[f32; 3]],
    pub uvs: &'a [[f32; 2]],
    pub colors: &'a [[f32; 3]],
    pub shade: f32,
    /// Bind-pose offsets of a skinned mesh (`DrawKind::SkinnedMesh::morph`), or empty.
    pub morph: &'a [[f32; 3]],
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MeshFingerprint {
    world_id: u64,
    pos_ptr: usize,
    pos_len: usize,
    plant_normal_ptr: usize,
    plant_normal_len: usize,
    plant_normal_mid: [u32; 3],
    uv_ptr: usize,
    uv_len: usize,
    col_ptr: usize,
    col_len: usize,
    shade_bits: u32,
    sample: [u32; 9],
    morph_ptr: usize,
    morph_len: usize,
    morph_mid: [u32; 3],
}

impl MeshFingerprint {
    fn of(
        world_id: u64,
        positions: &[[f32; 3]],
        plant_normals: &[[f32; 3]],
        uvs: &[[f32; 2]],
        colors: &[[f32; 3]],
        shade: f32,
        morph: &[[f32; 3]],
    ) -> Self {
        let len = positions.len();
        let mid = morph.get(morph.len() / 2).copied().unwrap_or([0.0; 3]);
        let p0 = positions.first().copied().unwrap_or([0.0; 3]);
        let pm = positions.get(len / 2).copied().unwrap_or([0.0; 3]);
        let p1 = positions.last().copied().unwrap_or([0.0; 3]);
        Self {
            world_id,
            pos_ptr: positions.as_ptr() as usize,
            pos_len: len,
            plant_normal_ptr: plant_normals.as_ptr().addr(),
            plant_normal_len: plant_normals.len(),
            plant_normal_mid: plant_normals.get(plant_normals.len() / 2)
                .copied().unwrap_or_default().map(f32::to_bits),
            uv_ptr: uvs.as_ptr() as usize,
            uv_len: uvs.len(),
            col_ptr: colors.as_ptr() as usize,
            col_len: colors.len(),
            shade_bits: shade.to_bits(),
            sample: [
                p0[0].to_bits(),
                p0[1].to_bits(),
                p0[2].to_bits(),
                pm[0].to_bits(),
                pm[1].to_bits(),
                pm[2].to_bits(),
                p1[0].to_bits(),
                p1[1].to_bits(),
                p1[2].to_bits(),
            ],
            morph_ptr: morph.as_ptr().addr(),
            morph_len: morph.len(),
            morph_mid: mid.map(f32::to_bits),
        }
    }
}

pub(crate) const PACK_LANES: usize = 4;

#[derive(Default)]
pub(crate) struct MeshKeys {
    mesh_keys: HashMap<usize, (MeshFingerprint, u64)>,
}

#[derive(Default)]
pub(crate) struct PendingKeys(Vec<(usize, (MeshFingerprint, u64))>);

impl PendingKeys {
    pub(crate) fn clear(&mut self) { self.0.clear(); }
}

impl MeshKeys {
    pub(crate) fn merge(&mut self, updates: &mut PendingKeys) {
        self.mesh_keys.extend(updates.0.drain(..));
    }
}

// Visible indices are unique. No batch needs another batch's writes.
pub(crate) enum KeyAccess<'a> {
    Direct(&'a mut MeshKeys),
    Batch(&'a MeshKeys, &'a mut PendingKeys),
}

impl KeyAccess<'_> {
    pub(crate) fn cached_mesh_key(
        &mut self,
        input: &MeshKeyInput<'_>,
        compute: impl FnOnce() -> u64,
    ) -> u64 {
        if input.positions.len() < MESH_KEY_CACHE_MIN_VERTS {
            return compute();
        }
        let fp = MeshFingerprint::of(
            input.world_id,
            input.positions,
            input.plant_normals,
            input.uvs,
            input.colors,
            input.shade,
            input.morph,
        );
        let known = match self {
            Self::Direct(keys) => &keys.mesh_keys,
            Self::Batch(keys, _) => &keys.mesh_keys,
        };
        if let Some(&(cached_fp, key)) = known.get(&input.object_index) {
            if cached_fp == fp {
                return key;
            }
        }
        let key = compute();
        match self {
            Self::Direct(keys) => {
                keys.mesh_keys.insert(input.object_index, (fp, key));
            }
            Self::Batch(_, pending) => pending.0.push((input.object_index, (fp, key))),
        }
        key
    }
}

struct ShapeSlot {
    key: u64,
    bytes: u64,
    used: bool,
}

/// What one particle-image admission did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageAdmit {
    pub resident: bool,
    pub bytes: u64,
    /// The pixel buffer was copied or scaled on this call.
    pub rebuilt: bool,
    /// The GPU image needs a new upload.
    pub uploaded: bool,
}

/// Ledger the draw uses for shape blocks and the particle image.
pub struct FrameMemory {
    pub(crate) instance_limit: usize,
    limit: u64,
    shapes: Vec<ShapeSlot>,
    by_key: HashMap<u64, usize>,
    shape_total: u64,
    dropped: Vec<u64>,
    image_key: u64,
    image_width: u32,
    image_height: u32,
    image_pixels: Vec<u8>,
    image_bytes: u64,
    image_ready: bool,
    image_used: bool,
    last_rebuilt: bool,
    last_uploaded: bool,
    frames: Vec<ParticleFrame>,
    pub(crate) relief_clearance: HashMap<usize, (u64, [f32; 3], f32)>,
    pub(crate) packing: crate::pack::workers::Team,
    pub(crate) mesh_keys: MeshKeys,
    pub(crate) staging: crate::pack::DrawScratch,
    // Returned after the upload. Only the allocation survives a frame.
    /// CPU-only Nanite placement records. Kept out of the legacy bone upload.
    pub(crate) plant_scratch: Vec<crate::world::BoneDualQuat>,
    pub(crate) bone_scratch: Vec<crate::world::BoneDualQuat>,
}

impl Default for FrameMemory {
    fn default() -> Self {
        Self::with_limit(DEFAULT_BUDGET)
    }
}

impl FrameMemory {
    pub fn with_limit(limit: u64) -> Self {
        Self {
            instance_limit: usize::from(u16::MAX),
            limit,
            shapes: Vec::new(),
            by_key: HashMap::new(),
            shape_total: 0,
            dropped: Vec::new(),
            image_key: 0,
            image_width: 0,
            image_height: 0,
            image_pixels: Vec::new(),
            image_bytes: 0,
            image_ready: false,
            image_used: false,
            last_rebuilt: false,
            last_uploaded: false,
            frames: Vec::new(),
            relief_clearance: HashMap::new(),
            packing: crate::pack::workers::Team::default(),
            mesh_keys: MeshKeys::default(),
            staging: crate::pack::DrawScratch::default(),
            plant_scratch: Vec::new(),
            bone_scratch: Vec::new(),
        }
    }

    pub fn set_limit(&mut self, limit: u64) {
        self.limit = limit;
    }

    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Accounted resident bytes. Unused blocks still count until they drop.
    pub fn accounted(&self) -> u64 {
        self.shape_total + self.image_resident_bytes()
    }

    pub fn begin_frame(&mut self) {
        for slot in &mut self.shapes {
            slot.used = false;
        }
        self.image_used = false;
        self.dropped.clear();
        self.frames.clear();
        self.last_rebuilt = false;
        self.last_uploaded = false;
    }

    pub fn shape_bytes(&self, key: u64) -> Option<u64> {
        self.by_key.get(&key).map(|&index| self.shapes[index].bytes)
    }

    pub fn contains_shape(&self, key: u64) -> bool {
        self.by_key.contains_key(&key)
    }

    /// Admit every shape for this frame. A key that is already resident stays.
    /// A new key drops lower-priority residents until it fits.
    pub fn admit_shapes(&mut self, needed: &[(u64, u64)]) {
        let mut fresh = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for &(key, bytes) in needed {
            if bytes == 0 {
                continue;
            }
            if let Some(&index) = self.by_key.get(&key) {
                let slot = &mut self.shapes[index];
                self.shape_total = self.shape_total - slot.bytes + bytes;
                slot.used = true;
                slot.bytes = bytes;
                continue;
            }
            // One block per key. A second instance of the same shape is not a second bill.
            if !seen.insert(key) {
                continue;
            }
            fresh.push((key, bytes));
        }
        for (key, bytes) in fresh {
            self.make_room(bytes);
            if self.accounted().saturating_add(bytes) <= self.limit {
                self.by_key.insert(key, self.shapes.len());
                self.shape_total += bytes;
                self.shapes.push(ShapeSlot {
                    key,
                    bytes,
                    used: true,
                });
            }
        }
    }

    pub fn take_dropped(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.dropped)
    }

    /// Drop shapes this frame did not admit. Returns their keys.
    pub fn finish_frame(&mut self) -> Vec<u64> {
        let mut gone = Vec::new();
        let mut next = 0;
        self.shapes.retain(|slot| {
            if slot.used {
                if !gone.is_empty() { self.by_key.insert(slot.key, next); }
                next += 1;
                true
            } else {
                self.shape_total -= slot.bytes;
                self.by_key.remove(&slot.key);
                gone.push(slot.key);
                false
            }
        });
        if !self.image_used {
            self.relieve();
        }
        gone
    }

    pub fn image_matches(&self, key: u64) -> bool {
        self.image_ready && self.image_key == key
    }

    pub fn image_resident(&self) -> bool {
        self.image_ready
    }

    pub fn image_resident_bytes(&self) -> u64 {
        if self.image_ready {
            self.image_bytes
        } else {
            0
        }
    }

    pub fn image_size(&self) -> (u32, u32) {
        if self.image_ready {
            (self.image_width, self.image_height)
        } else {
            (0, 0)
        }
    }

    pub fn image_pixels(&self) -> &[u8] {
        if self.image_ready {
            &self.image_pixels
        } else {
            &[]
        }
    }

    pub fn image_rebuilt(&self) -> bool {
        self.last_rebuilt
    }

    pub fn image_uploaded(&self) -> bool {
        self.last_uploaded
    }

    pub fn clear_image_upload(&mut self) {
        self.last_uploaded = false;
    }

    pub fn clear_frames(&mut self) {
        self.frames.clear();
    }

    pub fn note_frame(&mut self, frame: ParticleFrame) {
        self.frames.push(frame);
    }

    pub fn sampled_frames(&self) -> &[ParticleFrame] {
        &self.frames
    }

    /// Keep a particle image. The same key does not copy pixels again.
    /// A new key copies `pixels` once, then shrinks or drops until the budget holds.
    pub fn admit_image(&mut self, key: u64, width: u32, height: u32, pixels: &[u8]) -> ImageAdmit {
        if self.image_matches(key) {
            self.image_used = true;
            let before = self.image_bytes;
            let ready_before = self.image_ready;
            self.relieve();
            let changed = self.image_bytes != before || self.image_ready != ready_before;
            if changed {
                self.last_rebuilt = true;
                self.last_uploaded = self.image_ready;
            }
            return self.image_admit();
        }
        self.image_key = key;
        self.image_width = width;
        self.image_height = height;
        self.image_pixels = pixels.to_vec();
        self.image_bytes = self.image_pixels.len() as u64;
        self.image_ready = width > 0 && height > 0 && !self.image_pixels.is_empty();
        self.image_used = true;
        self.relieve();
        self.last_rebuilt = true;
        self.last_uploaded = self.image_ready;
        self.image_admit()
    }

    fn image_admit(&self) -> ImageAdmit {
        ImageAdmit {
            resident: self.image_ready,
            bytes: self.image_resident_bytes(),
            rebuilt: self.last_rebuilt,
            uploaded: self.last_uploaded,
        }
    }

    fn make_room(&mut self, extra: u64) {
        while self.accounted().saturating_add(extra) > self.limit {
            if self.drop_one_unused_shape() {
                continue;
            }
            if self.shrink_or_drop_image() {
                continue;
            }
            break;
        }
    }

    fn relieve(&mut self) {
        self.make_room(0);
    }

    fn drop_one_unused_shape(&mut self) -> bool {
        let Some(index) = self.shapes.iter().position(|slot| !slot.used) else {
            return false;
        };
        let slot = self.shapes.swap_remove(index);
        self.shape_total -= slot.bytes;
        self.by_key.remove(&slot.key);
        if let Some(moved) = self.shapes.get(index) {
            self.by_key.insert(moved.key, index);
        }
        self.dropped.push(slot.key);
        true
    }

    fn shrink_or_drop_image(&mut self) -> bool {
        if !self.image_ready {
            return false;
        }
        if self.image_width <= 1 && self.image_height <= 1 {
            self.drop_image();
            return true;
        }
        let width = (self.image_width / 2).max(1);
        let height = (self.image_height / 2).max(1);
        if width == self.image_width && height == self.image_height {
            self.drop_image();
            return true;
        }
        self.image_pixels = downsample(
            &self.image_pixels,
            self.image_width,
            self.image_height,
            width,
            height,
        );
        self.image_width = width;
        self.image_height = height;
        self.image_bytes = self.image_pixels.len() as u64;
        self.last_rebuilt = true;
        self.last_uploaded = true;
        true
    }

    fn drop_image(&mut self) {
        self.image_ready = false;
        self.image_pixels.clear();
        self.image_bytes = 0;
        self.image_width = 0;
        self.image_height = 0;
    }
}

fn downsample(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dst_w * dst_h * 4) as usize];
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return out;
    }
    for y in 0..dst_h {
        for x in 0..dst_w {
            let sx = (x * src_w / dst_w).min(src_w - 1);
            let sy = (y * src_h / dst_h).min(src_h - 1);
            let from = ((sy * src_w + sx) * 4) as usize;
            let to = ((y * dst_w + x) * 4) as usize;
            if from + 3 < src.len() && to + 3 < out.len() {
                out[to..to + 4].copy_from_slice(&src[from..from + 4]);
            }
        }
    }
    out
}

#[cfg(test)]
mod mesh_key_tests {
    use super::{KeyAccess, MeshKeyInput, MeshKeys, PendingKeys, MESH_KEY_CACHE_MIN_VERTS};

    #[test]
    fn mesh_keys_follow_objects_across_batches_and_serial_frames() {
        let positions = [[1.; 3]; MESH_KEY_CACHE_MIN_VERTS];
        let mut input = MeshKeyInput {
            world_id: 1,
            object_index: 42,
            positions: &positions,
            plant_normals: &[],
            uvs: &[],
            colors: &[],
            shade: 1.,
            morph: &[],
        };
        let mut known = MeshKeys::default();
        let mut pending = PendingKeys::default();
        let mut other = PendingKeys::default();
        assert_eq!(KeyAccess::Batch(&known, &mut pending).cached_mesh_key(&input, || 11), 11);
        known.merge(&mut pending);
        assert_eq!(KeyAccess::Batch(&known, &mut other).cached_mesh_key(&input, || 22), 11);
        input.shade = 1.2;
        assert_eq!(KeyAccess::Batch(&known, &mut other).cached_mesh_key(&input, || 33), 33);
        known.merge(&mut other);
        assert_eq!(KeyAccess::Direct(&mut known).cached_mesh_key(&input, || 44), 33);
        input.world_id = 2;
        assert_eq!(KeyAccess::Direct(&mut known).cached_mesh_key(&input, || 55), 55);
        assert_eq!(KeyAccess::Batch(&known, &mut pending).cached_mesh_key(&input, || 66), 55);
    }
}
