impl Renderer {
    /// Blur the scene before overlays. Zero restores normal resolve. Values from one to four widen the blur.
    pub fn set_defocus(&mut self, amount: f32) {
        self.gpu.defocus = if amount.is_finite() && crate::gate::guard(crate::gate::DEFOCUS) {
            amount.clamp(0.0, 4.0)
        } else {
            0.0
        };
    }

    /// Requested defocus on this renderer.
    pub fn defocus(&self) -> f32 {
        self.gpu.defocus
    }

    /// Picture filter for the next draw. The renderer starts at `Off`.
    pub fn set_antialias(&mut self, mode: Antialias) {
        self.gpu.antialias = mode;
    }

    pub fn antialias(&self) -> Antialias {
        self.gpu.antialias
    }
}

#[derive(Clone, Copy, PartialEq)]
enum RasterStage { World, Glass }

impl Gpu {
    fn ensure_glass_pipeline(&mut self) -> Result<(), String> {
        if self.glass_pipeline.is_null() {
            self.frag_override = Some(include_bytes!(concat!(env!("OUT_DIR"), "/glass.frag.spv")));
            self.depth_write_force = Some(false);
            let result = self.make_pipeline(true, true, false);
            self.depth_write_force = None;
            self.frag_override = None;
            self.glass_pipeline = result?;
        }
        Ok(())
    }

    // Scene and G-buffer shaders take the high bits as the SSBO index.
    // The low 16 bits select a plant or blade, with no extra draw per copy.
    fn draw_span(&self, draw: &DrawSpan) {
        debug_assert!((1..=65535).contains(&draw.copies));
        self.draw_geometry(draw, draw.copies, (draw.instance << 16) | draw.first_copy);
    }

    fn draw_geometry(&self, draw: &DrawSpan, copies: u32, instance: u32) {
        // SAFETY: upload_shapes validates signed base offsets. The local u32
        // stream belongs to this resident vertex block and shares its lifetime.
        unsafe {
            if let Some(index) = draw.index_bytes {
                let offset = u64::from(draw.first) * shapes::STRIDE + index;
                (self.fns.cmd_bind_index)(self.cmd, self.shapes[draw.page].buffer, offset, 1);
                (self.fns.cmd_draw_indexed)(self.cmd, draw.count, copies, 0, draw.first.cast_signed(), instance);
            } else {
                (self.fns.cmd_draw)(self.cmd, draw.count, copies, draw.first, instance);
            }
        }
    }

