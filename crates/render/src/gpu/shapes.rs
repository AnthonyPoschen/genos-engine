mod worker;
use super::{traffic, Buffer, DrawSpan, Gpu, GpuVertex, Memory, Renderer};
use crate::pool::MeshPool;

pub(super) const STRIDE: u64 = std::mem::size_of::<GpuVertex>() as u64;
const USAGE: u32 = 0x80 | 0x40 | 0x2; // vertex, index, transfer dst

pub(super) fn growth_target(required: u64, available: u64) -> u64 {
    let spare = (required / 4).min(128 << 20);
    required
        .saturating_add(spare)
        .max(4096)
        .min(available)
        .max(required)
}

// Reclaim just the shortfall when the heap enters the reserve. Dropping the
// entire cache at that boundary causes a second upload on the return turn.
fn shape_capacity(budget: genos_load::VramBudget, resident: u64) -> u64 {
    budget.ceiling().saturating_sub(budget.heap_usage.saturating_sub(resident))
}

// Only off-camera geometry competes for this allowance. Leave most of it
// for previously drawn meshes so prefetch cannot displace the return view.
fn cache_limit(budget: genos_load::VramBudget) -> u64 {
    (budget.ceiling() / 32).min(256 << 20)
}
fn prefetch_batch(budget: genos_load::VramBudget, threads: usize) -> u64 {
    if threads <= 8 || budget.heap_budget <= 8 << 30 { 1 << 20 } else { 4 << 20 }
}

// A turn can retain more already-visible geometry than we would ever
// upload speculatively. Trim the extra pages before reaching the reserve.
fn return_budget(budget: genos_load::VramBudget, room: u64, resident: u64) -> u64 {
    let extra = room.saturating_sub(512 << 20).min(budget.ceiling() / 4)
        .min(resident.max(768 << 20)).min(2 << 30);
    cache_limit(budget).max(extra).min(room)
}

fn prefetch_room(budget: genos_load::VramBudget, retained: u64) -> u64 {
    let free = budget.ceiling().saturating_sub(budget.heap_usage);
    (cache_limit(budget) / 4)
        .saturating_sub(retained)
        .min(free.saturating_sub(128 << 20))
}

fn radius_m(budget: genos_load::VramBudget, horizon_m: f32, resident: u64) -> f32 {
    let available = shape_capacity(budget, resident);
    let full = (budget.heap_budget / 4).max(1);
    let scaled = available.min(full).saturating_mul(1024) / full;
    let fraction = f32::from(u16::try_from(scaled).unwrap_or(1024)) / 1024.0;
    horizon_m.max(crate::pool::LOCALITY_M) * fraction * fraction
}

#[derive(Default)]
pub(super) struct Warmup {
    worker: worker::Worker,
    threads: Option<usize>,
    look: [f32; 3],
    next: usize,
    sampled_resident: u64,
}

impl Warmup {
    fn threads(&mut self) -> usize {
        *self.threads.get_or_insert_with(|| {
            std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
        })
    }
}

impl Renderer {
    pub(super) fn begin_geometry(&mut self, requested: u64) {
        let preview = !self.layers.is_empty();
        if preview && !self.shapes.preview {
            // Clear the previous scene's admission records before the smaller
            // preview budget can evict its resident pages via take_dropped.
            self.memory.begin_frame();
            self.memory.finish_frame();
        }
        self.shapes.preview = preview;
        if self.gpu.budget_tick == 0 || self.gpu.heap_override.is_some() {
            self.gpu.refresh_vram(0);
        }
        // Shape residency can reuse existing allocations even on a full heap.
        // Texture streaming budgets the remainder after geometry.
        let ceiling = self.gpu.vram.ceiling();
        self.memory.set_limit(requested.min(ceiling));
        // Slot zero is identity. Direct draws use the upper 16 bits of gl_InstanceIndex.
        self.memory.instance_limit = (self.gpu.max_storage_range as usize / super::INSTANCE_REC_BYTES)
            .saturating_sub(1)
            .min(usize::from(u16::MAX));
        self.memory.begin_frame();
    }


