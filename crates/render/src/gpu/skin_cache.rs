//! Cache one rigid transform per corrected binding, independent of triangle
//! corners, clothing layers, view and raster pass. A zero output offset always
//! selects the vertex implementation, including under memory pressure.

use std::ptr::{from_ref, null, null_mut};

use super::particle_pass::{create_pipe_layout, destroy_pipe, memory_barrier, COMPUTE_STAGE};
use super::{Buffer, Gpu, Handle, Memory, Renderer, SKIN_CACHE_SPV};
use crate::{correctives::Tables, BoneDualQuat};

const STRIDE: u32 = 32;
const LANES: u32 = 128;
const COMPUTE_SHADER: u32 = 0x20;
const VERTEX_STAGE: u32 = 0x8;

#[derive(Default)]
pub(super) struct Cache {
    disabled: bool,
    failure: Option<String>,
    layout: Handle,
    pipe: Handle,
    buffers: [Option<Buffer>; 2],
    jobs: Vec<(u32, u32)>,
    vertices: u32,
}

impl Cache {
    pub(super) fn output<'a>(&'a self, slot: usize, placeholder: &'a Buffer) -> &'a Buffer {
        self.buffers[slot].as_ref().unwrap_or(placeholder)
    }

    fn schedule(&mut self, bones: &mut [BoneDualQuat], jobs: &[(u32, u32)], capacity: u32) {
        for &(base, count) in jobs {
            if count == 0 || count > capacity - self.vertices {
                continue;
            }
            let Some(header) = usize::try_from(base).ok().and_then(|n| bones.get_mut(n)) else {
                continue;
            };
            if header.real[1].to_bits() != count || header.dual[0].to_bits() != 0 {
                continue;
            }
            header.dual[0] = f32::from_bits(self.vertices + 1);
            self.jobs.push((base, count.div_ceil(LANES)));
            self.vertices += count;
        }
    }
}

impl Renderer {
    /// Number of corrected bindings computed once for the last submitted pose set.
    #[must_use]
    pub fn skin_cache_vertices(&self) -> u32 {
        self.gpu.skin_cache.vertices
    }

    /// Use the compute pass when available. Disable for a direct vertex reference.
    pub fn set_skin_cache_enabled(&mut self, enabled: bool) {
        self.gpu.skin_cache.disabled = !enabled;
        self.gpu.skin_cache.failure = None;
    }

    /// Why the cache fell back to per-corner skinning, if creation failed.
    #[must_use]
    pub fn skin_cache_failure(&self) -> Option<&str> {
        self.gpu.skin_cache.failure.as_deref()
    }
}

impl Gpu {
    fn create_skin_pipe(&mut self) -> Result<(), String> {
        let layout = create_pipe_layout(self, self.desc_layout, 4, COMPUTE_SHADER)?;
        self.skin_cache.layout = layout;
        self.skin_cache.pipe = self.make_compute_pipe(SKIN_CACHE_SPV, layout, "skin cache")?;
        Ok(())
    }

    pub(super) fn prepare_skin_cache(
        &mut self,
        bones: &mut [BoneDualQuat],
        tables: &Tables,
    ) -> Result<(), String> {
        self.schedule_skin_cache(bones, tables)?;
        if self.presented.is_multiple_of(300) && !tables.entries.is_empty() {
            tables.report();
            let requested: u64 = tables.jobs.iter().map(|&(_, n)| u64::from(n)).sum();
            let cache = &self.skin_cache;
            eprintln!(
                "skin_cache frame={} jobs={} vertices={} requested={requested} disabled={} error={}",
                self.presented, cache.jobs.len(),
                cache.vertices,
                cache.disabled,
                cache.failure.as_deref().unwrap_or("none")
            );
        }
        Ok(())
    }

