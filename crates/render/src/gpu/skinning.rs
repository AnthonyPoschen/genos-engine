//! Per-frame instance, bone dual-quaternion palette, and raster descriptor uploads.

use std::ffi::c_void;

use crate::world::BoneDualQuat;

use super::{Buffer, Gpu, Handle, InstanceRec, Memory, INSTANCE_REC_BYTES};

const INITIAL_BONE_BYTES: u64 = 2048;
const BONE_REC_BYTES: usize = 32;

const _: () = assert!(std::mem::size_of::<BoneDualQuat>() == BONE_REC_BYTES);

impl Gpu {
    pub(super) fn make_bone_buffers(&mut self, share: &[u32]) -> Result<(), String> {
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
            bytes.hash(&mut hasher);
            hasher.finish()
        };
        let slot = self.flight;
        let need = u64::try_from(bytes.len()).map_err(|_| "instance buffer overflow".to_owned())?;
        if self.instance_bufs[slot].size < need {
            self.wait_all_inflight()?;
            let share = self.light_families();
            let next = self.make_buffer_queues(
                need.max(5120),
                0x20,
                Memory::Upload,
                &share,
            )?;
            let mut old = std::mem::replace(&mut self.instance_bufs[slot], next);
            self.destroy_buffer(&mut old);
            self.write_raster_sets()?;
        }
        self.write_buffer(&self.instance_bufs[slot], &bytes)?;
        Ok(())
    }

    pub(super) fn write_bones(&mut self, bones: &[BoneDualQuat], reserved: usize) -> Result<(), String> {
        if bones.is_empty() && reserved == 0 {
            return Ok(());
        }
        let mut bytes = Vec::with_capacity(bones.len() * BONE_REC_BYTES);
        for bone in bones {
            for value in bone.real.into_iter().chain(bone.dual) {
                bytes.extend_from_slice(&value.to_ne_bytes());
            }
        }
        self.lighting.draw_key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            self.lighting.draw_key.hash(&mut hasher);
            bytes.hash(&mut hasher);
            hasher.finish()
        };
        let slot = self.flight;
        // The CPU writes the prefix. Compute owns the reserved suffix for this flight.
        let need = u64::try_from(bytes.len() + reserved * BONE_REC_BYTES)
            .map_err(|_| "bone buffer overflow".to_owned())?
            .next_multiple_of(4096);
        if need > u64::from(self.max_storage_range) {
            return Err("palette exceeds Vulkan storage range".into());
        }
        if self.bone_bufs[slot].size < need {
            self.wait_all_inflight()?;
            let share = self.light_families();
            let next = self.make_buffer_queues(
                need.max(INITIAL_BONE_BYTES),
                0x20,
                Memory::Upload,
                &share,
            )?;
            let mut old = std::mem::replace(&mut self.bone_bufs[slot], next);
            self.destroy_buffer(&mut old);
            self.write_raster_sets()?;
        }
        if !bytes.is_empty() {
            self.write_buffer(&self.bone_bufs[slot], &bytes)?;
        }
        Ok(())
    }

    pub(super) fn write_descriptors(
        &self,
        set: Handle,
        scene: &Buffer,
        instances: &Buffer,
        bones: &Buffer,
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
        let infos = [
            buf(scene.buffer),
            buf(self.particle_buf.buffer),
            buf(instances.buffer),
            buf(self.mesh_field.buffer),
            buf(gbuf),
            buf(bones.buffer),
        ];
        let mode = BufInfo {
            buffer: self.atlas_mode.buffer,
            offset: 0,
            range: 16,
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
