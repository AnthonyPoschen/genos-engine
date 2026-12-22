//! Batch identical resident geometry, including each visible subrange of a
//! partially hidden mesh. Per-instance pose, material and mover ids stay intact.
//! Compute emits both the compacted instance records and the Vulkan commands.

use super::particle_pass::{
    alloc_set, create_desc_layout, create_pipe_layout, destroy_pipe, memory_barrier,
    storage_bindings, write_storage_bindings, COMPUTE_STAGE,
};
use super::{pod_slice, shapes, Buffer, DrawSpan, Gpu, Handle, Memory, Renderer, SKIN_DRAWS_SPV};
use crate::Bounds;
use std::collections::HashMap;
use std::ptr::{from_ref, null, null_mut};

const COMPUTE_SHADER: u32 = 0x20;
const COMMAND_BYTES: u32 = 20;
const STORAGE: u32 = 0x20;
const INDIRECT: u32 = 0x100;
const PUSH_BYTES: u32 = 96;

#[derive(Clone, Copy, Debug, Default)]
pub struct SkinDrawStats {
    /// Submitted mesh subranges before GPU occlusion.
    pub candidates: usize,
    /// Number of generated indirect commands, including indexed ones.
    pub batches: usize,
    pub indexed: usize,
    /// Compacted mesh subranges on readback frames.
    pub visible: Option<usize>,
    pub hiz: bool,
}

#[derive(Default)]
pub(super) struct Pass {
    disabled: bool,
    pub(super) hiz: bool,
    opaque: bool,
    pub(super) stats: SkinDrawStats,
    pages: Vec<PageBatches>,
    view: [u32; 24],
    resources: Option<Box<Resources>>,
}

#[derive(Default)]
struct Resources {
    desc: Handle,
    layout: Handle,
    pipe: Handle,
    flights: [Flight; 2],
}

#[derive(Default)]
struct Flight {
    pool: Handle,
    set: Handle,
    plan: Option<Buffer>,
    commands: Option<Buffer>,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Range {
    page: usize,
    first: u32,
    index: Option<u32>,
    count: u32,
}

struct Group {
    range: Range,
    members: Vec<[u32; 8]>,
}

#[derive(Debug, PartialEq, Eq)]
struct PageBatches {
    page: usize,
    plain: usize,
    indexed: usize,
}

struct Plan {
    stats: SkinDrawStats,
    pages: Vec<PageBatches>,
    data: Vec<[u32; 8]>,
}

// Near geometry stays in the depth prepass as an occluder. The current
// frame's pyramid can reject fully hidden rigid objects behind it.
pub(super) fn distant_rigid(object: &crate::Object, eye: [f32; 3], flags: u32) -> bool {
    if flags & crate::world::MAT_VIEWMODEL != 0
        || !matches!(object.kind, crate::DrawKind::Mesh { .. })
    {
        return false;
    }
    let Bounds { center, half } = object.bounds;
    let radius = half.iter().copied().fold(0.0_f32, f32::max);
    let range = (radius * 4.).max(32.);
    (0..3).any(|axis| (center[axis] - eye[axis]).abs() > range)
}

fn eligible(draw: &DrawSpan, bounds: &[Option<Bounds>]) -> Option<Bounds> {
    if draw.copies != 1 || !draw.shapes || draw.plants || draw.count == 0 {
        return None;
    }
    bounds
        .get(usize::try_from(draw.instance).ok()?)
        .copied()
        .flatten()
}

fn plan(draws: &[DrawSpan], bounds: &[Option<Bounds>]) -> Option<Plan> {
    let mut indices = HashMap::new();
    let mut groups = Vec::new();
    let mut candidates = 0;
    for draw in draws {
        let Some(Bounds { center, half }) = eligible(draw, bounds) else {
            continue;
        };
        let index = if let Some(index) = draw.index_bytes {
            let bytes = u64::from(draw.first) * shapes::STRIDE + index;
            Some(u32::try_from(bytes / 4).ok()?)
        } else {
            None
        };
        let range = Range {
            page: draw.page,
            first: draw.first,
            index,
            count: draw.count,
        };
        let at = *indices.entry(range).or_insert_with(|| {
            groups.push(Group {
                range,
                members: Vec::new(),
            });
            groups.len() - 1
        });
        let [x, y, z] = center.map(f32::to_bits);
        let [w, h, d] = half.map(f32::to_bits);
        groups[at]
            .members
            .push([x, y, z, draw.instance, w, h, d, 0]);
        candidates += 1;
    }
    // Only the identity draw occupies low-only instance id zero. The
    // compacted suffix must stay below the first high-bit direct draw.
    if candidates == 0 || bounds.len() + candidates > 65536 {
        return None;
    }
    groups.sort_by_key(|g| (g.range.page, g.range.index.is_some()));
    let mut pages = Vec::new();
    for page in groups.chunk_by(|a, b| a.range.page == b.range.page) {
        let plain = page.partition_point(|g| g.range.index.is_none());
        pages.push(PageBatches {
            page: page[0].range.page,
            plain,
            indexed: page.len() - plain,
        });
    }
    let batches = groups.len();
    let indexed = pages.iter().map(|page| page.indexed).sum();
    let mut data = Vec::with_capacity(batches + candidates);
    data.resize(batches, [0; 8]);
    for (i, group) in groups.into_iter().enumerate() {
        let Range {
            first,
            index,
            count,
            ..
        } = group.range;
        data[i] = [
            count,
            first,
            index.unwrap_or_default(),
            u32::from(index.is_some()),
            u32::try_from(data.len()).ok()?,
            u32::try_from(group.members.len()).ok()?,
            u32::try_from(bounds.len() + data.len() - batches).ok()?,
            0,
        ];
        data.extend(group.members);
    }
    Some(Plan {
        stats: SkinDrawStats {
            candidates,
            batches,
            indexed,
            ..Default::default()
        },
        pages,
        data,
    })
}

impl Resources {
    fn create(&mut self, gpu: &Gpu) -> Result<(), String> {
        self.desc = create_desc_layout(gpu, &storage_bindings(5, COMPUTE_SHADER))?;
        self.layout = create_pipe_layout(gpu, self.desc, PUSH_BYTES, COMPUTE_SHADER)?;
        self.pipe = gpu.make_compute_pipe(SKIN_DRAWS_SPV, self.layout, "skin draws")?;
        for flight in &mut self.flights {
            (flight.pool, flight.set) = alloc_set(gpu, self.desc, 5)?;
        }
        Ok(())
    }

