//! Static placements are shared across frames. Only the LOD membership list,
//! view and skyline change during a pan. See shaders/plant_cull.comp.
use super::{DrawSpan, Gpu, InstanceRec};
use crate::foliage::{plants::flex, spatial::Index, PlantCullStats, PlantCulling};
use crate::{world::BoneDualQuat, Pack, World};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

const LANES: usize = 128;
const COMMAND: usize = 12;
pub(super) const SCRATCH: usize = LANES + 4;
const RECORD: usize = 16;

pub(super) struct Frame<'a> {
    pub world: &'a World,
    pub pack: &'a Pack,
    pub matrix: &'a [f32; 16],
    pub zoom: Option<&'a [f32; 16]>,
    pub mask: Option<crate::scope::ScopeMask>,
    pub eye: [f32; 3],
    pub draws: &'a [DrawSpan],
}

#[derive(Default)]
pub(super) struct Inputs {
    sources: HashMap<usize, (Weak<Index>, u32)>,
    pub active: bool,
    pub hiz: bool,
    data: Vec<u32>,
    commands: Vec<u32>,
    draws: usize,
    groups: usize,
    candidates: usize,
    record_bytes: usize,
    upload_bytes: usize,
}

fn word(n: usize) -> Result<u32, String> {
    u32::try_from(n).map_err(|_| "plant buffer index overflow".into())
}

impl Inputs {
    fn refresh(&mut self, world: &World) -> Result<Option<Vec<u32>>, String> {
        let families = || world.plants.iter().filter(|(slot, b)| **slot == b.family);
        if self.sources.len() == families().count()
            && families().all(|(slot, b)| {
                self.sources
                    .get(slot)
                    .is_some_and(|(w, _)| std::ptr::eq(w.as_ptr(), Arc::as_ptr(&b.index)))
            })
        {
            return Ok(None);
        }
        let mut records =
            Vec::with_capacity(families().map(|(_, b)| b.index.plants.len() * RECORD).sum());
        self.sources.clear();
        for (&slot, batch) in families() {
            self.sources.insert(
                slot,
                (Arc::downgrade(&batch.index), word(records.len() / RECORD)?),
            );
            for (id, p) in (0..u16::MAX).zip(&batch.index.plants) {
                let envelope = batch.index.envelope(id);
                let record = p.record;
                records.extend(record.real.map(f32::to_bits));
                records.extend(record.dual.map(f32::to_bits));
                records.extend(
                    [
                        p.bounds.center[1],
                        p.bounds.half[0],
                        p.bounds.half[1],
                        flex(record.real[3]),
                    ]
                    .map(f32::to_bits),
                );
                records.extend(envelope.half.map(f32::to_bits));
                records.push(0);
            }
        }
        Ok(Some(records))
    }

    fn begin(&mut self, frame: &Frame<'_>) -> Result<(), String> {
        self.data.clear();
        self.commands.clear();
        self.draws = 0;
        self.groups = 0;
        self.candidates = 0;
        let wind = frame.world.plant_wind;
        self.data.extend(frame.matrix.map(f32::to_bits));
        self.data
            .extend(frame.zoom.unwrap_or(frame.matrix).map(f32::to_bits));
        self.data.extend(frame.eye.map(f32::to_bits));
        self.data
            .extend(frame.mask.map_or([1., 0.], |m| [m.aspect, m.radius]).map(f32::to_bits));
        self.data.extend(
            [
                wind.strength,
                wind.wave.0,
                wind.wave.1,
                wind.ripple.0,
                wind.ripple.1,
            ]
            .map(f32::to_bits),
        );
        self.data.extend([0; 3]);
        self.data.push(frame.pack.relative_z.to_bits());
        self.data.extend(frame.mask.map_or([0.; 2], |m| m.centre).map(f32::to_bits));
        // The grid may have lost its shape budget or been hidden since creation.
        if let Some(grid) = frame.world.plant_occluder.as_ref().filter(|g| {
            crate::gate::guard(crate::gate::GPU_PLANT_SKYLINE)
                && frame.pack.draw_object.contains(&g.object())
        }) {
            if let Some(view) = grid.view(frame.world, frame.matrix, frame.eye) {
                self.data[42] = word(self.data.len())?;
                self.data.extend(view.gpu_words());
            }
        }
        Ok(())
    }

