// The scope lens's history buffer (`scope.rs`, `scope_lens.glsl`, ADR 0052).
// Included by gpu.rs: `impl Gpu`.

impl Gpu {
    fn prepare_optics(
        &mut self,
        scope: Option<&crate::scope::ScopeView>,
        camera: &genos_scene::Camera,
        aspect: f32,
        lens: &crate::scope::LensFrame,
        gain_stops: u8,
    ) {
        if let Some(view) = scope {
            self.scope_portal = view.portal_words(camera);
            self.scope_lens = view.lens_words(camera.view_tan, aspect, lens);
        } else {
            self.scope_portal = [0; crate::scope::PORTAL_WORDS];
            self.scope_lens = [0; crate::scope::LENS_WORDS];
        }
        self.scope_lens[7] |= u32::from(gain_stops.min(7)) << 13;
    }

    /// Bytes of the lens history: two halves (one per frame parity) of one
    /// RGBA16F texel per pixel.
    fn lens_history_bytes(&self) -> u64 {
        u64::from(self.extent_w.max(1)) * u64::from(self.extent_h.max(1)) * 16
    }

    /// Make the lens history when a lens first needs it, and bind it
    /// (binding 21). True when it was just made: its content is not a frame.
    /// No render image: a storage buffer, made once per frame size.
    pub(crate) fn ensure_lens_history(&mut self) -> Result<bool, String> {
        if !self.lens_hist.buffer.is_null() {
            return Ok(false);
        }
        if !self.lighting.ready {
            return Ok(false);
        }
        self.wait_all_inflight()?;
        self.lens_hist = self.make_buffer(self.lens_history_bytes(), 0x20, Memory::Device)?;
        if !crate::gate::guard(crate::gate::SCOPE_ONE_VIEW) {
            // Knocked out: a lens image, as a picture-in-picture target would make.
            self.lens_knock = self.make_image(97, 0x8, 1, self.extent_w.max(1), self.extent_h.max(1))?;
        }
        self.write_lighting_sets()?;
        Ok(true)
    }

    /// The lens history is bound and its frame is drawn this frame.
    pub(crate) fn lens_history_ready(&self) -> bool {
        !self.lens_hist.buffer.is_null()
    }

    /// Free the lens history (a resize, a teardown). The caller has waited for
    /// the frames in flight and rewrites the sets.
    fn drop_lens_history(&mut self) {
        let mut hist = std::mem::replace(&mut self.lens_hist, Buffer::empty());
        self.destroy_buffer(&mut hist);
        let mut knock = std::mem::replace(&mut self.lens_knock, Image::empty());
        if !knock.image.is_null() {
            self.destroy_image(&mut knock);
        }
    }
}

impl Renderer {
    /// Set this frame's remote camera. An active optic takes priority.
    pub fn set_monitor(&mut self, view: Option<crate::monitor::MonitorView>) {
        self.monitor = view;
    }

    /// The optic the eye looks through from the next draw (`docs/systems/scopes.md`).
    /// `None` draws no lens. The frame stays at 1x
    /// ([`crate::scope::ScopeView::render_tan`]); the weapon goes through
    /// [`crate::scope::viewmodel_pose`] (the near plane). The lens adds no
    /// render image; at high quality it makes one lens history buffer.
    pub fn set_scope(&mut self, view: Option<crate::scope::ScopeView>) {
        self.scope = view;
    }

    /// The optic set by [`Self::set_scope`].
    #[must_use]
    pub fn scope(&self) -> Option<&crate::scope::ScopeView> {
        self.scope.as_ref()
    }

    /// Request direct rasterization for visible magnified optics. Other
    /// poses use the screen lens. This is off by default.
    pub fn set_native_scope(&mut self, enabled: bool) {
        self.native_scope = enabled;
    }

    /// Whether the most recent draw used a magnified raster inside the glass.
    #[must_use]
    pub fn native_scope_active(&self) -> bool {
        self.gpu.scope_lens[7] & crate::scope::NATIVE != 0
    }
}