    fn destroy(&mut self, gpu: &Gpu) {
        for flight in &mut self.flights {
            if !flight.pool.is_null() {
                // SAFETY: Both flights have retired or pass creation failed.
                unsafe { (gpu.fns.destroy_desc_pool)(gpu.device, flight.pool, null()) };
            }
            for buf in [&mut flight.plan, &mut flight.commands]
                .into_iter()
                .flatten()
            {
                gpu.destroy_buffer(buf);
            }
        }
        destroy_pipe(
            gpu,
            null_mut(),
            self.pipe,
            self.layout,
            null_mut(),
            self.desc,
        );
    }
}

fn reserve(gpu: &Gpu, buf: &mut Option<Buffer>, size: usize, usage: u32) -> Result<(), String> {
    let bytes = u64::try_from(size).map_err(|_| "skin draw buffer overflow")?;
    if buf.as_ref().is_some_and(|b| b.size >= bytes) {
        return Ok(());
    }
    let target = shapes::growth_target(bytes, u64::from(gpu.max_storage_range));
    let next = gpu.make_buffer(target, STORAGE | usage, Memory::Upload)?;
    if let Some(mut old) = buf.replace(next) {
        gpu.destroy_buffer(&mut old);
    }
    Ok(())
}

impl Renderer {
    /// Force individual direct draws for comparison with the batched path.
    pub fn set_skin_draws_enabled(&mut self, enabled: bool) {
        self.gpu.skin_draws.disabled = !enabled;
    }

