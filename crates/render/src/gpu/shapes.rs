use super::{traffic, Buffer, DrawSpan, Gpu, GpuVertex, Memory};
use crate::pool::MeshPool;

const STRIDE: u64 = std::mem::size_of::<GpuVertex>() as u64;
const USAGE: u32 = 0x80 | 0x2 | 0x1;

fn growth_target(required: u64, available: u64) -> u64 {
    let spare = (required / 4).min(128 << 20);
    required
        .saturating_add(spare)
        .max(4096)
        .min(available)
        .max(required)
}

impl Gpu {
    pub(super) fn upload_shapes(
        &mut self,
        pool: &mut MeshPool,
        draws: &mut [DrawSpan],
    ) -> Result<(), String> {
        let span = std::mem::size_of_val(pool.vertices()) as u64;
        let compact = span > self.shapes.size && pool.fragmented();
        if compact {
            let relocate = pool.compact();
            for draw in draws.iter_mut().filter(|d| d.shapes) {
                draw.first = relocate(draw.first);
            }
        }
        let verts = pool.vertices();
        let bytes = std::mem::size_of_val(verts) as u64;
        let grow = bytes > self.shapes.size;
        if compact || grow || self.presented.is_multiple_of(300) {
            eprintln!("gpu_shapes frame={} live_bytes={} shared_bytes={} span_bytes={span} capacity_bytes={} compact={compact} grow={grow}",
                self.presented, pool.live_vertices()*STRIDE, pool.shared_vertices()*STRIDE, self.shapes.size);
        }
        let dirty = pool.dirty();
        if verts.is_empty() || (!grow && dirty.is_empty()) {
            return Ok(());
        }
        if grow
            || compact
            || dirty
                .iter()
                .any(|(offset, _)| *offset < self.shapes_submitted)
        {
            self.wait_all_inflight()?;
        }
        if grow {
            let mut next = self.grow_shapes(bytes)?;
            let result = if self.shapes.buffer.is_null() || compact {
                self.upload_packed_shapes(&next, verts)
            } else {
                self.upload_verts_to_device(&next, verts, dirty, true)
            };
            if let Err(err) = result {
                self.destroy_buffer(&mut next);
                return Err(err);
            }
            let mut old = std::mem::replace(&mut self.shapes, next);
            self.destroy_buffer(&mut old);
        } else if compact {
            self.upload_packed_shapes(&self.shapes, verts)?;
        } else {
            self.upload_verts_to_device(&self.shapes, verts, dirty, false)?;
        }
        self.shapes_submitted =
            u32::try_from(verts.len()).map_err(|_| "shape vertex count overflow")?;
        Ok(())
    }

    fn grow_shapes(&mut self, required: u64) -> Result<Buffer, String> {
        let available =
            self.heap_override
                .or_else(|| self.heap_usage())
                .map_or(required, |(budget, usage)| {
                    budget
                        .saturating_sub(usage)
                        .saturating_sub(self.vram.headroom)
                });
        if available >= required {
            match self.make_buffer(growth_target(required, available), USAGE, Memory::Device) {
                Err(err) if err == "out of device memory" => {}
                result => return result,
            }
        }
        let mut old = std::mem::replace(&mut self.shapes, Buffer::empty());
        self.destroy_buffer(&mut old);
        self.shapes_submitted = 0;
        traffic::free_parked(self.device);
        self.make_buffer(required, USAGE, Memory::Device)
    }

    fn upload_packed_shapes(&self, dst: &Buffer, verts: &[GpuVertex]) -> Result<(), String> {
        let chunk = (32 << 20) / std::mem::size_of::<GpuVertex>();
        for start in (0..verts.len()).step_by(chunk) {
            let count = chunk.min(verts.len() - start);
            let offset = u32::try_from(start).map_err(|_| "shape offset overflow")?;
            let len = u32::try_from(count).map_err(|_| "shape count overflow")?;
            self.upload_verts_to_device(dst, verts, &[(offset, len)], false)?;
        }
        Ok(())
    }
}
