//! Host-visible bytes for one recording of a reused command buffer.
//!
//! The slot is reset after that buffer's fence has retired. The allocation
//! stays, so a steady frame does not call `vkAllocateMemory` again.

use super::{check, copy_buffer, copy_to_mapped, Buffer, Gpu, GpuVertex, Memory};

pub(super) struct Staged {
    pub(super) buffer: Buffer,
    pub(super) mapped: *mut u8,
}

impl Staged {
    pub(super) fn empty() -> Self {
        Self {
            buffer: Buffer::empty(),
            mapped: std::ptr::null_mut(),
        }
    }
}

pub(super) struct Slot {
    pub(super) main: Staged,
    pub(super) cursor: u64,
    pub(super) filled: u64,
    pub(super) overflow: Vec<Staged>,
}

impl Slot {
    fn empty() -> Self {
        Self {
            main: Staged::empty(),
            cursor: 0,
            filled: 0,
            overflow: Vec::new(),
        }
    }
}

pub(super) struct StageSet {
    pub(super) slots: [Slot; 6],
}

impl StageSet {
    pub(super) fn empty() -> Self {
        Self {
            slots: [Slot::empty(), Slot::empty(), Slot::empty(), Slot::empty(), Slot::empty(), Slot::empty()],
        }
    }
}

impl Gpu {
    pub(super) fn upload_parts(
        &mut self,
        verts: &[GpuVertex],
        water: &[GpuVertex],
    ) -> Result<(), String> {
        let prefix = std::mem::size_of_val(verts);
        let tail = std::mem::size_of_val(water);
        let bytes = (prefix + tail) as u64;
        if bytes == 0 {
            return Ok(());
        }
        if self.vertex.size < bytes {
            unsafe {
                if !self.vertex.buffer.is_null() {
                    (self.fns.destroy_buffer)(self.device, self.vertex.buffer, std::ptr::null());
                    (self.fns.free_mem)(self.device, self.vertex.memory, std::ptr::null());
                }
            }
            self.vertex = self.make_buffer(bytes.max(1024), 0x80, Memory::Upload)?;
            self.vertices[self.flight] = copy_buffer(&self.vertex);
        }
        unsafe {
            let mut mapped = std::ptr::null_mut();
            check(
                (self.fns.map_mem)(self.device, self.vertex.memory, 0, bytes, 0, &mut mapped),
                "map vertices",
            )?;
            // Map once. The water slice follows the dynamic and overlay vertices
            // directly, without another frame-sized temporary on the CPU.
            let dst = mapped as *mut u8;
            copy_to_mapped(dst, verts.as_ptr().cast(), prefix);
            if tail != 0 {
                copy_to_mapped(dst.add(prefix), water.as_ptr().cast(), tail);
            }
            (self.fns.unmap_mem)(self.device, self.vertex.memory);
        }
        Ok(())
    }
}
