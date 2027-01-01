//! Per-frame instance, bone dual-quaternion palette, and raster descriptor uploads.

use std::ffi::c_void;

use crate::world::BoneDualQuat;

use super::{Buffer, Gpu, Handle, InstanceRec, Memory, INSTANCE_REC_BYTES};

const INITIAL_BONE_BYTES: u64 = 2048;
const BONE_REC_BYTES: usize = 32;

const _: () = assert!(std::mem::size_of::<BoneDualQuat>() == BONE_REC_BYTES);

fn palette_key(draw_key: u64, bytes: &[u8]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    // Large animated palettes get the same block boundaries on every machine.
    // Fold the ordered digests on the owner, including any partial final block.
    const BLOCK: usize = 1 << 20;
    let mut key = DefaultHasher::new();
    draw_key.hash(&mut key);
    if bytes.len() < 4 * BLOCK {
        bytes.hash(&mut key);
        return key.finish();
    }
    let count = bytes.len().div_ceil(BLOCK);
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(8)
        .min(count);
    let mut hashes = vec![0; count];
    let size = count.div_ceil(workers);
    let hash = |(group, output): (&[u8], &mut [u64])| {
        for (data, result) in group.chunks(BLOCK).zip(output) {
            let mut block = DefaultHasher::new();
            data.hash(&mut block);
            *result = block.finish();
        }
    };
    std::thread::scope(|scope| {
        let mut batches = bytes.chunks(size * BLOCK).zip(hashes.chunks_mut(size));
        let first = batches.next();
        for batch in batches {
            scope.spawn(move || hash(batch));
        }
        if let Some(batch) = first {
            hash(batch);
        }
    });
    hashes.hash(&mut key);
    key.finish()
}

/// Exact copy of the dynamic prefix in one retired flight. The corrective
/// tables at the other end of the buffer have independent keys.
#[derive(Default)]
pub(super) struct Palette {
    bytes: Vec<u8>,
    key: u64,
}

impl Palette {
    fn changed(&self, bytes: &[u8]) -> std::ops::Range<usize> {
        const BLOCK: usize = 4096;
        if self.bytes.len() != bytes.len() {
            let common = self.bytes.chunks_exact(BLOCK).zip(bytes.chunks_exact(BLOCK))
                .take_while(|(a, b)| a == b).count();
            return common * BLOCK..bytes.len();
        }
        let mut blocks = self.bytes.chunks(BLOCK).zip(bytes.chunks(BLOCK)).enumerate();
        let Some((first, _)) = blocks.find(|(_, (a, b))| a != b) else {
            return 0..0;
        };
        let last = blocks.rfind(|(_, (a, b))| a != b).map_or(first, |(i, _)| i);
        first * BLOCK..((last + 1) * BLOCK).min(bytes.len())
    }
}

impl Gpu {
    // Rebinding waits for both flights. Leave room for more visible draws
    // without asking for a descriptor larger than maxStorageBufferRange.
    fn grow_upload(&self, need: u64) -> Result<Buffer, String> {
        let share = self.light_families();
        let limit = u64::from(self.max_storage_range);
        if need > limit {
            return Err("upload exceeds Vulkan storage range".into());
        }
        let target = super::shapes::growth_target(need, limit);
        let allocate = |size| self.make_buffer_queues(size, 0x20, Memory::Upload, &share);
        match allocate(target) {
            Err(_) if target > need => allocate(need),
            other => other,
        }
    }

