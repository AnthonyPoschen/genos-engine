use std::ptr::{from_ref, null, null_mut};

use super::particle_pass::{destroy_pipe, write_card_image, COMPUTE_STAGE};
use super::pass_sync::{
    COLOR_ATTACHMENT_OUTPUT, COLOR_READ, COLOR_WRITE, DEPTH_READ, DEPTH_WRITE,
    EARLY_FRAGMENT_TESTS, LATE_FRAGMENT_TESTS, SHADER_READ, TRANSFER,
};
use super::{Buffer, Gpu, Handle, Memory, PLANT_HIZ_SPV};

const TILE: u32 = 16;
const WORDS_PER_TILE: u64 = 17;
const COMPUTE_SHADER: u32 = 0x20;
const STORAGE_BUFFER: u32 = 0x20;
const SHADER_WRITE: u32 = 0x40;
const DEPTH_TESTS: u32 = EARLY_FRAGMENT_TESTS | LATE_FRAGMENT_TESTS;

#[derive(Default)]
pub(super) struct HiZ {
    resources: Option<Box<Resources>>,
}

#[derive(Default)]
struct Resources {
    desc_layout: Handle,
    layout: Handle,
    pipeline: Handle,
    flights: [Flight; 2],
}

struct Flight {
    pool: Handle,
    set: Handle,
    pyramid: Buffer,
    bytes: u64,
}

impl Default for Flight {
    fn default() -> Self {
        Self {
            pool: null_mut(),
            set: null_mut(),
            pyramid: Buffer::empty(),
            bytes: 0,
        }
    }
}

impl Resources {
    fn create(&mut self, gpu: &Gpu) -> Result<(), String> {
        self.desc_layout = gpu.binding_layout(&[(0, 1, COMPUTE_SHADER), (1, 7, COMPUTE_SHADER)])?;
        self.layout = gpu.set_only_layout(self.desc_layout)?;
        self.pipeline = gpu.make_compute_pipe(PLANT_HIZ_SPV, self.layout, "plant depth pyramid")?;
        for flight in &mut self.flights {
            flight.pool = gpu.desc_pool_mixed()?;
            flight.set = gpu.alloc_one(flight.pool, self.desc_layout)?;
        }
        Ok(())
    }

    fn destroy(&mut self, gpu: &Gpu) {
        for flight in &mut self.flights {
            if !flight.pool.is_null() {
                // SAFETY: Only creation failure or device teardown frees these descriptor sets.
                unsafe { (gpu.fns.destroy_desc_pool)(gpu.device, flight.pool, null()) };
            }
            gpu.destroy_buffer(&mut flight.pyramid);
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
}

impl Gpu {
    fn hiz_groups(&self) -> (u32, u32) {
        (self.extent_w.div_ceil(TILE), self.extent_h.div_ceil(TILE))
    }

    // Avoid splitting the render pass for a handful of attachments.
    pub(super) fn skin_hiz(&mut self, candidates: usize) -> Option<Handle> {
        if candidates < 16
            || !self.plant_pass.hiz_supported
            || self.wire_on
            || self.depth_pipeline.is_null()
            || self.render_pass_store.is_null()
            || self.keep_pass_store.is_null()
        {
            return None;
        }
        self.prepare_hiz().ok()
    }

    pub(super) fn prepare_hiz(&mut self) -> Result<Handle, String> {
        let (x, y) = self.hiz_groups();
        let bytes = u64::from(x) * u64::from(y) * WORDS_PER_TILE * 4;
        if bytes == 0 || bytes > u64::from(self.max_storage_range) {
            return Err(format!("invalid plant depth pyramid size {bytes}"));
        }
        let creating = self.plant_hiz.resources.is_none();
        let mut pass = self.plant_hiz.resources.take().unwrap_or_default();
        let result = (|| {
            if creating {
                pass.create(self)?;
            }
            let flight = &mut pass.flights[self.flight];
            if bytes != flight.bytes {
                let pyramid = self.make_buffer(bytes, STORAGE_BUFFER, Memory::Device)?;
                self.destroy_buffer(&mut flight.pyramid);
                flight.pyramid = pyramid;
                flight.bytes = bytes;
                self.write_storage(flight.set, 1, &flight.pyramid);
            }
            write_card_image(self, flight.set, self.depth.view, self.atlas_sampler);
            Ok(flight.pyramid.buffer)
        })();
        if creating && result.is_err() {
            pass.destroy(self);
        } else {
            self.plant_hiz.resources = Some(pass);
        }
        result
    }

    pub(super) fn record_hiz(&self) {
        let Some(pass) = &self.plant_hiz.resources else {
            return;
        };
        let flight = &pass.flights[self.flight];
        self.barrier_aspect(
            self.depth.image,
            2,
            3,
            5,
            DEPTH_TESTS,
            COMPUTE_STAGE,
            DEPTH_WRITE,
            SHADER_READ,
        );
        let (x, y) = self.hiz_groups();
        // SAFETY: The current flight retains both descriptors and the pipeline until its fence signals.
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, pass.pipeline);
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
            (self.fns.cmd_dispatch)(self.cmd, x, y, 1);
        }
        self.buffer_barrier(
            flight.pyramid.buffer,
            COMPUTE_STAGE,
            COMPUTE_STAGE,
            SHADER_WRITE,
            SHADER_READ,
        );
        self.barrier_aspect(
            self.depth.image,
            2,
            5,
            3,
            COMPUTE_STAGE,
            DEPTH_TESTS,
            SHADER_READ,
            DEPTH_READ | DEPTH_WRITE,
        );
        self.image_barrier(
            self.color.image,
            6,
            6,
            COLOR_ATTACHMENT_OUTPUT | TRANSFER,
            COLOR_ATTACHMENT_OUTPUT,
            COLOR_WRITE,
            COLOR_READ | COLOR_WRITE,
        );
    }

    pub(super) fn destroy_hiz(&mut self) {
        if let Some(mut pass) = self.plant_hiz.resources.take() {
            pass.destroy(self);
        }
    }
}
