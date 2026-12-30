//! Heat-haze compute: copy `scene_lin`, then warp it from world-space cones.

use genos_scene::Camera;

use super::particle_pass::{
    alloc_set, create_compute_pipe, create_desc_layout, create_pipe_layout, destroy_pipe,
    memory_barrier, storage_bindings, write_storage_bindings,
};
use super::{Buffer, Gpu, Handle, Memory};
use crate::heat::{pack, HeatSource, HeatStats, MAX_SOURCES, SOURCE_FLOATS};

const COMPUTE_SHADER: u32 = 0x20;
const COMPUTE_STAGE: u32 = 0x800;
const TRANSFER_STAGE: u32 = 0x1000;
const TRANSFER_READ: u32 = 0x800;
const TRANSFER_WRITE: u32 = 0x1000;
const SHADER_READ: u32 = 0x20;
const SHADER_ACCESS: u32 = 0x20 | 0x40;
const HOST_STAGE: u32 = 0x4000;
const HOST_WRITE: u32 = 0x4000;
const PUSH_BYTES: u32 = 80;
const SOURCE_BYTES: u64 = (MAX_SOURCES * SOURCE_FLOATS * 4) as u64;
const FLIGHTS: usize = 2;

#[derive(Clone, Copy)]
pub(super) struct Job {
    sources: u32,
    strength: f32,
    debug: u32,
    time: f32,
    eye: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    forward: [f32; 3],
    view_tan: f32,
    aspect: f32,
    packed: [f32; MAX_SOURCES * SOURCE_FLOATS],
}

pub(super) struct Pass {
    scratch: [Buffer; FLIGHTS],
    sources: [Buffer; FLIGHTS],
    desc_layout: Handle,
    layout: Handle,
    pools: [Handle; FLIGHTS],
    sets: [Handle; FLIGHTS],
    pipe: Handle,
    width: u32,
    height: u32,
}

pub(super) struct State {
    pass: Option<Pass>,
    job: Option<Job>,
    stats: HeatStats,
    time: f32,
    sources: Vec<HeatSource>,
    was_live: bool,
}

impl State {
    pub(super) fn new() -> Self {
        Self {
            pass: None,
            job: None,
            stats: HeatStats::default(),
            time: 0.0,
            sources: Vec::new(),
            was_live: false,
        }
    }

    pub(super) fn compose_needed(&self) -> bool {
        self.job.is_some() || self.was_live
    }
}

impl Gpu {
    pub(super) fn note_heat(&mut self, world: &crate::World, camera: &Camera, aspect: f32) {
        self.heat.was_live = self.heat.job.is_some();
        self.heat.time = (self.heat.time + self.frame_dt).rem_euclid(1024.0);
        self.heat.sources.clear();
        let settings = &world.scene.heat;
        if !settings.dispatches() || camera.parallel_half > 0.0 {
            self.heat.job = None;
            self.heat.stats = HeatStats::default();
            return;
        }
        let packed = pack(&world.heat);
        let count = packed.len() / SOURCE_FLOATS;
        if count == 0 {
            self.heat.job = None;
            self.heat.stats = HeatStats::default();
            return;
        }
        let mut words = [0.0; MAX_SOURCES * SOURCE_FLOATS];
        words[..packed.len()].copy_from_slice(&packed);
        let (right, up, forward) = camera.basis();
        self.heat.sources = world
            .heat
            .iter()
            .copied()
            .filter(HeatSource::active)
            .take(MAX_SOURCES)
            .collect();
        self.heat.job = Some(Job {
            sources: u32::try_from(count).unwrap_or(0),
            strength: settings.strength,
            debug: u32::from(settings.debug),
            time: self.heat.time,
            eye: [camera.position.x, camera.position.y, camera.position.z],
            right: [right.x, right.y, right.z],
            up: [up.x, up.y, up.z],
            forward: [forward.x, forward.y, forward.z],
            view_tan: camera.view_tan.max(1.0e-4),
            aspect: aspect.max(0.01),
            packed: words,
        });
        self.heat.stats = HeatStats {
            sources: u32::try_from(count).unwrap_or(0),
            dispatches: 0,
        };
    }