    fn make_aa_pipes(&mut self) -> Result<(), String> {
        #[repr(C)]
        struct Binding {
            binding: u32,
            kind: u32,
            count: u32,
            stages: u32,
            samplers: *const c_void,
        }
        #[repr(C)]
        struct SetInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            count: u32,
            bindings: *const Binding,
        }
        let bindings = [0, 1, 2, 3, 4].map(|binding| Binding {
            binding,
            kind: 7,
            count: 1,
            stages: 0x20,
            samplers: std::ptr::null(),
        });
        let set_info = SetInfo {
            s_type: 32,
            next: std::ptr::null(),
            flags: 0,
            count: 5,
            bindings: bindings.as_ptr(),
        };
        unsafe {
            check(
                (self.fns.create_desc_layout)(
                    self.device,
                    &set_info as *const SetInfo as *const u8,
                    std::ptr::null(),
                    &mut self.aa_desc_layout,
                ),
                "aa descriptor layout",
            )?;
        }
        #[repr(C)]
        struct Range {
            stage: u32,
            offset: u32,
            size: u32,
        }
        #[repr(C)]
        struct LayoutInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            set_count: u32,
            sets: *const Handle,
            push_count: u32,
            push: *const Range,
        }
        let sets = [self.aa_desc_layout];
        let push = Range {
            stage: 0x20,
            offset: 0,
            size: 128,
        };
        let layout = LayoutInfo {
            s_type: 30,
            next: std::ptr::null(),
            flags: 0,
            set_count: 1,
            sets: sets.as_ptr(),
            push_count: 1,
            push: &push,
        };
        unsafe {
            check(
                (self.fns.create_layout)(
                    self.device,
                    &layout as *const LayoutInfo as *const u8,
                    std::ptr::null(),
                    &mut self.aa_layout,
                ),
                "aa pipeline layout",
            )?;
        }
        self.aa_fxaa = self.make_aa_pipe(FXAA_SPV)?;
        self.temporal.pipe = self.make_aa_pipe(TAA_SPV)?;
        #[repr(C)]
        struct Size {
            kind: u32,
            count: u32,
        }
        #[repr(C)]
        struct PoolInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            max_sets: u32,
            size_count: u32,
            sizes: *const Size,
        }
        let size = Size { kind: 7, count: 10 };
        let pool = PoolInfo {
            s_type: 33,
            next: std::ptr::null(),
            flags: 0,
            max_sets: 2,
            size_count: 1,
            sizes: &size,
        };
        unsafe {
            check(
                (self.fns.create_desc_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut self.aa_pool,
                ),
                "aa descriptor pool",
            )?;
            #[repr(C)]
            struct Alloc {
                s_type: i32,
                next: *const c_void,
                pool: Handle,
                count: u32,
                layouts: *const Handle,
            }
            let layouts = [self.aa_desc_layout, self.aa_desc_layout];
            let alloc = Alloc {
                s_type: 34,
                next: std::ptr::null(),
                pool: self.aa_pool,
                count: 2,
                layouts: layouts.as_ptr(),
            };
            check(
                (self.fns.alloc_desc)(
                    self.device,
                    &alloc as *const Alloc as *const u8,
                    self.aa_sets.as_mut_ptr(),
                ),
                "aa descriptor sets",
            )?;
        }
        Ok(())
    }

    fn make_aa_pipe(&self, code: &[u8]) -> Result<Handle, String> {
        let module = self.shader(code)?;
        #[repr(C)]
        struct Stage {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            stage: u32,
            module: Handle,
            name: *const i8,
            spec: *const c_void,
        }
        #[repr(C)]
        struct Pipe {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            stage: Stage,
            layout: Handle,
            base: Handle,
            base_index: i32,
        }
        let pipe = Pipe {
            s_type: 29,
            next: std::ptr::null(),
            flags: 0,
            stage: Stage {
                s_type: 18,
                next: std::ptr::null(),
                flags: 0,
                stage: 0x20,
                module,
                name: b"main\0".as_ptr() as *const i8,
                spec: std::ptr::null(),
            },
            layout: self.aa_layout,
            base: std::ptr::null_mut(),
            base_index: -1,
        };
        let mut pipeline = std::ptr::null_mut();
        unsafe {
            let result = (self.fns.create_compute)(
                self.device,
                self.pipeline_cache,
                1,
                &pipe as *const Pipe as *const u8,
                std::ptr::null(),
                &mut pipeline,
            );
            (self.fns.destroy_shader)(self.device, module, std::ptr::null());
            check(result, "aa compute pipeline")?;
        }
        Ok(pipeline)
    }

    fn make_aa_targets(&mut self) -> Result<(), String> {
        self.destroy_aa_targets();
        let w = self.extent_w;
        let h = self.extent_h;
        let presented = w as u64 * h as u64 * 4;
        for slot in 0..2 {
            self.aa_src[slot] = self.make_buffer(presented, 0x20 | 0x1 | 0x2, crate::gpu::Memory::Device)?;
            self.aa_dst[slot] = self.make_buffer(presented, 0x20 | 0x1 | 0x2, crate::gpu::Memory::Device)?;
            self.color_layout[slot] = 0;
        }
        // Descriptor sets come from make_aa_pipes, which now runs after the first
        // clear present. Bind them once those sets exist.
        if !self.aa_sets[0].is_null() {
            self.write_aa_sets()?;
        }
        Ok(())
    }

    fn write_aa_sets(&self) -> Result<(), String> {
        for slot in 0..2 {
            self.write_aa_buffers(slot, 0, [self.aa_src[slot].buffer, self.aa_dst[slot].buffer]);
        }
        Ok(())
    }

    fn write_aa_buffers<const N: usize>(&self, slot: usize, first: u32, buffers: [Handle; N]) {
        #[repr(C)]
        struct BufInfo {
            buffer: Handle,
            offset: u64,
            range: u64,
        }
        #[repr(C)]
        struct Write {
            s_type: i32,
            next: *const c_void,
            set: Handle,
            binding: u32,
            element: u32,
            count: u32,
            kind: u32,
            image: *const c_void,
            buffer: *const BufInfo,
            texel: *const c_void,
        }
        let infos = buffers.map(|buffer| BufInfo { buffer, offset: 0, range: u64::MAX });
        let writes: [Write; N] = std::array::from_fn(|i| Write {
            s_type: 35,
            next: std::ptr::null(),
            set: self.aa_sets[slot],
            binding: first + i as u32,
            element: 0,
            count: 1,
            kind: 7,
            image: std::ptr::null(),
            buffer: &infos[i],
            texel: std::ptr::null(),
        });
        unsafe {
            (self.fns.update_desc)(self.device, N as u32, writes.as_ptr().cast(), 0, std::ptr::null());
        }
    }

    fn destroy_aa_targets(&mut self) {
        self.release_native_aa();
        self.temporal.previous = None;
        for slot in 0..2 {
            let mut history = std::mem::replace(&mut self.temporal.history[slot], Buffer::empty());
            self.destroy_buffer(&mut history);
            let mut src = std::mem::replace(&mut self.aa_src[slot], Buffer::empty());
            let mut dst = std::mem::replace(&mut self.aa_dst[slot], Buffer::empty());
            self.destroy_buffer(&mut src);
            self.destroy_buffer(&mut dst);
            self.color_layout[slot] = 0;
        }
    }

    fn is_nanite_skipped(&self, instance: u32) -> bool {
        self.nanite_skip_instance
            .get(instance as usize)
            .copied()
            .unwrap_or(false)
    }

    fn clear_scene_targets(&self, fb: Handle, width: u32, height: u32) {
        let [r, g, b] = self.background;
        let clears = [[r, g, b, 1.0_f32], [0.0, 0.0, 0.0, 0.0]];
        #[repr(C)]
        struct Offset { x: i32, y: i32 }
        #[repr(C)]
        struct Extent { w: u32, h: u32 }
        #[repr(C)]
        struct Rect { offset: Offset, extent: Extent }
        #[repr(C)]
        struct RpBegin {
            s_type: i32,
            next: *const c_void,
            pass: Handle,
            fb: Handle,
            area: Rect,
            clear_count: u32,
            clears: *const f32,
        }
        let pass = if !self.render_pass_store.is_null() {
            self.render_pass_store
        } else {
            self.render_pass
        };
        let rp = RpBegin {
            s_type: 43,
            next: std::ptr::null(),
            pass,
            fb,
            area: Rect {
                offset: Offset { x: 0, y: 0 },
                extent: Extent { w: width, h: height },
            },
            clear_count: 2,
            clears: clears.as_ptr().cast(),
        };
        // SAFETY: `self.cmd` is recording, `fb` matches `width x height`, and `pass` clears color+depth.
        unsafe {
            (self.fns.cmd_begin_rp)(self.cmd, std::ptr::from_ref(&rp).cast(), 0);
            (self.fns.cmd_end_rp)(self.cmd);
        }
    }

    fn raster_legacy_view(
        &self,
        fb: Handle,
        width: u32,
        height: u32,
        matrix: &[f32; 16],
        pass_idx: usize,
        overlay: bool,
    ) {
        let has_legacy_draws = self.draws.iter().any(|d| !self.is_nanite_skipped(d.instance));
        let draw_overlay = overlay && self.overlay_count > 0 && !self.overlay_pipeline.is_null();
        if !has_legacy_draws && !draw_overlay {
            return;
        }
        #[repr(C)]
        struct Offset { x: i32, y: i32 }
        #[repr(C)]
        struct Extent { w: u32, h: u32 }
        #[repr(C)]
        struct Rect { offset: Offset, extent: Extent }
        #[repr(C)]
        struct RpBegin {
            s_type: i32,
            next: *const c_void,
            pass: Handle,
            fb: Handle,
            area: Rect,
            clear_count: u32,
            clears: *const f32,
        }
        let rp = RpBegin {
            s_type: 43,
            next: std::ptr::null(),
            pass: self.keep_pass_store,
            fb,
            area: Rect {
                offset: Offset { x: 0, y: 0 },
                extent: Extent { w: width, h: height },
            },
            clear_count: 0,
            clears: std::ptr::null(),
        };
        // SAFETY: `self.cmd` is recording and `self.keep_pass_store` loads color + Nanite-resolved depth.
        unsafe {
            (self.fns.cmd_begin_rp)(self.cmd, std::ptr::from_ref(&rp).cast(), 0);
            if has_legacy_draws {
                self.raster_world_passes(width, height, matrix, RasterStage::World, pass_idx..pass_idx + 1);
            }
            if draw_overlay {
                self.draw_overlay_quads(width, height);
            }
            (self.fns.cmd_end_rp)(self.cmd);
        }
    }

    fn raster_scene_after_nanite(&self, fb: Handle, width: u32, height: u32, matrix: &[f32; 16], overlay: bool) {
        let has_legacy_draws = self.draws.iter().any(|d| !self.is_nanite_skipped(d.instance));
        let draw_overlay = overlay && self.overlay_count > 0 && !self.overlay_pipeline.is_null();
        if !has_legacy_draws && !draw_overlay {
            return;
        }
        #[repr(C)]
        struct Offset { x: i32, y: i32 }
        #[repr(C)]
        struct Extent { w: u32, h: u32 }
        #[repr(C)]
        struct Rect { offset: Offset, extent: Extent }
        #[repr(C)]
        struct RpBegin {
            s_type: i32,
            next: *const c_void,
            pass: Handle,
            fb: Handle,
            area: Rect,
            clear_count: u32,
            clears: *const f32,
        }
        let rp = RpBegin {
            s_type: 43,
            next: std::ptr::null(),
            pass: self.keep_pass_store,
            fb,
            area: Rect {
                offset: Offset { x: 0, y: 0 },
                extent: Extent { w: width, h: height },
            },
            clear_count: 0,
            clears: std::ptr::null(),
        };
        // SAFETY: `self.cmd` is recording and `self.keep_pass_store` loads color + Nanite-resolved depth.
        unsafe {
            (self.fns.cmd_begin_rp)(self.cmd, std::ptr::from_ref(&rp).cast(), 0);
            if has_legacy_draws {
                self.raster_world(width, height, matrix, RasterStage::World);
            }
            if draw_overlay {
                self.draw_overlay_quads(width, height);
            }
            (self.fns.cmd_end_rp)(self.cmd);
        }
    }

    fn raster_scene(&self, fb: Handle, width: u32, height: u32, matrix: &[f32; 16], overlay: bool) {
        let [r, g, b] = self.background;
        let mut clears = [[r, g, b, 1.0], [0.0, 0.0, 0.0, 0.0]];
        #[repr(C)]
        struct Offset {
            x: i32,
            y: i32,
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
        }
        #[repr(C)]
        struct Rect {
            offset: Offset,
            extent: Extent,
        }
        #[repr(C)]
        struct RpBegin {
            s_type: i32,
            next: *const c_void,
            pass: Handle,
            fb: Handle,
            area: Rect,
            clear_count: u32,
            clears: *const f32,
        }
        let pass = if (self.store_scene_depth || self.glass_span.1 > 0 || self.reflection.enabled) && !self.render_pass_store.is_null() {
            self.render_pass_store
        } else {
            self.render_pass
        };
        let rp = RpBegin {
            s_type: 43,
            next: std::ptr::null(),
            pass,
            fb,
            area: Rect {
                offset: Offset { x: 0, y: 0 },
                extent: Extent {
                    w: width,
                    h: height,
                },
            },
            clear_count: 2,
            clears: clears.as_mut_ptr() as *const f32,
        };
        unsafe {
            (self.fns.cmd_begin_rp)(self.cmd, &rp as *const RpBegin as *const u8, 0);
            self.raster_world(width, height, matrix, RasterStage::World);
            if overlay && self.overlay_count > 0 && !self.overlay_pipeline.is_null() {
                self.draw_overlay_quads(width, height);
            }
            (self.fns.cmd_end_rp)(self.cmd);
        }
    }

    fn raster_world(&self, width: u32, height: u32, matrix: &[f32; 16], stage: RasterStage) {
        let passes = if self.monitor.is_some() { 3 } else if self.scope_mask.is_some() { 2 } else { 1 };
        self.raster_world_passes(width, height, matrix, stage, 0..passes);
    }

    fn raster_world_passes(
        &self,
        width: u32,
        height: u32,
        matrix: &[f32; 16],
        stage: RasterStage,
        pass_range: std::ops::Range<usize>,
    ) {
        unsafe {
            let world_pipe = if self.wire_on {
                self.wire_pipeline
            } else if self.lighting_active() {
                self.lighting.gbuffer_pipe
            } else {
                self.pipeline
            };
            let depth_first = !self.wire_on && !self.depth_pipeline.is_null();
            let native = self.scope_mask;
            let full = [0i32, 0, width.cast_signed(), height.cast_signed()];
            self.bind_raster_set();
            let viewport = [0.0f32, 0.0, width as f32, height as f32, 0.0, 1.0];
            (self.fns.cmd_viewport)(self.cmd, 0, 1, viewport.as_ptr());
            let total_passes = if self.monitor.is_some() { 3 } else if native.is_some() { 2 } else { 1 };
            let end = pass_range.end.min(total_passes);
            for pass in pass_range.start..end {
                let zoomed = pass != 0;
                let mut portal = self.scope_portal_words();
                portal[12..].fill(0);
                if stage == RasterStage::Glass && self.lighting_active() && self.cone.volume_push.is_some_and(|push| {
                    let needed = CONE_SPECULAR_FLAG | CONE_BOUNCE_FLAG;
                    push[8] & needed == needed && self.lighting.settings.cone.view == genos_scene::ConeView::Light
                        && self.cone.debug_view_mode == crate::ViewMode::Full
                }) {
                    portal[12] = 1.0f32.to_bits();
                }
                let mut scissor = full;
                let mut projection = *matrix;
                if let Some(frame) = self.monitor {
                    let side = if zoomed {
                        let Some(panel) = frame.panels[pass - 1] else { continue };
                        projection = panel.projection;
                        scissor = panel.scissor.map(|v| genos_math::floor_i32(f64::from(v.trunc())));
                        -1. - pass as f32
                    } else { 2. };
                    portal[12..].copy_from_slice(&[2. / width as f32, 2. / height as f32, 0., side].map(f32::to_bits));
                }
                if let Some(mask) = native {
                    let radius = mask.radius * height as f32 * 0.5;
                    let cx = (1. + mask.centre[0]) * width as f32 * 0.5;
                    let cy = (1. + mask.centre[1]) * height as f32 * 0.5;
                    let side = if zoomed { -1. } else { 1. };
                    portal[12..].copy_from_slice(&[cx, cy, radius * radius, side].map(f32::to_bits));
                    if zoomed {
                        projection = mask.project(projection);
                        let [x, y] = [cx, cy].map(|c| genos_math::floor_i32(f64::from((c - radius).max(0.))));
                        let [right, bottom] = [cx, cy].map(|c| genos_math::floor_i32(f64::from((c + radius).ceil())));
                        scissor = [x, y, right.min(full[2]) - x, bottom.min(full[3]) - y];
                    }
                }
                (self.fns.cmd_scissor)(self.cmd, 0, 1, scissor.as_ptr());
                (self.fns.cmd_push)(self.cmd, self.layout, 1, 0, 64, projection.as_ptr().cast::<c_void>());
                (self.fns.cmd_push)(self.cmd, self.layout, 16, 64, crate::scope::PORTAL_BYTES, portal.as_ptr().cast::<c_void>());
                if stage == RasterStage::Glass {
                    (self.fns.cmd_bind_pipe)(self.cmd, 0, self.glass_pipeline);
                    self.bind_dynamic_verts();
                    (self.fns.cmd_draw)(self.cmd, self.glass_span.1, 1, self.glass_span.0, 0);
                    continue;
                }
                let mut bound = std::ptr::null_mut();
                for depth in [true, false] {
                    if depth && !depth_first {
                        continue;
                    }
                    let standard = if depth { self.depth_pipeline } else { world_pipe };
                    (self.fns.cmd_bind_pipe)(self.cmd, 0, standard);
                    for draw in &self.draws {
                        if self.is_nanite_skipped(draw.instance) {
                            continue;
                        }
                        let copies = if zoomed { draw.lens_copies } else { draw.copies - draw.lens_only };
                        if draw.count == 0 || copies == 0 || (depth && !draw.shapes) {
                            continue;
                        }
                        let buffer = if draw.shapes { self.shapes[draw.page].buffer } else { self.vertex.buffer };
                        if buffer != bound {
                            let vb = [buffer];
                            let off = [0u64];
                            (self.fns.cmd_bind_vb)(self.cmd, 0, 1, vb.as_ptr(), off.as_ptr());
                            bound = buffer;
                        }
                        let first_copy = draw.first_copy + if zoomed { 0 } else { draw.lens_only };
                        self.draw_span(&DrawSpan { first_copy, copies, ..*draw });
                    }
                }
            }
            if total_passes > 1 {
                (self.fns.cmd_scissor)(self.cmd, 0, 1, full.as_ptr());
            }
        }
    }

    fn raster_overlay(&self) {
        #[repr(C)]
        struct Offset {
            x: i32,
            y: i32,
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
        }
        #[repr(C)]
        struct Rect {
            offset: Offset,
            extent: Extent,
        }
        #[repr(C)]
        struct RpBegin {
            s_type: i32,
            next: *const c_void,
            pass: Handle,
            fb: Handle,
            area: Rect,
            clear_count: u32,
            clears: *const f32,
        }
        self.prepare_kept_depth();
        let pass = if self.store_scene_depth && !self.keep_pass_store.is_null() {
            self.keep_pass_store
        } else {
            self.keep_pass
        };
        let rp = RpBegin {
            s_type: 43,
            next: std::ptr::null(),
            pass,
            fb: self.framebuffer,
            area: Rect {
                offset: Offset { x: 0, y: 0 },
                extent: Extent {
                    w: self.extent_w,
                    h: self.extent_h,
                },
            },
            clear_count: 0,
            clears: std::ptr::null(),
        };
        unsafe {
            (self.fns.cmd_begin_rp)(self.cmd, &rp as *const RpBegin as *const u8, 0);
            self.draw_overlay_quads(self.extent_w, self.extent_h);
            (self.fns.cmd_end_rp)(self.cmd);
        }
    }

    fn bind_raster_set(&self) {
        // SAFETY: the current flight owns the raster descriptor and its command buffer.
        unsafe {
            (self.fns.cmd_bind_set)(
                self.cmd,
                0,
                self.layout,
                0,
                1,
                &self.desc_set,
                0,
                std::ptr::null(),
            );
        }
    }

    fn draw_overlay_quads(&self, width: u32, height: u32) {
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 0, self.overlay_pipeline);
            self.bind_raster_set();
            let viewport = [0.0f32, 0.0, width as f32, height as f32, 0.0, 1.0];
            (self.fns.cmd_viewport)(self.cmd, 0, 1, viewport.as_ptr());
            let scissor = [0i32, 0, width.cast_signed(), height.cast_signed()];
            (self.fns.cmd_scissor)(self.cmd, 0, 1, scissor.as_ptr());
            let vb = [self.vertex.buffer];
            let off = [0u64];
            (self.fns.cmd_bind_vb)(self.cmd, 0, 1, vb.as_ptr(), off.as_ptr());
            let draw = |matrix: &[f32; 16], start, count| {
                (self.fns.cmd_push)(self.cmd, self.layout, 1, 0, 64, matrix.as_ptr().cast());
                (self.fns.cmd_draw)(self.cmd, count, 1, self.vertex_count + start, 0);
            };
            let mut count = self.overlay_count;
            for matrix in self.panel_matrices.iter().rev().flatten() {
                count -= 6;
                draw(matrix, count, 6);
            }
            if count > 0 {
                draw(&pixel_matrix(width as f32, height as f32), 0, count);
            }
        }
    }

    fn resolve_aa(&mut self, slot: usize, layout: [u32; 2]) -> Result<(), String> {
        let image = self.color.image;
        self.copy_image_buffer(
            image,
            6,
            self.aa_src[slot].buffer,
            self.extent_w,
            self.extent_h,
            true,
            0,
        );
        self.buffer_barrier(self.aa_src[slot].buffer, 0x1000, 0x800, 0x1000, 0x20);
        if self.temporal.active {
            self.prepare_temporal(slot)?;
            self.memory_barrier(0x80 | 0x800 | 0x1000, 0x800, 0x40 | 0x1000, 0x20 | 0x40);
        }
        if self.temporal.active && matches!(self.antialias, Antialias::Fsr | Antialias::Dlaa) {
            self.dispatch_native_aa(slot, layout)?;
        } else {
            self.dispatch_aa(slot, layout);
        }
        self.buffer_barrier(self.aa_dst[slot].buffer, 0x800, 0x1000, 0x40, 0x800);
        self.image_barrier(image, 6, 7, 0x1000, 0x1000, 0x800, 0x1000);
        self.copy_image_buffer(
            image,
            7,
            self.aa_dst[slot].buffer,
            self.extent_w,
            self.extent_h,
            false,
            0,
        );
        self.image_barrier(image, 7, 6, 0x1000, 0x1000, 0x1000, 0x800);
        self.color_layout[slot] = 6;
        Ok(())
    }

    fn dispatch_aa(&self, slot: usize, [bits, red_shift]: [u32; 2]) {
        let pipe = if self.temporal.active { self.temporal.pipe } else { self.aa_fxaa };

        let mut pc = self.temporal.push;
        pc[..4].copy_from_slice(&[self.extent_w, self.extent_h, bits, red_shift]);
        if !self.temporal.active {
            pc[4] = self.defocus.to_bits();
        } else {
            // The TAA colour resolve uses only xyz of the up and forward
            // vectors. Keep jitter and clip distances intact for native AA.
            let bounds = if self.lighting.settings.cone.enabled { self.temporal.lamps.changed } else { [0.; 4] };
            for (word, value) in [11, 15, 23, 27].into_iter().zip(bounds) {
                pc[word] = value.to_bits();
            }
        }
        self.run_aa_pipe(slot, pipe, &pc);
    }

    fn run_aa_pipe(&self, slot: usize, pipe: Handle, pc: &[u32; 32]) {
        let set = self.aa_sets[slot];
        let groups_x = self.extent_w.div_ceil(8);
        let groups_y = self.extent_h.div_ceil(8);
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, pipe);
            (self.fns.cmd_bind_set)(self.cmd, 1, self.aa_layout, 0, 1, &set, 0, std::ptr::null());
            (self.fns.cmd_push)(
                self.cmd,
                self.aa_layout,
                0x20,
                0,
                if self.temporal.active { 128 } else { 20 },
                pc.as_ptr() as *const c_void,
            );
            (self.fns.cmd_dispatch)(self.cmd, groups_x, groups_y, 1);
        }
    }

    fn buffer_barrier(
        &self,
        buffer: Handle,
        src_stage: u32,
        dst_stage: u32,
        src_access: u32,
        dst_access: u32,
    ) {
        #[repr(C)]
        struct Barrier {
            s_type: i32,
            next: *const c_void,
            src_access: u32,
            dst_access: u32,
            src_queue: u32,
            dst_queue: u32,
            buffer: Handle,
            offset: u64,
            size: u64,
        }
        let barrier = Barrier {
            s_type: 44,
            next: std::ptr::null(),
            src_access,
            dst_access,
            src_queue: u32::MAX,
            dst_queue: u32::MAX,
            buffer,
            offset: 0,
            size: u64::MAX,
        };
        unsafe {
            (self.fns.cmd_barrier)(
                self.cmd,
                src_stage,
                dst_stage,
                0,
                0,
                std::ptr::null(),
                1,
                &barrier as *const Barrier as *const c_void,
                0,
                std::ptr::null(),
            );
        }
    }

    fn copy_image_buffer(
        &self,
        image: Handle,
        layout: i32,
        buffer: Handle,
        w: u32,
        h: u32,
        to_buffer: bool,
        offset: u64,
    ) {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Layers {
            aspect: u32,
            mip: u32,
            layer: u32,
            count: u32,
        }
        #[repr(C)]
        struct Offset {
            x: i32,
            y: i32,
            z: i32,
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Region {
            offset: u64,
            row: u32,
            height: u32,
            layers: Layers,
            image_offset: Offset,
            extent: Extent,
        }
        let region = Region {
            offset,
            row: 0,
            height: 0,
            layers: Layers {
                aspect: 1,
                mip: 0,
                layer: 0,
                count: 1,
            },
            image_offset: Offset { x: 0, y: 0, z: 0 },
            extent: Extent { w, h, d: 1 },
        };
        unsafe {
            if to_buffer {
                (self.fns.cmd_copy_to_buffer)(
                    self.cmd,
                    image,
                    layout,
                    buffer,
                    1,
                    &region as *const Region as *const u8,
                );
            } else {
                (self.fns.cmd_copy_to_image)(
                    self.cmd,
                    buffer,
                    image,
                    layout,
                    1,
                    &region as *const Region as *const u8,
                );
            }
        }
    }
}

impl Gpu {
    /// This frame's scope portal words (zero: no cut).
    pub(crate) fn scope_portal_words(&self) -> [u32; crate::scope::PORTAL_WORDS] {
        self.scope_portal
    }

    /// The display pass's push: the lighting's 12 words, then the scope lens
    /// (`scope_lens.glsl`). The lighting layout's range is `DISPLAY_PUSH_BYTES`.
    pub(crate) fn push_display_words(&self, pc: [u32; 12]) {
        let mut words = [0u32; 12 + crate::scope::LENS_WORDS];
        words[..12].copy_from_slice(&pc);
        words[12..].copy_from_slice(&self.scope_lens);
        unsafe {
            (self.fns.cmd_push)(self.cmd, self.lighting.layout, 0x20, 0, crate::scope::DISPLAY_PUSH_BYTES, words.as_ptr().cast::<c_void>());
        }
    }
}
