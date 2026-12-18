use std::ptr::{from_ref, null, null_mut};

use super::particle_pass::{
    alloc_set, create_desc_layout, create_pipe_layout, destroy_pipe, memory_barrier,
    storage_bindings, write_storage_bindings, COMPUTE_STAGE, SHADER_ACCESS,
};
use super::{pass_sync::SHADER_READ, pod_slice, Buffer, Gpu, Handle, Memory, PLANT_CULL_SPV};

// Large meshes write depth first. Smaller, numerous plants defer both
// passes until the pyramid can reject them.
pub(super) const EARLY_VERTICES: u32 = 96 * 3;

const STORAGE_BINDINGS: u32 = 4;
const COMPUTE_SHADER: u32 = 0x20;
const STORAGE_BUFFER: u32 = 0x20;
const INDIRECT_BUFFER: u32 = 0x100;
const DRAW_INDIRECT: u32 = 0x2;
const VERTEX_SHADER: u32 = 0x8;
const HOST: u32 = 0x4000;
const HOST_READ: u32 = 0x2000;
const INDIRECT_READ: u32 = 0x1;
const SHADER_WRITE: u32 = 0x40;

pub(super) struct PlantPass {
    supported: bool,
    pub(super) hiz_supported: bool,
    resources: Option<Box<Resources>>,
}

#[derive(Default)]
struct Resources {
    desc_layout: Handle,
    layout: Handle,
    pipeline: Handle,
    occlusion: Handle,
    records: Upload,
    flights: [Flight; 2],
}

#[derive(Default)]
struct Flight {
    pool: Handle,
    set: Handle,
    data: Upload,
    commands: Upload,
    command_words: usize,
    groups: u32,
    draws: u32,
}

struct Upload {
    allocation: Buffer,
    capacity: u64,
}

impl Default for Upload {
    fn default() -> Self {
        Self {
            allocation: Buffer::empty(),
            capacity: 0,
        }
    }
}

impl Upload {
    fn write(
        &mut self,
        gpu: &Gpu,
        words: &[u32],
        usage: u32,
        scratch: usize,
    ) -> Result<(), String> {
        let bytes = pod_slice(words);
        // Reserve the scan workspace on the GPU. Only the command prefix
        // needs an upload, as compute initializes every scratch word it reads.
        let size = u64::try_from(bytes.len() + scratch * 4).map_err(|_| "plant upload overflow")?;
        if size == 0 || size > u64::from(gpu.max_storage_range) {
            return Err(format!("invalid plant storage buffer size {size}"));
        }
        if size <= self.capacity {
            return gpu.write_buffer(&self.allocation, bytes);
        }
        let mut next = gpu.make_buffer(size, STORAGE_BUFFER | usage, Memory::Upload)?;
        if let Err(error) = gpu.write_buffer(&next, bytes) {
            gpu.destroy_buffer(&mut next);
            return Err(error);
        }
        gpu.destroy_buffer(&mut self.allocation);
        self.allocation = next;
        self.capacity = size;
        Ok(())
    }
}

impl PlantPass {
    pub(super) fn new(supported: bool, hiz_supported: bool) -> Self {
        Self {
            supported,
            hiz_supported,
            resources: None,
        }
    }

    pub(super) fn supported(&self) -> bool {
        self.supported
    }

    pub(super) fn indirect(&self, slot: usize) -> Handle {
        self.flight(slot)
            .map_or(null_mut(), |flight| flight.commands.allocation.buffer)
    }

    fn flight(&self, slot: usize) -> Option<&Flight> {
        let flight = &self.resources.as_ref()?.flights[slot];
        (flight.command_words != 0).then_some(flight)
    }
}

impl Resources {
    fn create(&mut self, gpu: &Gpu) -> Result<(), String> {
        let count = STORAGE_BINDINGS + u32::from(gpu.plant_pass.hiz_supported);
        let bindings = storage_bindings(count, COMPUTE_SHADER);
        self.desc_layout = create_desc_layout(gpu, &bindings)?;
        self.layout = create_pipe_layout(gpu, self.desc_layout, 16, COMPUTE_SHADER)?;
        self.pipeline = gpu.make_compute_pipe(PLANT_CULL_SPV, self.layout, "plant culling")?;
        for flight in &mut self.flights {
            (flight.pool, flight.set) = alloc_set(gpu, self.desc_layout, count)?;
        }
        Ok(())
    }

    fn destroy(&mut self, gpu: &Gpu) {
        for flight in &mut self.flights {
            if !flight.pool.is_null() {
                // SAFETY: Only an unsubmitted or retired pass releases its descriptor pools.
                unsafe { (gpu.fns.destroy_desc_pool)(gpu.device, flight.pool, null()) };
            }
            gpu.destroy_buffer(&mut flight.data.allocation);
            gpu.destroy_buffer(&mut flight.commands.allocation);
        }
        gpu.destroy_buffer(&mut self.records.allocation);
        if !self.occlusion.is_null() {
            // SAFETY: Both flights have retired before the pass is destroyed.
            unsafe { (gpu.fns.destroy_pipeline)(gpu.device, self.occlusion, null()) };
        }
        destroy_pipe(
            gpu,
            null_mut(),
            self.pipeline,
            self.layout,
            null_mut(),
            self.desc_layout,
        );
    }