    #[must_use]
    pub fn skin_draw_stats(&self) -> SkinDrawStats {
        self.gpu.skin_draws.stats
    }
}

impl Gpu {
    pub(super) fn prepare_skin_draws(
        &mut self,
        draws: &mut Vec<DrawSpan>,
        bounds: &[Option<Bounds>],
        enabled: bool,
        opaque: bool,
        relative_z: f32,
    ) -> Result<(), String> {
        self.skin_draws.stats = SkinDrawStats::default();
        self.skin_draws.hiz = false;
        if !enabled
            || self.skin_draws.disabled
            || !self.plant_pass.supported()
            || !self.plant_pass.hiz_supported
        {
            return Ok(());
        }
        let Some(Plan { stats, pages, data }) = plan(draws, bounds) else {
            return Ok(());
        };
        // Fall back to direct draws if the compacted suffix would overflow the binding.
        if bounds.len() + stats.candidates > self.max_storage_range as usize / super::INSTANCE_REC_BYTES {
            return Ok(());
        }
        let creating = self.skin_draws.resources.is_none();
        let mut pass = self.skin_draws.resources.take().unwrap_or_default();
        if creating {
            if let Err(error) = pass.create(self) {
                pass.destroy(self);
                self.skin_draws.disabled = true;
                eprintln!("skin_draws fallback={error}");
                return Ok(());
            }
        }
        let flight = &mut pass.flights[self.flight];
        let upload = (|| {
            let bytes = pod_slice(&data);
            reserve(self, &mut flight.plan, bytes.len(), 0)?;
            reserve(self, &mut flight.commands, stats.batches * 20, INDIRECT)?;
            self.write_buffer(flight.plan.as_ref().ok_or("missing skin draw plan")?, bytes)
        })();
        self.skin_draws.resources = Some(pass);
        upload?;
        draws.retain(|draw| eligible(draw, bounds).is_none());
        self.skin_draws.opaque = opaque;
        self.skin_draws.pages = pages;
        self.skin_draws.stats = stats;
        self.skin_draws.view[19] = relative_z.to_bits();
        Ok(())
    }

    pub(super) fn bind_skin_draws(&mut self, matrix: &[f32; 16]) -> Result<(), String> {
        let stats = self.skin_draws.stats;
        if stats.batches == 0 {
            return Ok(());
        }
        let pyramid = if self.skin_draws.opaque {
            self.skin_hiz(stats.candidates)
        } else {
            None
        };
        self.skin_draws.hiz = pyramid.is_some();
        self.skin_draws.stats.hiz = pyramid.is_some();
        let view = &mut self.skin_draws.view;
        view[..16].copy_from_slice(&matrix.map(f32::to_bits));
        view[16..19].copy_from_slice(&self.unfilled_eye.map(f32::to_bits));
        view[20..23].copy_from_slice(&[self.extent_w, self.extent_h, u32::from(pyramid.is_some())]);
        let pass = self
            .skin_draws
            .resources
            .as_ref()
            .ok_or("missing skin draw resources")?;
        let flight = &pass.flights[self.flight];
        let plan = flight.plan.as_ref().ok_or("missing skin draw plan")?.buffer;
        let commands = flight
            .commands
            .as_ref()
            .ok_or("missing skin commands")?
            .buffer;
        let instances = self.instance_bufs[self.flight].buffer;
        write_storage_bindings(
            self,
            flight.set,
            &[plan, instances, commands, plan, pyramid.unwrap_or(plan)],
        )?;
        if self.presented.is_multiple_of(300) {
            eprintln!(
                "skin_draws frame={} candidates={} batches={} indexed={} hiz={}",
                self.presented,
                stats.candidates,
                stats.batches,
                stats.indexed,
                pyramid.is_some()
            );
        }
        Ok(())
    }