    fn build(
        &mut self,
        frame: &Frame<'_>,
        instances: &mut [InstanceRec],
        first: usize,
    ) -> Result<(), String> {
        self.begin(frame)?;
        let spans = || frame.draws.iter().filter(|d| d.plants);
        let groups = spans()
            .map(|d| (d.copies as usize).div_ceil(LANES))
            .sum::<usize>();
        let mut meta = self.data.len();
        self.data[43] = word(meta)?;
        self.data.resize(meta + groups * 4, 0);
        let mut instance = 0;
        let mut slot = 0;
        for span in spans() {
            let item = &mut instances[span.instance as usize];
            if span.instance != instance {
                instance = span.instance;
                slot = item.ids[2] as usize;
                item.ids[2] = word(first + self.candidates)?;
            }
            let batch = &frame.world.plants[&slot];
            let (_, base) = self.sources[&batch.family];
            let offset = span.first_copy as usize;
            let ids = &batch.members[offset..offset + span.copies as usize];
            let command = [
                span.count,
                0,
                span.first,
                (instance << 16) | span.first_copy,
            ];
            self.commands.extend(command);
            self.commands.extend(command);
            self.commands
                .extend([word(self.groups)?, word(ids.len().div_ceil(LANES))?, 0, 0]);
            for chunk in ids.chunks(LANES) {
                let group = [
                    word(self.draws)?,
                    word(self.data.len())?,
                    word(chunk.len())?,
                    item.ids[2] + span.first_copy,
                ];
                self.data[meta..meta + 4].copy_from_slice(&group);
                meta += 4;
                self.data
                    .extend(chunk.iter().map(|&id| base + u32::from(id)));
                self.groups += 1;
            }
            self.candidates += ids.len();
            self.draws += 1;
        }
        self.data[44] = word(self.commands.len())?;
        Ok(())
    }
}

impl Gpu {
    pub(super) fn use_indirect_plants(&self, world: &World) -> bool {
        if !matches!(world.plant_culling, PlantCulling::Gpu | PlantCulling::HiZ)
            || world.plants.is_empty()
            || !self.plant_pass.supported()
        {
            return false;
        }
        // The fast pipelines assume opaque vertex colors and unit model transforms.
        if world.plants.keys().any(|&slot| {
            world.surfaces.get(slot).is_none_or(|s| {
                s.cutoff != 0. || s.material_flags != 0 || s.color[2] != 0 || s.normal[2] != 0
            })
        }) || world.objects.iter().any(|o| {
            matches!(&o.kind,
                crate::DrawKind::Mesh { surface: Some(slot), pose, .. }
                    if world.plants.contains_key(slot) && *pose != crate::identity_pose()
            )
        }) {
            return false;
        }
        let n = world
            .plants
            .iter()
            .filter(|(slot, b)| **slot == b.family)
            .map(|(_, b)| b.index.plants.len())
            .sum::<usize>();
        // Each LOD has at most two trailing partial workgroups.
        let groups = n.div_ceil(LANES) + world.plants.len() * 2;
        n * RECORD * 4 <= self.max_storage_range as usize && groups <= 65535
    }

