use super::{traffic, Buffer, BufferCopy, DrawSpan, Gpu, GpuVertex, Memory, Renderer};
use crate::pool::MeshPool;

pub(super) const STRIDE: u64 = std::mem::size_of::<GpuVertex>() as u64;
const USAGE: u32 = 0x80 | 0x40 | 0x2 | 0x1; // vertex, index, transfer dst/src

pub(super) fn growth_target(required: u64, available: u64) -> u64 {
    let spare = (required / 4).min(128 << 20);
    required
        .saturating_add(spare)
        .max(4096)
        .min(available)
        .max(required)
}

fn radius_m(budget: genos_load::VramBudget, horizon_m: f32) -> f32 {
    let available = budget.ceiling().saturating_sub(budget.heap_usage);
    let full = (budget.heap_budget / 4).max(1);
    let scaled = available.min(full).saturating_mul(1024) / full;
    let fraction = f32::from(u16::try_from(scaled).unwrap_or(1024)) / 1024.0;
    horizon_m.max(crate::pool::LOCALITY_M) * fraction * fraction
}

impl Renderer {
    pub(super) fn resident_shape(
        &mut self,
        key: u64,
        world: &crate::World,
        source: &crate::pack::ShapeSource,
    ) -> Option<crate::pool::Block> {
        if self.shapes.contains(key) {
            return self.shapes.use_mesh(key, &[]);
        }
        if let crate::pack::ShapeSource::MeshRef { object_index, .. } = source {
            let kind = &world.objects.get(*object_index)?.kind;
            if let crate::DrawKind::Terrain { patch, .. } = kind {
                return self.shapes.insert_packed(key, &patch.vertices);
            }
            let local = crate::pack::build_shape(world, source);
            if matches!(kind, crate::DrawKind::SkinnedMesh { .. }) {
                return self.shapes.insert_skinned(key, &local);
            }
            if matches!(kind, crate::DrawKind::Mesh { surface, .. }
                if !surface.is_some_and(|slot| world.plants.contains_key(&slot)))
            {
                return self.shapes.insert_static(key, &local);
            }
            return self.shapes.use_mesh(key, &local);
        }
        self.shapes.use_mesh(key, &crate::pack::build_shape(world, source))
    }

    /// CPU visibility work for the last frame, or GPU counters after a capture.
    #[must_use]
    pub fn plant_cull_stats(&self) -> crate::foliage::PlantCullStats {
        self.plant_stats
    }

    /// Plant draws, placements and triangles submitted per raster projection
    /// on the last frame. Row zero is the main view, row one the native lens.
    /// Count the colour pass once, excluding the matching depth prepass.
    /// Indirect counts are available only after readback. Other GPU frames
    /// return zeros so the diagnostic never inserts a wait into gameplay.
    #[must_use]
    pub fn plant_raster_counts(&self) -> [[u64; 3]; 2] {
        let mut totals = [[0; 3]; 2];
        if self.gpu.plants.active && self.plant_stats.indirect_commands == 0 {
            return totals;
        }
        for draw in self.gpu.draws.iter().filter(|d| d.plants && d.count > 0) {
            for (row, copies) in totals.iter_mut().zip([draw.copies - draw.lens_only, draw.lens_copies]) {
                if copies > 0 {
                    row[0] += 1;
                    row[1] += u64::from(copies);
                    row[2] += u64::from(copies) * u64::from(draw.count / 3);
                }
            }
        }
        totals
    }

    /// Cumulative bytes sent from the CPU to the shared shape buffer.
    #[must_use]
    pub fn shape_upload_bytes(&self) -> u64 {
        self.gpu.shape_upload_bytes
    }

    pub(super) fn retain_nearby_shapes(&mut self, world: &crate::World, eye: [f32; 3]) -> f32 {
        let radius = radius_m(self.gpu.vram, world.terrain_horizon_m);
        let spare = self.memory.limit().saturating_sub(self.memory.accounted());
        let available = self
            .gpu
            .vram
            .ceiling()
            .saturating_sub(self.gpu.vram.heap_usage);
        let room = self
            .gpu
            .shapes
            .size
            .saturating_add(available)
            .saturating_sub(self.memory.accounted());
        let candidates = self
            .shape_keys
            .iter()
            .zip(&world.objects)
            .filter_map(|(key, object)| {
                let key = (*key)?;
                if object.hidden || matches!(&object.kind, crate::DrawKind::Terrain { patch, .. } if patch.key != key) {
                    return None;
                }
                let bounds = object.live_bounds(&world.scene);
                let mut squared = 0.0;
                for (axis, coordinate) in eye.iter().enumerate() {
                    let gap =
                        ((coordinate - bounds.center[axis]).abs() - bounds.half[axis]).max(0.0);
                    squared += gap * gap;
                }
                Some((key, squared.sqrt()))
            });
        self.shapes
            .keep_nearby(candidates, eye, radius, spare.min(room) / STRIDE);
        radius
    }
}