    fn upload(
        &mut self,
        gpu: &Gpu,
        data: &[u32],
        records: Option<&[u32]>,
        commands: &[u32],
        groups: u32,
        draws: u32,
    ) -> Result<(), String> {
        let flight = &mut self.flights[gpu.flight];
        flight.data.write(gpu, data, 0, 0)?;
        flight.commands.write(
            gpu,
            commands,
            INDIRECT_BUFFER,
            groups as usize * super::plant_inputs::SCRATCH,
        )?;
        if let Some(records) = records {
            self.records.write(gpu, records, 0, 0)?;
        }
        if self.records.allocation.buffer.is_null() {
            return Err("missing plant placements".into());
        }
        let buffers = [
            flight.data.allocation.buffer,
            self.records.allocation.buffer,
            gpu.bone_bufs[gpu.flight].buffer,
            flight.commands.allocation.buffer,
        ];
        write_storage_bindings(gpu, flight.set, &buffers)?;
        flight.groups = groups;
        flight.draws = draws;
        flight.command_words = commands.len();
        Ok(())
    }
}

impl Gpu {
    pub(super) fn prepare_plants(
        &mut self,
        data: &[u32],
        records: Option<&[u32]>,
        commands: &[u32],
        groups: u32,
        draws: u32,
    ) -> Result<(), String> {
        if let Some(pass) = &mut self.plant_pass.resources {
            pass.flights[self.flight].command_words = 0;
        }
        if data.is_empty() {
            return Ok(());
        }
        if !self.plant_pass.supported() || groups == 0 || draws == 0 || groups.max(draws) > 65_535 {
            return Err(format!(
                "unsupported plant dispatch ({groups} groups, {draws} draws)"
            ));
        }
        let other = 1 - self.flight;
        if records.is_some() && self.plant_pass.flight(other).is_some() && self.flight_live[other] {
            self.wait_flight(other)?;
        }
        let creating = self.plant_pass.resources.is_none();
        let mut pass = self.plant_pass.resources.take().unwrap_or_default();
        let result = (|| {
            if creating {
                pass.create(self)?;
            }
            pass.upload(self, data, records, commands, groups, draws)
        })();
        if creating && result.is_err() {
            pass.destroy(self);
        } else {
            self.plant_pass.resources = Some(pass);
        }
        result
    }

    // Acquire may have rebuilt the depth targets after placement upload.
    pub(super) fn bind_hiz(&mut self) -> Result<(), String> {
        let pyramid = self.prepare_hiz()?;
        let pass = self
            .plant_pass
            .resources
            .as_deref()
            .ok_or("missing plant resources")?;
        let set = pass.flights[self.flight].set;
        if pass.occlusion.is_null() {
            let pipe = self.make_compute_pipe(
                super::PLANT_OCCLUSION_SPV,
                pass.layout,
                "Hi-Z plant culling",
            )?;
            self.plant_pass
                .resources
                .as_mut()
                .ok_or("missing plant resources")?
                .occlusion = pipe;
        }
        super::particle_pass::write_storage_bindings_from(self, set, 4, &[pyramid])
    }

    pub(super) fn record_plants(&self, occlusion: bool) {
        let Some(pass) = &self.plant_pass.resources else {
            return;
        };
        let Some(flight) = self.plant_pass.flight(self.flight) else {
            return;
        };
        // SAFETY: The submitted slot owns the bound set and buffers until its fence signals.
        unsafe {
            let pipe = if occlusion {
                // Depth draws have consumed the original commands and transforms.
                memory_barrier(
                    self,
                    COMPUTE_STAGE | DRAW_INDIRECT | VERTEX_SHADER,
                    COMPUTE_STAGE,
                    SHADER_WRITE | INDIRECT_READ | SHADER_READ,
                    SHADER_ACCESS,
                );
                pass.occlusion
            } else {
                pass.pipeline
            };
            (self.fns.cmd_bind_pipe)(self.cmd, 1, pipe);
            (self.fns.cmd_bind_set)(
                self.cmd,
                1,
                pass.layout,
                0,
                1,
                from_ref(&flight.set),
                0,
                null(),
            );
            for (phase, count) in [
                (0_u32, flight.groups),
                (1, flight.draws),
                (2, flight.groups),
            ] {
                if phase != 0 {
                    memory_barrier(
                        self,
                        COMPUTE_STAGE,
                        COMPUTE_STAGE,
                        SHADER_WRITE,
                        SHADER_ACCESS,
                    );
                }
                let threshold = if self.plants.hiz && !occlusion {
                    EARLY_VERTICES
                } else {
                    0
                };
                let params = [phase, self.extent_w, self.extent_h, threshold];
                (self.fns.cmd_push)(
                    self.cmd,
                    pass.layout,
                    COMPUTE_SHADER,
                    0,
                    16,
                    params.as_ptr().cast(),
                );
                (self.fns.cmd_dispatch)(self.cmd, count, 1, 1);
            }
        }
        let (read_stage, read_access) = if self.copy_picture {
            (HOST, HOST_READ)
        } else {
            (0, 0)
        };
        memory_barrier(
            self,
            COMPUTE_STAGE,
            DRAW_INDIRECT | VERTEX_SHADER | read_stage,
            SHADER_WRITE,
            INDIRECT_READ | SHADER_READ | read_access,
        );
    }

    pub(super) fn plant_commands(&self, slot: usize, words: usize) -> Result<Vec<u32>, String> {
        if words == 0 {
            return Ok(Vec::new());
        }
        let flight = self.plant_pass.flight(slot).ok_or("no plant dispatch")?;
        if words > flight.command_words {
            return Err("plant command read exceeds this frame's buffer".into());
        }
        self.read_words(flight.commands.allocation.memory, words)
    }

    pub(super) fn destroy_plant_pass(&mut self) {
        if let Some(mut pass) = self.plant_pass.resources.take() {
            pass.destroy(self);
        }
    }
}