    pub(super) fn write_palettes(
        &mut self,
        instances: &mut [InstanceRec],
        bones: &[BoneDualQuat],
        tables: &crate::correctives::Tables,
        frame: Option<Frame<'_>>,
    ) -> Result<(), String> {
        self.plants.active = false;
        self.plants.hiz = false;
        let Some(frame) = frame.filter(|f| f.draws.iter().any(|d| d.plants)) else {
            self.write_bones(bones, tables, 0)?;
            return self.prepare_plants(&[], None, &[], 0, 0);
        };
        self.ensure_plant_pipes()?;
        let mut input = std::mem::take(&mut self.plants);
        input.hiz = frame.world.plant_culling == PlantCulling::HiZ
            && self.plant_pass.hiz_supported
            && crate::gate::guard(crate::gate::GPU_PLANT_HIZ);
        let records = input.refresh(frame.world)?;
        input.build(&frame, instances, bones.len())?;
        self.write_bones(bones, tables, input.candidates)?;
        self.prepare_plants(
            &input.data,
            records.as_deref(),
            &input.commands,
            word(input.groups)?,
            word(input.draws)?,
        )?;
        if let Some(words) = &records {
            input.record_bytes = words.len() * 4;
        }
        input.upload_bytes =
            (input.data.len() + input.commands.len()) * 4 + records.map_or(0, |r| r.len() * 4);
        input.active = true;
        self.plants = input;
        Ok(())
    }

    pub(super) fn draw_plants(&self, command: u64, count: u32, zoomed: bool) {
        let offset = command * 48 + if zoomed { 16 } else { 0 };
        // SAFETY: Each active span owns two commands in this flight's buffer.
        unsafe {
            (self.fns.cmd_draw_indirect)(
                self.cmd,
                self.plant_pass.indirect(self.flight),
                offset,
                count,
                48,
            );
        }
    }

    pub(super) fn collect_plants(
        &mut self,
        slot: usize,
        stats: &mut PlantCullStats,
    ) -> Result<(), String> {
        if !self.plants.active {
            return Ok(());
        }
        let results = self.plant_commands(slot, self.plants.draws * COMMAND)?;
        stats.hiz_active = self.plants.hiz;
        stats.gpu_candidates = self.plants.candidates;
        stats.gpu_upload_bytes = self.plants.upload_bytes;
        stats.gpu_record_bytes = self.plants.record_bytes;
        stats.indirect_commands = self.plants.draws
            * if self.scope_lens[7] & crate::scope::NATIVE == 0 {
                1
            } else {
                2
            };
        for (span, row) in self
            .draws
            .iter_mut()
            .filter(|d| d.plants)
            .zip(results.chunks_exact(COMMAND))
        {
            if row[1] > span.copies || row[5] > span.copies {
                return Err("plant command exceeds palette".into());
            }
            span.copies = row[1];
            span.lens_copies = row[5];
            stats.hiz_rejected += (row[10] >> 16) as usize;
            stats.terrain_rejected += (row[10] & 65535) as usize;
            stats.masked += row[11] as usize;
            if self.plants.hiz {
                let early = u64::from(row[8]);
                let lens = u64::from(row[9]);
                stats.hiz_early_triangles += (early + lens) * u64::from(span.count / 3);
            }
        }
        Ok(())
    }
}

impl Gpu {
    fn ensure_plant_pipes(&mut self) -> Result<(), String> {
        if self.plant_pipes[0].is_null() {
            self.vert_override = Some(super::PLANT_DEPTH_VERT);
            let made = self.make_depth_pipeline();
            self.vert_override = None;
            self.plant_pipes[0] = made?;
        }
        if self.plant_pipes[1].is_null() {
            self.vert_override = Some(super::PLANT_GBUFFER_VERT);
            self.frag_override = Some(super::PLANT_GBUFFER_FRAG);
            self.depth_equal_only = true;
            let made = self.make_pipeline(true, false, false);
            self.depth_equal_only = false;
            self.vert_override = None;
            self.frag_override = None;
            self.plant_pipes[1] = made?;
        }
        Ok(())
    }

    pub(super) fn destroy_plant_pipes(&mut self) {
        for pipe in &mut self.plant_pipes {
            if !pipe.is_null() {
                // SAFETY: Both render flights have retired before pass teardown.
                unsafe {
                    (self.fns.destroy_pipeline)(self.device, *pipe, std::ptr::null());
                }
                *pipe = std::ptr::null_mut();
            }
        }
    }
}