impl Gpu {
    pub(super) fn upload_shapes(
        &mut self,
        pool: &mut MeshPool,
        draws: &mut [DrawSpan],
        radius: f32,
    ) -> Result<(), String> {
        let span = u64::from(pool.span()) * STRIDE;
        let shrink = radius <= 0.0
            && self
                .shapes
                .size
                .saturating_sub(pool.live_vertices() * STRIDE)
                > 64 << 20;
        // A moving relief patch briefly leaves holes while older frames retire.
        // Copy on device if those holes fit within normal growth slack.
        let live = pool.live_vertices() * STRIDE;
        let compact = (span > self.shapes.size || shrink)
            && pool.fragmented()
            && (shrink
                || span > growth_target(live, u64::MAX)
                || self.shape_room().unwrap_or(0) < span);
        let mut resident = Vec::new();
        if compact {
            let relocate = pool.compact(|src, dst, count| {
                resident.push(BufferCopy {
                    src: u64::from(src) * STRIDE,
                    dst: u64::from(dst) * STRIDE,
                    size: u64::from(count) * STRIDE,
                });
            });
            for draw in draws.iter_mut().filter(|d| d.shapes) {
                draw.first = relocate(draw.first);
            }
        }
        let bytes = u64::from(pool.span()) * STRIDE;
        i32::try_from(pool.span()).map_err(|_| "shape vertex base exceeds Vulkan signed offset")?;
        let grow = bytes > self.shapes.size;
        if compact || grow || shrink || self.presented.is_multiple_of(300) {
            let shared = pool.shared_vertices() * STRIDE;
            let cached = pool.retained_vertices() * STRIDE;
            let (indexed_corners, indexed_vertices) = pool.indexed_counts();
            eprintln!("gpu_shapes frame={} live_bytes={live} shared_bytes={shared} span_bytes={span} capacity_bytes={} cached_bytes={cached} radius_m={radius} uploaded_bytes={} compact={compact} grow={grow} shrink={shrink} indexed_corners={indexed_corners} indexed_vertices={indexed_vertices}",
                self.presented, self.shapes.size, self.shape_upload_bytes);
        }
        let dirty = pool.dirty();
        let replace = grow || shrink || compact;
        if !replace && dirty.is_empty() {
            return Ok(());
        }
        if replace || dirty.iter().any(|(offset, _)| *offset < self.shapes_submitted) {
            self.wait_all_inflight()?;
        }
        if bytes == 0 {
            self.release_shapes();
            return Ok(());
        }
        if replace {
            if !compact && self.shapes_submitted > 0 {
                resident.push(BufferCopy {
                    src: 0,
                    dst: 0,
                    size: bytes.min(u64::from(self.shapes_submitted) * STRIDE),
                });
            }
            let mut next = self.replace_shape_buffer(bytes, grow && !shrink, !resident.is_empty())?;
            if let Err(err) = self.upload_shape_batches(&next, pool, &resident) {
                self.release_shapes();
                self.destroy_buffer(&mut next);
                return Err(err);
            }
            let mut old = std::mem::replace(&mut self.shapes, next);
            self.destroy_buffer(&mut old);
        } else {
            self.upload_shape_batches(&self.shapes, pool, &[])?;
        }
        let uploaded = std::mem::size_of_val(pool.pending()) as u64;
        self.shape_upload_bytes = self.shape_upload_bytes.saturating_add(uploaded);
        self.shapes_submitted = pool.span();
        Ok(())
    }

    fn shape_buffer(&self, bytes: u64) -> Result<Buffer, String> {
        let mut buffer = self.make_buffer(bytes, USAGE, Memory::Device)?;
        // Vulkan allocation padding is outside the range of the bound buffer.
        buffer.size = bytes;
        Ok(buffer)
    }