    pub(super) fn record_skin_draws(&self) {
        let Some(pass) = &self.skin_draws.resources else {
            return;
        };
        let count = u32::try_from(self.skin_draws.stats.batches).unwrap_or_default();
        if count == 0 {
            return;
        }
        // SAFETY: Each workgroup writes a distinct, capacity-checked command
        // and instance range. The current flight retains all buffers.
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, pass.pipe);
            (self.fns.cmd_bind_set)(
                self.cmd,
                1,
                pass.layout,
                0,
                1,
                from_ref(&pass.flights[self.flight].set),
                0,
                null(),
            );
            (self.fns.cmd_push)(
                self.cmd,
                pass.layout,
                COMPUTE_SHADER,
                0,
                PUSH_BYTES,
                self.skin_draws.view.as_ptr().cast(),
            );
            (self.fns.cmd_dispatch)(self.cmd, count, 1, 1);
        }
        // Compute writes the indirect count and the matching vertex inputs.
        memory_barrier(
            self,
            COMPUTE_STAGE,
            0x2 | 0x8 | 0x4000,
            0x40,
            0x1 | 0x20 | 0x2000,
        );
    }

    pub(super) fn draw_skin_batches(&self) {
        let stats = self.skin_draws.stats;
        if stats.batches == 0 {
            return;
        }
        let Some(pass) = &self.skin_draws.resources else {
            return;
        };
        let Some(commands) = &pass.flights[self.flight].commands else {
            return;
        };
        let mut offset = 0;
        for page in &self.skin_draws.pages {
            let buffer = self.shapes[page.page].buffer;
            // SAFETY: Each run references its resident page. The shader writes
            // both command formats at the same stride in this order.
            unsafe {
                (self.fns.cmd_bind_vb)(self.cmd, 0, 1, from_ref(&buffer), from_ref(&0u64));
                for (indexed, count) in [(false, page.plain), (true, page.indexed)] {
                    let issue = if indexed && count != 0 {
                        (self.fns.cmd_bind_index)(self.cmd, buffer, 0, 1);
                        self.fns.cmd_draw_indexed_indirect
                    } else {
                        self.fns.cmd_draw_indirect
                    };
                    let mut remaining = u32::try_from(count).unwrap_or_default();
                    while remaining != 0 {
                        let n = remaining.min(self.plant_draw_limit);
                        issue(self.cmd, commands.buffer, offset, n, COMMAND_BYTES);
                        offset += u64::from(n) * u64::from(COMMAND_BYTES);
                        remaining -= n;
                    }
                }
            }
        }
    }

    pub(super) fn collect_skin_draws(&mut self, slot: usize) -> Result<(), String> {
        let Some(pass) = &self.skin_draws.resources else {
            return Ok(());
        };
        let Some(commands) = &pass.flights[slot].commands else {
            return Ok(());
        };
        let count = self.skin_draws.stats.batches;
        let words = self.read_words(commands.memory, count * 5)?;
        self.skin_draws.stats.visible = Some(
            words
                .chunks_exact(5)
                .map(|cmd| usize::try_from(cmd[1]).unwrap_or_default())
                .sum(),
        );
        Ok(())
    }

    pub(super) fn destroy_skin_draws(&mut self) {
        if let Some(mut pass) = self.skin_draws.resources.take() {
            pass.destroy(self);
        }
    }
}

#[test]
fn hidden_ranges_and_index_streams_get_distinct_indirect_commands() -> Result<(), String> {
    let actor = |instance, index_bytes| DrawSpan {
        plants: false,
        lens_only: 0,
        lens_copies: 0,
        first_copy: 0,
        copies: 1,
        shapes: true,
        page: 0,
        first: 16,
        index_bytes,
        count: 6,
        instance,
    };
    let a = actor(1, Some(256));
    let b = actor(2, Some(256));
    let c = actor(1, Some(280));
    let d = actor(3, None);
    let bounds = Some(Bounds {
        center: [0., 0., 0.],
        half: [1.; 3],
    });
    let Plan { stats, data, .. } =
        plan(&[a, d, b, c], &[None, bounds, bounds, bounds]).ok_or("missing skin batches")?;
    assert_eq!(stats.candidates, 4);
    assert_eq!(stats.batches, 3);
    assert_eq!(stats.indexed, 2);
    assert_eq!(data[0], [6, 16, 0, 0, 3, 1, 4, 0]);
    assert_eq!(data[1], [6, 16, 320, 1, 4, 2, 5, 0]);
    assert_eq!(data[2], [6, 16, 326, 1, 6, 1, 7, 0]);
    assert_eq!(data[4][3], 1);
    assert_eq!(data[5][3], 2);
    let other = DrawSpan { page: 2, ..b };
    let Plan { stats, pages, data } =
        plan(&[other, c, d, a, b], &[None, bounds, bounds, bounds]).ok_or("missing pages")?;
    assert_eq!(stats.candidates, 5);
    assert_eq!(stats.batches, 4);
    assert_eq!(stats.indexed, 3);
    assert_eq!(
        pages,
        [
            PageBatches {
                page: 0,
                plain: 1,
                indexed: 2
            },
            PageBatches {
                page: 2,
                plain: 0,
                indexed: 1
            },
        ]
    );
    assert_eq!(data[3], [6, 16, 320, 1, 8, 1, 8, 0]);
    assert!(plan(&[a, b], &vec![bounds; 65535]).is_none());
    Ok(())
}