    fn schedule_skin_cache(
        &mut self,
        bones: &mut [BoneDualQuat],
        tables: &Tables,
    ) -> Result<(), String> {
        let cache = &mut self.skin_cache;
        cache.vertices = 0;
        cache.jobs.clear();
        if cache.disabled || cache.failure.is_some() || tables.jobs.is_empty() {
            return Ok(());
        }
        if cache.pipe.is_null() {
            if let Err(error) = self.create_skin_pipe() {
                self.destroy_skin_cache();
                self.skin_cache.failure = Some(error);
                return Ok(());
            }
        }
        let slot = self.flight;
        let capacity = self.max_storage_range / STRIDE;
        let count = tables
            .jobs
            .iter()
            .fold(0u32, |n, &(_, len)| n.saturating_add(len))
            .min(capacity);
        let need = u64::from(count * STRIDE);
        if need == 0 {
            return Ok(());
        }
        if self.skin_cache.buffers[slot]
            .as_ref()
            .is_none_or(|b| b.size < need)
        {
            let size = super::shapes::growth_target(need, u64::from(self.max_storage_range));
            let allocate = |bytes| self.make_buffer(bytes, 0x20, Memory::Device);
            let next = match allocate(size) {
                Err(_) if size > need => allocate(need),
                result => result,
            };
            let next = match next {
                Ok(next) => next,
                Err(error) => {
                    self.skin_cache.failure = Some(error);
                    return Ok(());
                }
            };
            // This flight was retired before palette upload. Do not update the
            // other flight's descriptor set while its commands are in use.
            if let Some(mut old) = self.skin_cache.buffers[slot].replace(next) {
                self.destroy_buffer(&mut old);
            }
            self.write_descriptors(
                self.raster_sets[slot],
                &self.frame_scene[slot],
                &self.instance_bufs[slot],
                &self.bone_bufs[slot],
                self.skin_cache.output(slot, &self.bone_bufs[slot]),
            )?;
        }
        self.skin_cache.schedule(bones, &tables.jobs, count);
        Ok(())
    }

    pub(super) fn record_skin_cache(&self) {
        let cache = &self.skin_cache;
        if cache.jobs.is_empty() {
            return;
        }
        // SAFETY: Each dispatch reads this retired flight's uploaded palette
        // and writes a disjoint, capacity-checked slice of its transform buffer.
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, cache.pipe);
            (self.fns.cmd_bind_set)(
                self.cmd,
                1,
                cache.layout,
                0,
                1,
                from_ref(&self.raster_sets[self.flight]),
                0,
                null(),
            );
            for (base, groups) in &cache.jobs {
                (self.fns.cmd_push)(
                    self.cmd,
                    cache.layout,
                    COMPUTE_SHADER,
                    0,
                    4,
                    from_ref(base).cast(),
                );
                (self.fns.cmd_dispatch)(self.cmd, *groups, 1, 1);
            }
        }
        memory_barrier(self, COMPUTE_STAGE, COMPUTE_STAGE | VERTEX_STAGE, 0x40, 0x20);
    }

    pub(super) fn destroy_skin_cache(&mut self) {
        let mut cache = std::mem::take(&mut self.skin_cache);
        destroy_pipe(
            self,
            null_mut(),
            cache.pipe,
            cache.layout,
            null_mut(),
            null_mut(),
        );
        for buffer in cache.buffers.iter_mut().flatten() {
            self.destroy_buffer(buffer);
        }
    }
}

#[test]
fn an_oversized_pose_falls_back_without_overlapping_other_cache_ranges() {
    let mut cache = Cache::default();
    let mut bones = [3, 900, 129].map(|n| BoneDualQuat {
        real: [0., f32::from_bits(n), 0., 0.],
        dual: [0.; 4],
    });
    cache.schedule(&mut bones, &[(0, 3), (1, 900), (2, 129)], 132);
    assert_eq!(cache.vertices, 132);
    assert_eq!(cache.jobs, [(0, 1), (2, 2)]);
    assert_eq!(bones.map(|b| b.dual[0].to_bits()), [1, 0, 4]);
}