    pub(crate) fn warp_heat_in_scene(
        &mut self,
        width: u32,
        height: u32,
        scene_lin: Handle,
    ) -> Result<(), String> {
        let Some(job) = self.heat.job else {
            return Ok(());
        };
        if scene_lin.is_null() || width == 0 || height == 0 {
            return Ok(());
        }
        self.ensure_heat_pass(width, height)?;
        let slot = self.flight.min(1);
        let bytes = u64::from(width)
            .saturating_mul(u64::from(height))
            .saturating_mul(8);
        let (scratch, sources, layout, set, pipe) = {
            let pass = self.heat.pass.as_ref().ok_or("heat pass missing")?;
            (
                pass.scratch[slot].buffer,
                pass.sources[slot].buffer,
                pass.layout,
                pass.sets[slot],
                pass.pipe,
            )
        };
        let packed_bytes = source_bytes(&job.packed);
        self.write_buffer(
            &self.heat.pass.as_ref().ok_or("heat pass missing")?.sources[slot],
            &packed_bytes,
        )?;
        write_storage_bindings(self, set, &[scene_lin, scratch, sources])?;
        memory_barrier(self, HOST_STAGE, COMPUTE_STAGE, HOST_WRITE, SHADER_READ);
        memory_barrier(
            self,
            COMPUTE_STAGE,
            TRANSFER_STAGE,
            SHADER_ACCESS,
            TRANSFER_READ,
        );
        copy_bytes(self, scene_lin, scratch, bytes);
        memory_barrier(
            self,
            TRANSFER_STAGE,
            COMPUTE_STAGE,
            TRANSFER_READ | TRANSFER_WRITE,
            SHADER_ACCESS,
        );
        let mut push = [0u8; PUSH_BYTES as usize];
        write_u32(&mut push, 0, width);
        write_u32(&mut push, 4, height);
        write_u32(&mut push, 8, job.sources);
        write_u32(&mut push, 12, job.debug);
        write_f32(&mut push, 16, &job.eye);
        write_f32(&mut push, 28, &[job.time]);
        write_f32(&mut push, 32, &job.right);
        write_f32(&mut push, 44, &[job.view_tan]);
        write_f32(&mut push, 48, &job.up);
        write_f32(&mut push, 60, &[job.aspect]);
        write_f32(&mut push, 64, &job.forward);
        write_f32(&mut push, 76, &[job.strength]);
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, pipe);
            (self.fns.cmd_bind_set)(
                self.cmd,
                1,
                layout,
                0,
                1,
                &set,
                0,
                std::ptr::null(),
            );
            (self.fns.cmd_push)(
                self.cmd,
                layout,
                COMPUTE_SHADER,
                0,
                PUSH_BYTES,
                push.as_ptr().cast(),
            );
            (self.fns.cmd_dispatch)(
                self.cmd,
                width.div_ceil(8).max(1),
                height.div_ceil(8).max(1),
                1,
            );
        }
        memory_barrier(
            self,
            COMPUTE_STAGE,
            COMPUTE_STAGE,
            SHADER_ACCESS,
            SHADER_ACCESS,
        );
        self.heat.stats.dispatches = 1;
        Ok(())
    }

    pub(super) fn destroy_heat_pass(&mut self) {
        let Some(mut pass) = self.heat.pass.take() else {
            return;
        };
        destroy_pipe(
            self,
            std::ptr::null_mut(),
            pass.pipe,
            pass.layout,
            pass.pools[0],
            pass.desc_layout,
        );
        destroy_pipe(
            self,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            pass.pools[1],
            std::ptr::null_mut(),
        );
        for scratch in &mut pass.scratch {
            self.destroy_buffer(scratch);
        }
        for sources in &mut pass.sources {
            self.destroy_buffer(sources);
        }
    }

    fn ensure_heat_pass(&mut self, width: u32, height: u32) -> Result<(), String> {
        let bytes = u64::from(width)
            .saturating_mul(u64::from(height))
            .saturating_mul(8)
            .max(8);
        let fits = self.heat.pass.as_ref().is_some_and(|pass| {
            pass.width == width && pass.height == height && pass.scratch[0].size >= bytes
        });
        if fits {
            return Ok(());
        }
        self.destroy_heat_pass();
        let scratch = [
            self.make_buffer(bytes, 0x20 | 0x1 | 0x2, Memory::Device)?,
            self.make_buffer(bytes, 0x20 | 0x1 | 0x2, Memory::Device)?,
        ];
        let sources = [
            self.make_buffer(SOURCE_BYTES, 0x20 | 0x2, Memory::Upload)?,
            self.make_buffer(SOURCE_BYTES, 0x20 | 0x2, Memory::Upload)?,
        ];
        let desc_layout = create_desc_layout(self, &storage_bindings(3, COMPUTE_SHADER))?;
        let (pool0, set0) = alloc_set(self, desc_layout, 3)?;
        let (pool1, set1) = alloc_set(self, desc_layout, 3)?;
        let layout = create_pipe_layout(self, desc_layout, PUSH_BYTES, COMPUTE_SHADER)?;
        let module = self.shader(super::HEAT_SPV)?;
        let pipe = create_compute_pipe(self, module, layout);
        unsafe {
            (self.fns.destroy_shader)(self.device, module, std::ptr::null());
        }
        let pipe = pipe?;
        self.heat.pass = Some(Pass {
            scratch,
            sources,
            desc_layout,
            layout,
            pools: [pool0, pool1],
            sets: [set0, set1],
            pipe,
            width,
            height,
        });
        Ok(())
    }
}

impl crate::Renderer {
    /// Last heat-haze dispatch. Sources and dispatches stay 0 when the pass skips.
    #[must_use]
    pub fn heat_stats(&self) -> HeatStats {
        self.gpu.heat.stats
    }

    /// Sources packed for the last draw.
    #[must_use]
    pub fn heat_sources(&self) -> &[HeatSource] {
        &self.gpu.heat.sources
    }
}

fn copy_bytes(gpu: &Gpu, src: Handle, dst: Handle, size: u64) {
    #[repr(C)]
    struct Region {
        src: u64,
        dst: u64,
        size: u64,
    }
    let region = Region {
        src: 0,
        dst: 0,
        size,
    };
    unsafe {
        (gpu.fns.cmd_copy_buffer)(
            gpu.cmd,
            src,
            dst,
            1,
            (&raw const region).cast(),
        );
    }
}

fn source_bytes(packed: &[f32; MAX_SOURCES * SOURCE_FLOATS]) -> Vec<u8> {
    let mut bytes = vec![0u8; std::mem::size_of_val(packed)];
    for (index, value) in packed.iter().enumerate() {
        let start = index * 4;
        bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn write_u32(dst: &mut [u8], offset: usize, value: u32) {
    dst[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_f32(dst: &mut [u8], offset: usize, values: &[f32]) {
    for (index, value) in values.iter().enumerate() {
        let start = offset + index * 4;
        dst[start..start + 4].copy_from_slice(&value.to_le_bytes());
    }
}