    // A rolling walk over a landscape. Visible draws and retained
    // neighbours get first claim. Never evict a page for speculative work.
    pub(super) fn warm_scenery(
        &mut self,
        world: &crate::World,
        eye: [f32; 3],
        radius: f32,
        matrix: &[f32; 16],
        nanite_rigid: bool,
    ) {
        if self.shapes.preview || radius <= 0. || world.objects.is_empty() {
            return;
        }
        let look = [matrix[3], matrix[7], matrix[11]];
        let forward = std::array::from_fn::<_, 3, _>(|i| look[i] + (look[i] - self.warmup.look[i]) * 6.);
        self.warmup.look = look;
        let retained = self.shapes.retained_vertices() * STRIDE;
        let live = self.shapes.live_vertices() * STRIDE + self.memory.image_resident_bytes();
        let room = self.memory.limit().saturating_sub(live)
            .min(prefetch_room(self.gpu.vram, self.shapes.speculative_vertices() * STRIDE))
            .min(return_budget(self.gpu.vram, self.memory.limit().saturating_sub(live) + retained,
                self.warmup.sampled_resident).saturating_sub(retained));
        let threads = self.warmup.threads();
        let mut remaining = prefetch_batch(self.gpu.vram, threads).min(room);
        if remaining < STRIDE { return; }
        let Ok(mut ready) = self.warmup.worker.poll() else { return };
        let start = std::time::Instant::now();
        // Scan a bounded rotating window, including objects behind the camera.
        // Prefer the predicted direction and close objects within that window.
        let mut candidates = Vec::new();
        for _ in 0..world.objects.len().min(2048) {
            let index = self.warmup.next % world.objects.len();
            self.warmup.next = index + 1;
            if nanite_rigid && world.fixed_scenery.get(index).is_some_and(Option::is_some) { continue; }
            let object = &world.objects[index];
            if object.hidden || self.shape_keys[index].is_some_and(|key| self.shapes.contains(key)) { continue; }
            let delta = std::array::from_fn::<_, 3, _>(|i| object.bounds.center[i] - eye[i]);
            let distance = delta.iter().map(|x| x * x).sum::<f32>().sqrt();
            let projected = delta.into_iter().zip(forward).map(|(a, b)| a * b).sum::<f32>();
            candidates.push((distance - projected * 0.75, index));
        }
        candidates.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        while start.elapsed() < std::time::Duration::from_millis(1) {
            let completed = ready.take();
            let index = if let Some(mesh) = &completed {
                mesh.index
            } else {
                let Some((_, index)) = candidates.pop() else { break };
                index
            };
            let Some(object) = world.objects.get(index) else { continue };
            if object.hidden || self.shape_keys[index].is_some_and(|key| self.shapes.contains(key)) { continue; }
            if nanite_rigid && crate::nanite_world::object_is_nanite_eligible(world, object) { continue; }
            let b = object.bounds;
            if (0..3).any(|i| (b.center[i] - eye[i]).abs() > radius + b.half[i]) { continue; }
            let bytes = match &object.kind {
                crate::DrawKind::Terrain { patch, .. } => patch.storage_bytes(),
                crate::DrawKind::Mesh { vertices, surface, .. }
                    if surface.is_none_or(|slot| !world.plants.contains_key(&slot)
                        && world.surfaces.get(slot).is_some_and(|s| s.glass.is_none())) =>
                    u64::try_from(vertices.len()).unwrap_or(u64::MAX).saturating_mul(STRIDE),
                crate::DrawKind::Mesh { .. } | crate::DrawKind::SkinnedMesh { .. }
                | crate::DrawKind::Fixed(_) | crate::DrawKind::Particles { .. }
                | crate::DrawKind::Shader { .. } => continue,
            };
            if bytes > remaining {
                continue;
            }
            let Some(crate::pack::PackedDraw::Shape { key, source, .. }) =
                crate::pack::pack_draw(world, index, object, eye, None, [1.; 3], &mut self.memory)
                else { continue };
            if self.shapes.contains(key) {
                self.shape_keys[index] = Some(key);
                self.pool_objects.insert(index);
                continue;
            }
            let block = if let Some(mesh) = completed {
                // The world may have changed while the worker owned the old inputs.
                if key != mesh.key { continue; }
                self.shapes.insert_packed_static(key, &mesh.packed)
            } else if let crate::DrawKind::Terrain { patch, .. } = &object.kind {
                self.shapes.insert_terrain(key, &patch.vertices)
            } else {
                let crate::pack::ShapeSource::MeshRef { shade, .. } = source else { continue };
                self.warmup.worker.send(worker::Job {
                    key, index, shade,
                    kind: object.kind.clone(),
                    occlusion: world.mesh_occlusion(&object.kind).cloned(),
                });
                break;
            };
            if block.is_some() {
                self.shapes.prefetched(key, eye);
                self.shape_keys[index] = Some(key);
                self.pool_objects.insert(index);
                remaining -= bytes;
            }
        }
    }

