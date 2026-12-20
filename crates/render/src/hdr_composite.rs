impl Gpu {
    fn defer_hdr(&self) -> bool {
        self.hdr_output != crate::hdr_output::HdrSwapchain::Sdr
            && self.lighting_active()
            && !self.lighting.hdr.legacy_bytes
            && !self.lighting.agx_pipe.is_null()
            && (self.reflection.enabled || self.glass_span.1 != 0 || self.overlay_count != 0)
    }

    // Mirrors, water, panes and UI blend in display RGB. Encode the result
    // for the swapchain and the BGRA readback together, once they are done.
    fn finish_hdr(&self, slot: usize) {
        if !self.defer_hdr() {
            return;
        }
        let buffer = if self.format == crate::hdr_output::FORMAT_R16F {
            self.lighting.hdr_encode.buffer
        } else {
            self.lighting.out.buffer
        };
        let (w, h) = (self.extent_w, self.extent_h);
        let image = self.color.image;
        self.memory_barrier(0x1000, 0x1000, 0x800, 0x1000);
        self.copy_image_buffer(image, 6, buffer, w, h, true, 0);
        self.memory_barrier(0x1000, 0x800, 0x1000, 0x20 | 0x40);
        unsafe {
            (self.fns.cmd_bind_set)(
                self.cmd,
                1,
                self.lighting.layout,
                0,
                1,
                &self.lighting.sets[slot],
                0,
                std::ptr::null(),
            );
            (self.fns.cmd_bind_pipe)(self.cmd, 1, self.lighting.agx_pipe);
            self.push_display_words([w, h, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            (self.fns.cmd_dispatch)(self.cmd, w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.memory_barrier(0x800, 0x1000, 0x40, 0x800);
        self.image_barrier(image, 6, 7, 0x1000, 0x1000, 0x800, 0x1000);
        self.copy_image_buffer(image, 7, buffer, w, h, false, 0);
        self.image_barrier(image, 7, 6, 0x1000, 0x1000, 0x1000, 0x800);
    }
}