    fn shape_room(&self) -> Option<u64> {
        self.heap_override
            .or_else(|| self.heap_usage())
            .map(|(budget, usage)| {
                budget
                    .saturating_sub(usage)
                    .saturating_sub(self.vram.headroom)
            })
    }

    fn replace_shape_buffer(&mut self, required: u64, grow: bool, preserve: bool) -> Result<Buffer, String> {
        let available = self.shape_room().unwrap_or(required);
        if available >= required {
            let size = if grow { growth_target(required, available) } else { required };
            match self.shape_buffer(size) {
                Err(err) if err == "out of device memory" => {}
                result => return result,
            }
        }
        // Only the allocation retry needs a temporary host-visible copy.
        let mut saved = Buffer::empty();
        let submitted = self.shapes_submitted;
        if preserve {
            let bytes = u64::from(submitted) * STRIDE;
            saved = self.make_buffer(bytes, 0x3, Memory::Staging)?;
            if let Err(error) = self.record_region_copy(self.shapes.buffer, saved.buffer, &[(0, bytes)]) {
                self.destroy_buffer(&mut saved);
                return Err(error);
            }
        }
        self.release_shapes();
        match self.shape_buffer(required) {
            Ok(next) => {
                self.shapes = saved;
                self.shapes_submitted = submitted;
                Ok(next)
            }
            Err(error) => {
                self.destroy_buffer(&mut saved);
                Err(error)
            }
        }
    }

    fn release_shapes(&mut self) {
        let mut old = std::mem::replace(&mut self.shapes, Buffer::empty());
        self.destroy_buffer(&mut old);
        self.shapes_submitted = 0;
        traffic::free_parked(self.device);
    }

    fn upload_shape_batches(&self, dst: &Buffer, pool: &MeshPool, mut resident: &[BufferCopy]) -> Result<(), String> {
        let chunk = (32 << 20) / std::mem::size_of::<GpuVertex>();
        let mut records = pool.pending();
        let mut spans = Vec::new();
        let mut used = 0;
        for &(mut offset, mut count) in pool.dirty() {
            while count > 0 {
                let len = count.min(u32::try_from(chunk - used).unwrap_or(u32::MAX));
                spans.push((offset, len));
                used += len as usize;
                count -= len;
                offset += len;
                if used == chunk {
                    self.upload_verts_to_device(dst, &records[..used], &spans, resident)?;
                    resident = &[];
                    records = &records[used..];
                    spans.clear();
                    used = 0;
                }
            }
        }
        if !records.is_empty() || !resident.is_empty() {
            self.upload_verts_to_device(dst, records, &spans, resident)?;
        }
        Ok(())
    }
}

impl DrawSpan {
    pub(super) fn shape(
        block: crate::pool::Block,
        hidden: &[[u32; 2]],
        plants: bool,
        copies: u32,
        instance: u32,
    ) -> impl Iterator<Item = Self> {
        // Keep first in pool slots for compaction. Index offsets stay local
        // to the block so hidden spans can move with their vertex prefix.
        crate::pack::shown_spans(0, block.count, hidden).into_iter().map(move |(start, count)| {
            let index_bytes = block.vertices.map(|n| STRIDE * u64::from(n) + 4 * u64::from(start));
            Self {
                plants,
                lens_only: 0,
                lens_copies: 0,
                first_copy: 0,
                copies,
                shapes: true,
                first: block.offset + if index_bytes.is_some() { 0 } else { start },
                index_bytes,
                count,
                instance,
            }
        })
    }

    /// [original, common, alternate] gives each variant a contiguous draw.
    /// The low 16 instance bits address its placements in the shared palette.
    pub(super) fn append(self, out: &mut Vec<Self>, ranges: crate::pack::CopyRanges) {
        let original = self.copies - ranges.alternate;
        if original > 0 {
            out.push(Self {
                count: self.count - ranges.tail,
                copies: original,
                lens_only: ranges.inner,
                lens_copies: original.min(ranges.lens),
                ..self
            });
        }
        if ranges.alternate > 0 {
            let alternate = crate::gate::guard(crate::gate::PLANT_FORKS);
            out.push(Self {
                first: self.first + if alternate { ranges.head } else { 0 },
                count: self.count - if alternate { ranges.head } else { ranges.tail },
                first_copy: original,
                copies: ranges.alternate,
                lens_only: ranges.alternate_inner,
                lens_copies: ranges.alternate_lens,
                ..self
            });
        }
    }
}