    pub(super) fn make_bone_buffers(&mut self, share: &[u32]) -> Result<(), String> {
        self.palettes = Default::default();
        self.table_keys = Default::default();
        self.bone_bufs = [
            self.make_buffer_queues(INITIAL_BONE_BYTES, 0x20, Memory::Upload, share)?,
            self.make_buffer_queues(INITIAL_BONE_BYTES, 0x20, Memory::Upload, share)?,
        ];
        let mut init = [0u8; BONE_REC_BYTES];
        let id = BoneDualQuat::IDENTITY;
        for (i, v) in id.real.into_iter().chain(id.dual).enumerate() {
            init[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
        }
        self.write_buffer(&self.bone_bufs[0], &init)?;
        self.write_buffer(&self.bone_bufs[1], &init)?;
        Ok(())
    }

    pub(super) fn destroy_bone_buffers(&mut self) {
        self.destroy_skin_cache();
        let mut bone_bufs =
            std::mem::replace(&mut self.bone_bufs, [Buffer::empty(), Buffer::empty()]);
        self.destroy_buffer(&mut bone_bufs[0]);
        self.destroy_buffer(&mut bone_bufs[1]);
    }

    pub(super) fn write_instances(&mut self, items: &[InstanceRec]) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(items.len() * INSTANCE_REC_BYTES);
        for item in items {
            for value in item
                .model
                .into_iter()
                .chain(item.color)
                .chain(item.atlas)
                .chain(item.normal_atlas)
                .chain(item.extra)
            {
                bytes.extend_from_slice(&value.to_ne_bytes());
            }
            for id in item.ids {
                bytes.extend_from_slice(&id.to_ne_bytes());
            }
        }
        self.lighting.draw_key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            // write_bones starts a fresh key for this frame. Retain it so a
            // driver-only pose change ends quiet lighting even for a still camera.
            if self.lighting.draw_key != 0 {
                self.lighting.draw_key.hash(&mut hasher);
            }
            bytes.hash(&mut hasher);
            hasher.finish()
        };
        let slot = self.flight;
        let need = u64::try_from(bytes.len()).map_err(|_| "instance buffer overflow".to_owned())?;
        if self.instance_bufs[slot].size < need {
            self.wait_all_inflight()?;
            let next = self.grow_upload(need.max(5120))?;
            let mut old = std::mem::replace(&mut self.instance_bufs[slot], next);
            self.destroy_buffer(&mut old);
            self.write_raster_sets()?;
        }
        self.write_buffer(&self.instance_bufs[slot], &bytes)?;
        Ok(())
    }

    pub(super) fn write_bones(&mut self, bones: &[BoneDualQuat], tables: &crate::correctives::Tables, reserved: usize) -> Result<(), String> {
        self.lighting.draw_key = 0;
        if bones.is_empty() && reserved == 0 {
            return Ok(());
        }
        // BoneDualQuat is repr(C), two adjacent [f32; 4] arrays with no
        // padding. The binding takes these native-endian bytes directly.
        let bytes = super::pod_slice(bones);
        let slot = self.flight;
        // Compute writes directly after the dynamic palettes, before the tables.
        let need = u64::try_from(bytes.len() + (reserved + tables.len) * BONE_REC_BYTES)
            .map_err(|_| "bone buffer overflow".to_owned())?
            .next_multiple_of(4096);
        if need > u64::from(self.max_storage_range) {
            return Err("palette exceeds Vulkan storage range".into());
        }
        if self.bone_bufs[slot].size < need {
            self.wait_all_inflight()?;
            let next = self.grow_upload(need.max(INITIAL_BONE_BYTES))?;
            self.palettes[slot].bytes.clear();
            self.table_keys[slot].clear();
            let mut old = std::mem::replace(&mut self.bone_bufs[slot], next);
            self.destroy_buffer(&mut old);
            self.write_raster_sets()?;
        }
        // The dynamic prefix plus compute reservations never overlap the
        // immutable suffix. Each flight keeps its own copy until layout changes.
        let keys = tables.entries.iter().map(|(table, _)| table.key);
        if self.table_keys[slot].iter().copied().ne(keys.clone()) {
            // Each table grows backwards from the same buffer end. The
            // common prefix retains both its contents and its offset.
            let common = self.table_keys[slot].iter().copied().zip(keys.clone())
                .take_while(|(old, new)| old == new).count();
            self.table_keys[slot].truncate(common);
            let buffer = &self.bone_bufs[slot];
            for (table, end) in &tables.entries[common..] {
                let back = u64::try_from(end * BONE_REC_BYTES).map_err(|_| "corrective table overflow")?;
                let offset = buffer.size / 32 * 32 - back;
                if let Err(error) = self.write_buffer_at(buffer, offset, super::pod_slice(&table.records)) {
                    // Earlier writes may overlap the previous, longer palette.
                    self.palettes[slot].bytes.clear();
                    return Err(error);
                }
            }
            self.table_keys[slot].extend(keys.skip(common));
        }
        let range = self.palettes[slot].changed(bytes);
        self.lighting.draw_key = if range.is_empty() && !bytes.is_empty() && self.palettes[slot].bytes.len() == bytes.len() {
            self.palettes[slot].key
        } else {
            let key = palette_key(0, bytes);
            if !range.is_empty() {
                let offset = u64::try_from(range.start).map_err(|_| "palette offset overflow")?;
                if let Err(error) = self.write_buffer_at(&self.bone_bufs[slot], offset, &bytes[range.clone()]) {
                    self.palettes[slot].bytes.clear();
                    return Err(error);
                }
            }
            let cache = &mut self.palettes[slot];
            cache.key = key;
            // Bound CPU storage for unusually large crowds.
            if bytes.len() <= 2 << 20 {
                cache.bytes.reserve_exact(bytes.len().saturating_sub(cache.bytes.len()));
                cache.bytes.resize(bytes.len(), 0);
                cache.bytes[range.clone()].copy_from_slice(&bytes[range]);
            } else {
                cache.bytes.clear();
            }
            key
        };
        if !tables.entries.is_empty() {
            self.lighting.draw_key = palette_key(self.lighting.draw_key, super::pod_slice(&self.table_keys[slot]));
        }
        Ok(())
    }

    pub(super) fn make_desc_layout(&self) -> Result<Handle, String> {
        #[repr(C)]
        struct Binding {
            binding: u32,
            kind: u32,
            count: u32,
            stages: u32,
            samplers: *const c_void,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            count: u32,
            bindings: *const Binding,
        }
        let bindings = [
            Binding {
                binding: 0,
                kind: 7,
                count: 1,
                stages: 0x1 | 0x10 | 0x20,
                samplers: std::ptr::null(),
            },
            Binding {
                binding: 2,
                kind: 7,
                count: 1,
                stages: 0x10,
                samplers: std::ptr::null(),
            },
            Binding {
                binding: 3,
                kind: 7,
                count: 1,
                stages: 0x1,
                samplers: std::ptr::null(),
            },
            // Atlas mode and base colour feed both displacement and shading.
            Binding {
                binding: 1,
                kind: 6,
                count: 1,
                stages: 0x1 | 0x10,
                samplers: std::ptr::null(),
            },
            Binding {
                binding: 4,
                kind: 1,
                count: 1,
                stages: 0x1 | 0x10,
                samplers: std::ptr::null(),
            },
            Binding {
                binding: 5,
                kind: 7,
                count: 1,
                stages: 0x10 | 0x20,
                samplers: std::ptr::null(),
            },
            // GI G-buffer (gbuffer.frag writes it).
            Binding {
                binding: 6,
                kind: 7,
                count: 1,
                stages: 0x10,
                samplers: std::ptr::null(),
            },
            // Device-local normal atlas. Same readers as binding 4.
            Binding {
                binding: 7,
                kind: 1,
                count: 1,
                stages: 0x10,
                samplers: std::ptr::null(),
            },
            // Vertex skin palettes and fragment terrain cover share the upload.
            Binding {
                binding: 8,
                kind: 7,
                count: 1,
                stages: 0x1 | 0x10 | 0x20,
                samplers: std::ptr::null(),
            },
            // Device-local post-skin transforms shared by all vertex passes.
            Binding {
                binding: 9,
                kind: 7,
                count: 1,
                stages: 0x1 | 0x20,
                samplers: std::ptr::null(),
            },
            // Textured 2D UI overlay atlas (RGBA8888, overlay.frag binding 10).
            Binding {
                binding: 10,
                kind: 7,
                count: 1,
                stages: 0x10,
                samplers: std::ptr::null(),
            },
            // The same completed surface field as the cone trace.
            Binding {
                binding: 11,
                kind: 7,
                count: 1,
                stages: 0x10,
                samplers: std::ptr::null(),
            },
            Binding {
                binding: 12,
                kind: 7,
                count: 1,
                stages: 0x10,
                samplers: std::ptr::null(),
            },
        ];
        let info = Info {
            s_type: 32,
            next: std::ptr::null(),
            flags: 0,
            count: u32::try_from(bindings.len()).unwrap_or_default(),
            bindings: bindings.as_ptr(),
        };
        let mut layout = std::ptr::null_mut();
        unsafe {
            super::check(
                (self.fns.create_desc_layout)(
                    self.device,
                    std::ptr::from_ref(&info).cast(),
                    std::ptr::null(),
                    &mut layout,
                ),
                "descriptor layout",
            )?;
        }
        Ok(layout)
    }

    pub(super) fn write_descriptors(
        &self,
        set: Handle,
        scene: &Buffer,
        instances: &Buffer,
        bones: &Buffer,
        transforms: &Buffer,
    ) -> Result<(), String> {
        #[repr(C)]
        struct BufInfo {
            buffer: Handle,
            offset: u64,
            range: u64,
        }
        #[repr(C)]
        struct ImageInfo {
            sampler: Handle,
            view: Handle,
            layout: u32,
        }
        #[repr(C)]
        struct Write {
            s_type: i32,
            next: *const c_void,
            set: Handle,
            binding: u32,
            element: u32,
            count: u32,
            kind: u32,
            image: *const c_void,
            buffer: *const BufInfo,
            texel: *const c_void,
        }
        let buf = |buffer: Handle| BufInfo {
            buffer,
            offset: 0,
            range: u64::MAX,
        };
        let gbuf = if self.lighting.gbuf.buffer.is_null() {
            self.mesh_field.buffer
        } else {
            self.lighting.gbuf.buffer
        };
        let overlay_atlas = if self.overlay_atlas_buf.buffer.is_null() {
            self.particle_buf.buffer
        } else {
            self.overlay_atlas_buf.buffer
        };
        let field = |buffer: Handle| buf(if buffer.is_null() { self.mesh_field.buffer } else { buffer });
        let infos = [
            buf(scene.buffer),
            buf(self.particle_buf.buffer),
            buf(instances.buffer),
            buf(self.mesh_field.buffer),
            buf(gbuf),
            buf(bones.buffer),
            buf(transforms.buffer),
            buf(overlay_atlas),
            field(self.cone.table.buffer),
            field(self.cone.coarse.buffer),
        ];
        let mode = BufInfo {
            buffer: self.atlas_mode.buffer,
            offset: 0,
            range: super::atlas::MODE_SIZE,
        };
        let color_info = ImageInfo {
            sampler: self.atlas_sampler,
            view: self.sampled_color.view,
            layout: 1,
        };
        let normal_info = ImageInfo {
            sampler: self.atlas_sampler,
            view: self.sampled_normal.view,
            layout: 1,
        };
        let ssbo = |binding: u32, info: &BufInfo| Write {
            s_type: 35,
            next: std::ptr::null(),
            set,
            binding,
            element: 0,
            count: 1,
            kind: 7,
            image: std::ptr::null(),
            buffer: info,
            texel: std::ptr::null(),
        };
        let sampled = |binding: u32, info: &ImageInfo| Write {
            s_type: 35,
            next: std::ptr::null(),
            set,
            binding,
            element: 0,
            count: 1,
            kind: 1,
            image: std::ptr::from_ref(info).cast::<c_void>(),
            buffer: std::ptr::null(),
            texel: std::ptr::null(),
        };
        let writes = [
            ssbo(0, &infos[0]),
            ssbo(2, &infos[1]),
            ssbo(3, &infos[2]),
            ssbo(5, &infos[3]),
            ssbo(6, &infos[4]),
            ssbo(8, &infos[5]),
            ssbo(9, &infos[6]),
            ssbo(10, &infos[7]),
            ssbo(11, &infos[8]),
            ssbo(12, &infos[9]),
            Write {
                s_type: 35,
                next: std::ptr::null(),
                set,
                binding: 1,
                element: 0,
                count: 1,
                kind: 6,
                image: std::ptr::null(),
                buffer: &mode,
                texel: std::ptr::null(),
            },
            sampled(4, &color_info),
            sampled(7, &normal_info),
        ];
        unsafe {
            (self.fns.update_desc)(
                self.device,
                u32::try_from(writes.len()).unwrap_or(0),
                writes.as_ptr().cast::<u8>(),
                0,
                std::ptr::null(),
            );
        }
        Ok(())
    }
}