    pub(super) fn resident_shape(
        &mut self,
        key: u64,
        world: &crate::World,
        source: &crate::pack::ShapeSource,
        ready: &mut worker::Visible<'_>,
    ) -> Option<crate::pool::Block> {
        if self.shapes.contains(key) {
            return self.shapes.use_mesh(key, &[]);
        }
        if let crate::pack::ShapeSource::MeshRef { object_index, .. } = source {
            let kind = &world.objects.get(*object_index)?.kind;
            if let crate::DrawKind::Terrain { patch, .. } = kind {
                return self.shapes.insert_terrain(key, &patch.vertices);
            }
            if let Some(packed) = ready.take(key) {
                return self.shapes.insert_packed_static(key, &packed);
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

    /// Live virtualized-geometry cluster page streaming telemetry.
    #[must_use]
    pub fn nanite_stream_stats(&self) -> genos_load::ClusterStreamStats {
        self.nanite_world.stream_stats()
    }

    /// Override the live cooked-DAG cluster page streaming budget.
    pub fn set_nanite_stream_budget(&mut self, budget: genos_load::ClusterStreamBudget) {
        self.nanite_world.set_stream_budget(budget);
    }

    /// Plant draws, placements and triangles submitted per raster projection
    /// on the last frame. Row zero is the main view, row one the native lens.
    /// Count the colour pass once, excluding the matching depth prepass.
    /// Indirect counts are available only after readback. Other GPU frames
    /// return zeros so the diagnostic never inserts a wait into gameplay.
    #[must_use]
    pub fn plant_raster_counts(&self) -> [[u64; 3]; 2] {
        let mut totals = [[0; 3]; 2];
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

    /// Cumulative bytes sent from the CPU to resident shape pages.
    #[must_use]
    pub fn shape_upload_bytes(&self) -> u64 {
        self.gpu.shape_upload_bytes
    }

    /// Number of allocated geometry buffers and their combined capacity in bytes.
    #[must_use]
    pub fn shape_pages(&self) -> (usize, u64) {
        self.gpu.shapes.iter().filter(|page| page.size != 0)
            .fold((0, 0), |(count, bytes), page| (count + 1, bytes + page.size))
    }

    pub(super) fn retain_nearby_shapes(&mut self, world: &crate::World, eye: [f32; 3]) -> f32 {
        // Charge a shortage once per heap sample, even when the driver's
        // usage counter still includes pages waiting for their last fence.
        if self.gpu.budget_tick.is_multiple_of(4) || self.gpu.heap_override.is_some()
            || self.warmup.sampled_resident == 0
        {
            let retiring: u64 = self.gpu.retired_shapes.iter().flatten().map(|page| page.size).sum();
            self.warmup.sampled_resident = self.shape_pages().1.saturating_add(retiring);
        }
        let resident = self.warmup.sampled_resident;
        let radius = radius_m(self.gpu.vram, world.terrain_horizon_m, resident);
        // Admission estimates expanded corners. Only the packed vertices and
        // index suffix occupy the device after admission.
        let visible = self.shapes.used_vertices() * STRIDE;
        let used = visible + self.memory.image_resident_bytes();
        let spare = self.memory.limit().saturating_sub(used);
        let room = shape_capacity(self.gpu.vram, resident).saturating_sub(used);
        let allowance = spare.min(return_budget(self.gpu.vram, room, resident));
        // Only legacy draws and prefetches own mesh pool blocks. Nanite
        // placements have keys too, but their pages live in a separate pool.
        self.pool_objects.retain(|&index| {
            self.shape_keys.get(index).copied().flatten().is_some_and(|key| self.shapes.contains(key))
        });
        let candidates = self.pool_objects.iter().filter_map(|&index| {
                let key = self.shape_keys[index]?;
                let object = &world.objects[index];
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
        let pages_left = self.shapes.keep_nearby_pages(
            candidates, eye, radius, allowance / STRIDE, (visible + allowance) / STRIDE,
        );
        if self.shapes.preview {
            let free = room.saturating_sub(allowance).saturating_add(pages_left * STRIDE);
            self.shapes.keep_scene(free / STRIDE);
        }
        radius
    }
}

impl Gpu {
    pub(super) fn release_shape_pages(&mut self) {
        let _ = self.finish_shape_copy();
        self.release_shape_updates();
        for mut page in std::mem::take(&mut self.retired_shapes).into_iter().flatten() {
            self.destroy_buffer(&mut page);
        }
        for mut page in std::mem::take(&mut self.shapes) {
            self.destroy_buffer(&mut page);
        }
    }

    pub(super) fn upload_shapes(
        &mut self,
        pool: &MeshPool,
        draws: &mut [DrawSpan],
        radius: f32,
    ) -> Result<(), String> {
        self.finish_shape_copy()?;
        let pages = pool.pages();
        self.shapes.resize_with(pages.len(), Buffer::empty);
        // draw_frame has waited this flight's fence. The other flight may
        // still read pages removed today, so let its own fence retire them.
        for mut page in std::mem::take(&mut self.retired_shapes[self.flight]) {
            self.diagnostics.page("release", usize::MAX, &page);
            self.destroy_buffer(&mut page);
        }
        let other = 1 - self.flight;
        let mut retired = false;
        for (index, page) in pages.iter().enumerate() {
            if !page.active && self.shapes[index].size != 0 {
                let old = std::mem::replace(&mut self.shapes[index], Buffer::empty());
                self.diagnostics.page("retire", index, &old);
                self.retired_shapes[other].push(old);
                retired = true;
            }
        }
        let mut added = 0;
        for (index, page) in pages.iter().enumerate() {
            if !page.active || self.shapes[index].size != 0 {
                continue;
            }
            i32::try_from(page.count).map_err(|_| "shape page exceeds signed vertex offset")?;
            let bytes = u64::from(page.count) * STRIDE;
            let allocate = || self.make_buffer(bytes, USAGE, Memory::Device);
            let mut buffer = match allocate() {
                Err(err) if err == "out of device memory" => {
                    traffic::free_parked(self.device);
                    allocate()?
                }
                result => result?,
            };
            buffer.size = bytes;
            self.diagnostics.page("allocate", index, &buffer);
            self.shapes[index] = buffer;
            added += 1;
        }
        for draw in draws.iter_mut().filter(|draw| draw.shapes) {
            (draw.page, draw.first) = pool.location(draw.first);
            let end = u64::from(draw.first) * STRIDE + draw.index_bytes.map_or(
                u64::from(draw.count) * STRIDE, |offset| offset + u64::from(draw.count) * 4);
            let size = self.shapes.get(draw.page).map_or(0, |page| page.size);
            if end > size {
                eprintln!("gpu_shape_range frame={} slot={} page={} first={} count={} index_bytes={:?} end={end} size={size}", self.presented, self.flight, draw.page, draw.first, draw.count, draw.index_bytes);
            }
            if !crate::gate::guard(crate::gate::SHAPE_GROWTH) && draw.page + 1 < pages.len() {
                draw.count = 0;
            }
        }
        if added != 0 || retired || self.presented.is_multiple_of(300) {
            let span = u64::from(pool.span()) * STRIDE;
            let live = pool.live_vertices() * STRIDE;
            let shared = pool.shared_vertices() * STRIDE;
            let cached = pool.retained_vertices() * STRIDE;
            let capacity: u64 = self.shapes.iter().map(|page| page.size).sum();
            let active = pages.iter().filter(|page| page.active).count();
            let (indexed_corners, indexed_vertices) = pool.indexed_counts();
            eprintln!("gpu_shapes frame={} live_bytes={live} shared_bytes={shared} span_bytes={span} capacity_bytes={capacity} cached_bytes={cached} radius_m={radius} uploaded_bytes={} pages={active} added={added} indexed_corners={indexed_corners} indexed_vertices={indexed_vertices}",
                self.presented, self.shape_upload_bytes);
        }
        self.upload_shape_batches(pool)?;
        self.shape_upload_bytes = self.shape_upload_bytes.saturating_add(std::mem::size_of_val(pool.pending()) as u64);
        Ok(())
    }

    fn upload_shape_batches(&mut self, pool: &MeshPool) -> Result<(), String> {
        let chunk = (32 << 20) / std::mem::size_of::<GpuVertex>();
        let mut records = pool.pending();
        let mut spans = Vec::new();
        let mut used = 0;
        for &(mut offset, mut count) in pool.dirty() {
            while count > 0 {
                let len = count.min(u32::try_from(chunk - used).unwrap_or(u32::MAX));
                let (page, local) = pool.location(offset);
                spans.push((page, local, len));
                used += len as usize;
                count -= len;
                offset += len;
                if used == chunk {
                    self.upload_verts_to_device(&records[..used], &spans)?;
                    records = &records[used..];
                    spans.clear();
                    used = 0;
                }
            }
        }
        if !records.is_empty() {
            self.upload_verts_to_device(records, &spans)?;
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
        // Keep first in pool slots until page selection. Index offsets stay local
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
                page: 0,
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

#[test]
fn warming_stops_before_it_consumes_the_return_view_cache() {
    let mib = 1_u64 << 20;
    let mut budget = genos_load::VramBudget {
        heap_budget: 16384 * mib,
        heap_usage: 4096 * mib,
        headroom: 512 * mib,
        ..Default::default()
    };
    assert_eq!(cache_limit(budget), 256 * mib);
    assert_eq!(prefetch_room(budget, 64 * mib), 0);
    budget.heap_budget = 6656 * mib;
    assert_eq!(prefetch_room(budget, 0), 48 * mib);
    budget.heap_usage = budget.ceiling() - 128 * mib;
    assert_eq!(prefetch_room(budget, 0), 0);
}

#[test]
fn reserve_pressure_reclaims_only_the_shortfall() {
    let mib = 1_u64 << 20;
    let budget = genos_load::VramBudget {
        heap_budget: 4096 * mib,
        heap_usage: 3856 * mib,
        headroom: 256 * mib,
        ..Default::default()
    };
    assert_eq!(shape_capacity(budget, 512 * mib), 496 * mib);
    assert!(radius_m(budget, 64000., 512 * mib) > 0.);
    assert_eq!(shape_capacity(budget, 8 * mib), 0);
}

#[test]
fn background_work_scales_without_changing_visible_detail() {
    let mib = 1_u64 << 20;
    let mut budget = genos_load::VramBudget {
        heap_budget: 8192 * mib,
        headroom: 512 * mib,
        ..Default::default()
    };
    assert_eq!(prefetch_batch(budget, 16), mib);
    budget.heap_budget *= 2;
    assert_eq!(prefetch_batch(budget, 8), mib);
    assert_eq!(prefetch_batch(budget, 16), 4 * mib);
    assert_eq!(return_budget(budget, 4096 * mib, 4096 * mib), 2048 * mib);
    assert_eq!(return_budget(budget, 1024 * mib, 4096 * mib), 512 * mib);
    assert_eq!(return_budget(budget, 32 * mib, 4096 * mib), 32 * mib);
    assert_eq!(return_budget(budget, 0, 4096 * mib), 0);
}

// Bound both command storage and recording overhead. Larger batches still
// use the staging slab. Vertex stride aligns every update to four bytes.
pub(super) fn inline_update(bytes: u64, spans: usize) -> bool {
    (1..=65536).contains(&bytes) && (1..=32).contains(&spans)
}

pub(super) struct Updates {
    pool: super::Handle,
    cmd: super::Handle,
    fence: super::Handle,
    pending: bool,
}

impl Gpu {
    pub(super) fn shape_updates_pending(&self) -> bool {
        self.shape_updates.as_ref().is_some_and(|u| u.pending)
    }

    pub(super) fn finish_shape_updates(&mut self) -> Result<(), String> {
        if let Some(updates) = &mut self.shape_updates {
            if updates.pending {
                let fence = updates.fence;
                self.wait_fence(fence, "shape updates")?;
                if let Some(done) = &mut self.shape_updates {
                    done.pending = false;
                }
            }
        }
        Ok(())
    }

    fn release_shape_updates(&mut self) {
        if let Some(updates) = self.shape_updates.take() {
            self.drop_copy_pool(updates.pool);
            unsafe { (self.fns.destroy_fence)(self.device, updates.fence, std::ptr::null()) };
        }
    }

    // The caller validates all destination ranges and the total vertex
    // count and retires the previous submission before any page is reused.
    pub(super) fn update_shapes(
        &mut self,
        verts: &[GpuVertex],
        spans: &[(usize, u32, u32)],
    ) -> Result<(), String> {
        let (cmd, fence) = if let Some(updates) = &self.shape_updates {
            debug_assert!(!updates.pending);
            let (cmd, fence) = (updates.cmd, updates.fence);
            unsafe {
                super::check((self.fns.reset_cmd)(cmd, 0), "reset shape updates")?;
                super::check((self.fns.reset_fences)(self.device, 1, &fence), "reset shape fence")?;
            }
            self.begin_reused(cmd)?;
            (cmd, fence)
        } else {
            // TRANSIENT | RESET_COMMAND_BUFFER, on the graphics queue.
            let pool = self.copy_pool(3)?;
            let pair = self.cache_copy_cmd(pool).and_then(|cmd| self.make_plain_fence().map(|f| (cmd, f)));
            let (cmd, fence) = match pair {
                Ok(pair) => pair,
                Err(error) => {
                    self.drop_copy_pool(pool);
                    return Err(error);
                }
            };
            self.shape_updates = Some(Updates { pool, cmd, fence, pending: false });
            (cmd, fence)
        };
        self.diagnostics.pass(cmd, "shape_copy_begin");
        // Earlier draws on this queue may still use the destination page.
        self.oracle_barrier(cmd, 0x4, 0x1000, 0x6, 0x1000);
        let mut remaining = verts;
        for &(page, offset, count) in spans {
            if count == 0 {
                continue;
            }
            let (src, rest) = remaining.split_at(count as usize);
            remaining = rest;
            let dst = &self.shapes[page];
            self.diagnostics.page("copy_dst", page, dst);
            // vkCmdUpdateBuffer copies the data into the command immediately.
            unsafe {
                (self.fns.cmd_update_buffer)(cmd, dst.buffer, u64::from(offset) * STRIDE,
                    u64::from(count) * STRIDE, src.as_ptr().cast());
            }
        }
        self.oracle_barrier(cmd, 0x1000, 0x4, 0x1000, 0x6);
        self.diagnostics.pass(cmd, "shape_copy_end");
        unsafe { super::check((self.fns.end_cmd)(cmd), "end shape updates")? };
        self.submit_copy(cmd, fence)?;
        if let Some(updates) = &mut self.shape_updates {
            updates.pending = true;
        }
        Ok(())
    }
}

#[test]
fn inline_uploads_bound_command_size_and_count() {
    assert!(inline_update(65536, 32));
    assert!(!inline_update(65537, 1));
    assert!(!inline_update(64, 33));
    assert!(!inline_update(0, 0));
}
