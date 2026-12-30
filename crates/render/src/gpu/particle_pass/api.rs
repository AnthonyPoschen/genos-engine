use crate::particle_sim::{ParticleFault, ParticleStats};

impl crate::gpu::Renderer {
    /// Last world effect frame in milliseconds. Returns update (including births),
    /// projection, sorting and gather, volume lighting, card draw and HDR composite.
    /// Call after readback or finish_gpu_times. Unavailable spans report zero.
    #[must_use]
    pub fn world_effect_times_ms(&self) -> [f64; 6] {
        let gpu = &self.gpu;
        let Some(pass) = gpu.particle_pass.as_ref().filter(|_| gpu.particle_stamped && gpu.effect_frame.is_some()) else {
            return [0.; 6];
        };
        let pool = pass.flights[gpu.particle_submitted].queries;
        [(10,11), (11,12), (12,13), (8,9), (2,3), (14,15)]
            .map(|(a,b)| gpu.particle_query_ms(pool, a, b))
    }

    /// GPU time for the last submitted world-space volume lighting pass,
    /// including field construction and receiver lighting. Read after
    /// `finish_gpu_times` on a profiled frame. Zero means unavailable.
    #[must_use]
    pub fn particle_volume_ms(&self) -> f64 {
        let gpu = &self.gpu;
        let Some(pass) = gpu.particle_pass.as_ref().filter(|_| gpu.particle_stamped) else {
            return 0.;
        };
        gpu.particle_query_ms(pass.flights[gpu.particle_submitted].queries, 8, 9)
    }

    /// Seconds the next particle step integrates. Zero keeps the particles still.
    pub fn set_particle_dt(&mut self, dt: f32) {
        self.gpu.particle_dt = dt;
    }

    /// A stage-1 mutation. [`ParticleFault::None`] is the specified step.
    pub fn set_particle_fault(&mut self, fault: ParticleFault) {
        self.gpu.particle_fault = fault;
    }

    /// Depth samples the next step tests. `width` or `height` of zero disables it.
    ///
    /// This is the test override. A frame with `depth_collision` and no upload
    /// samples the previous frame's scene depth image instead.
    pub fn set_particle_depth(&mut self, width: u32, height: u32, samples: &[f32]) {
        self.gpu.particle_depth_size = (width, height);
        self.gpu.particle_depth.clear();
        self.gpu.particle_depth.extend_from_slice(samples);
    }

    /// Skip the lighting passes.
    ///
    /// The lighting header barrier orders compute by itself. The flight-barrier
    /// test turns lighting off so that barrier is not the one under test.
    pub fn suspend_lighting(&mut self) {
        self.gpu.lighting.ready = false;
    }

    /// Wait the other flight on the CPU before recording particles.
    ///
    /// The shipping path leaves this off. The lavapipe frame-time note turns it
    /// on to time the old fence.
    pub fn set_particle_cpu_fence(&mut self, on: bool) {
        self.gpu.particle_cpu_fence = on;
    }

    /// The next frame resets its fence and returns out of date before submit.
    pub fn fail_next_acquire(&mut self) {
        self.gpu.fail_next_acquire();
    }

    /// The teardown drain ran before a buffer or image was freed.
    #[must_use]
    pub fn teardown_drained(&self) -> bool {
        self.gpu.teardown_drained()
    }

    /// A teardown free happened before the drain.
    #[must_use]
    pub fn freed_before_drain(&self) -> bool {
        self.gpu.freed_before_drain()
    }

    /// Non-null buffers and images freed after the drain.
    #[must_use]
    pub fn teardown_frees(&self) -> u32 {
        self.gpu.teardown_frees()
    }

    /// Exclusive prefix from the particle block scan, and the scan total.
    ///
    /// # Errors
    ///
    /// Returns an error when the scan cannot be submitted or read back.
    pub fn particle_exclusive_scan(&mut self, values: &[u32]) -> Result<(Vec<u32>, u32), String> {
        self.gpu.particle_exclusive_scan(values)
    }

    /// Last completed particle step. Times are 0 before a frame, or when the
    /// device has no timestamp queries. They are lavapipe timestamps, not a
    /// score against a desktop GPU.
    #[must_use]
    pub fn particle_stats(&self) -> ParticleStats {
        self.gpu.particle_stats
    }

    /// Wait both frames in flight so a later position read is not racing a submit.
    ///
    /// # Errors
    ///
    /// Returns an error when a fence wait fails.
    pub fn finish_particles(&mut self) -> Result<(), String> {
        self.gpu.finish_particles()
    }

    /// Pipelines, layouts, sets, and buffers the particle pass owns.
    ///
    /// The reflect sync child prints these so a validation line can be tied to
    /// a particle object. Handles are the values Vulkan returns.
    #[must_use]
    pub fn particle_validation_handles(&self) -> Vec<u64> {
        self.gpu.particle_validation_handles()
    }

    /// Workgroup size and group count of the sim dispatch the shader ran.
    ///
    /// # Errors
    ///
    /// Returns an error when the state buffer cannot be mapped.
    pub fn particle_sim_launch(&self) -> Result<(u32, u32), String> {
        self.gpu.particle_sim_launch()
    }

    /// Block-sum scan launch: workgroup size and group count.
    ///
    /// # Errors
    ///
    /// Returns an error when the state buffer cannot be mapped.
    pub fn particle_scan_launch(&self) -> Result<(u32, u32), String> {
        self.gpu.particle_scan_launch()
    }

    /// Init, death, emit, and compact spans inside `sim_ms`, in milliseconds.
    #[must_use]
    pub fn particle_sim_parts(&self) -> [f64; 4] {
        self.gpu.particle_sim_parts()
    }

    /// Compacted positions from the last waited frame, metres.
    ///
    /// The frame must have copied the picture. The copy is the host mirror of
    /// the device compact, taken after the sim timestamps.
    ///
    /// # Errors
    ///
    /// Returns an error when that copy is missing or cannot be mapped.
    pub fn particle_positions(&self) -> Result<Vec<[f32; 3]>, String> {
        self.gpu.particle_positions()
    }

    /// `VkMemoryPropertyFlags` for the slot buffer, the dead ring, and a compact.
    ///
    /// Bit 1 is `VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT`. The value is the type
    /// the allocation bound, not the request.
    #[must_use]
    pub fn particle_store_memory_flags(&self) -> [u32; 3] {
        self.gpu.particle_store_memory_flags()
    }

    /// Record the 4-byte touch-read witness in the next compute recording.
    ///
    /// Shipping frames leave it off. The sync test turns it on so the layer
    /// can see a same-recording hazard when the ring barrier is missing.
    pub fn set_particle_sync_witness(&mut self, on: bool) {
        self.gpu.particle_sync_witness = on;
    }
}