#[test]
fn palette_layout_is_two_native_endian_vec4s_per_bone() {
    let bones = [
        BoneDualQuat::IDENTITY,
        BoneDualQuat {
            real: [-0.0, -1.25, 0.5, 0.75],
            dual: [2.0, 3.0, -4.0, 5.0],
        },
    ];
    let expected = bones
        .iter()
        .flat_map(|bone| bone.real.into_iter().chain(bone.dual))
        .flat_map(f32::to_ne_bytes)
        .collect::<Vec<_>>();
    assert_eq!(super::pod_slice(&bones), expected);
}

#[test]
fn every_palette_block_including_the_tail_affects_the_draw_key() {
    let mut bytes = vec![0; (4 << 20) + 17];
    let initial = palette_key(10, &bytes);
    assert_eq!(palette_key(10, &bytes), initial);
    assert_ne!(palette_key(11, &bytes), initial);
    for index in [0, (1 << 20) - 1, 1 << 20, 2 << 20, 3 << 20, bytes.len() - 1] {
        bytes[index] = 7;
        assert_ne!(palette_key(10, &bytes), initial);
        bytes[index] = 0;
    }
}

#[test]
fn palette_upload_covers_edits_in_both_flights_and_the_partial_tail() {
    let mut first = Palette::default();
    let second = Palette::default();
    let mut bytes = vec![0; 3 * 4096 + BONE_REC_BYTES];
    assert_eq!(first.changed(&bytes), 0..bytes.len());
    first.bytes.clone_from(&bytes);
    assert!(first.changed(&bytes).is_empty());
    assert_eq!(second.changed(&bytes), 0..bytes.len());
    bytes[4096] = 1;
    assert_eq!(first.changed(&bytes), 4096..8192);
    bytes[3 * 4096] = 2;
    let dirty = first.changed(&bytes);
    assert_eq!(dirty, 4096..bytes.len());
    first.bytes[dirty.clone()].copy_from_slice(&bytes[dirty]);
    assert_eq!(first.bytes, bytes);
    bytes.truncate(2 * 4096 + BONE_REC_BYTES);
    assert_eq!(first.changed(&bytes), 8192..bytes.len());
    bytes.truncate(2 * BONE_REC_BYTES);
    assert_eq!(first.changed(&bytes), 0..bytes.len());
}
