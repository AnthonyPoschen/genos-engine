// Mirror and portal views, composited into the lit frame, then water.
// Included from `gpu.rs`.
//
// A mirror camera is `mirror_view_proj` (Rust oblique clip). A portal camera
// is `reflections_portal.vert`, which calls `reflection_portal_point`. Water
// samples the copied scene depth. The ray counter is `reflection_ray_cap`.

use genos_math::Vec3;

use crate::reflections::{self, mirror_view_proj, GRADE_BYTES};
use crate::water_mesh::{WaterDraw, OCEAN_BLOCKS};
use crate::world::{Reflector, ReflectorKind, ShadePlane};

/// Reflectors and shade planes share [`crate::reflections::REFLECTOR_CAP`].
const PLANES: usize = crate::reflections::REFLECTOR_CAP;
const WATER_BYTES: u64 =
    15 * 16 + (PLANES as u64) * 80 + (crate::water_mesh::WAKE_CAP as u64) * 32
    + (OCEAN_BLOCKS as u64) * 16;
const LINK_BYTES: u64 = 13 * 16;
const GGX_BYTES: u64 = 6 * std::mem::size_of::<GpuVertex>() as u64;

struct ReflectionGpu {
    meshes: Vec<crate::mesh_mirror::MeshMirror>,
    relative_z: f32,
    mesh_pipe: Handle,
    mesh_composite: Handle,
    planes: [Reflector; PLANES],
    plane_count: u32,
    shade: [ShadePlane; PLANES],
    shade_count: u32,
    sky: [f32; 3],
    swatch: bool,
    preset: u32,
    rays: u32,
    eye: [f32; 3],
    forward: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    aspect: f32,
    enabled: bool,
    water_on: bool,
    water_steps: f32,
    caustics: f32,
    water: WaterDraw,
    view_cap: u32,
    quad_first: u32,
    ran: bool,
    views_drawn: u32,
    gpu_ns: u64,
    vram_bytes: u64,
    query_slot: u32,
    depth_copied: bool,
    images_live: bool,
    color: Image,
    depth: Image,
    depth_copy: Image,
    fb: Handle,
    clear_pass: Handle,
    grade: Buffer,
    water_buf: Buffer,
    link_buf: Buffer,
    ggx_buf: Buffer,
    query_pool: Handle,
    desc_layout: Handle,
    pipe_layout: Handle,
    pool: Handle,
    set: Handle,
    pipe: Handle,
    albedo_pipe: Handle,
    portal_pipe: Handle,
    portal_layout: Handle,
    portal_set_layout: Handle,
    portal_pool: Handle,
    /// One set per frame in flight. `upload_portal_link` rewrites binding 1 to
    /// that flight's instance buffer; the other flight may still be drawing.
    portal_sets: [Handle; 2],
    composite_pipe: Handle,
    composite_layout: Handle,
    composite_set_layout: Handle,
    composite_pool: Handle,
    composite_set: Handle,
    water_pipe: Handle,
    surface_pipe: Handle,
    water_layout: Handle,
    water_set_layout: Handle,
    water_pool: Handle,
    water_set: Handle,
    ggx_pipe: Handle,
    ggx_layout: Handle,
    sampler: Handle,
    target_w: u32,
    target_h: u32,
}

impl ReflectionGpu {
    fn idle() -> Self {
        Self {
            meshes: Vec::new(),
            relative_z: 0.0,
            mesh_pipe: std::ptr::null_mut(),
            mesh_composite: std::ptr::null_mut(),
            planes: [Reflector::default(); PLANES],
            plane_count: 0,
            shade: [blank_shade(); PLANES],
            shade_count: 0,
            sky: [0.45, 0.58, 0.72],
            swatch: false,
            preset: 3,
            rays: 0,
            eye: [0.0; 3],
            forward: [0.0, 0.0, -1.0],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            aspect: 1.0,
            enabled: false,
            water_on: false,
            water_steps: 0.0,
            caustics: 0.0,
            water: WaterDraw::default(),
            view_cap: 0,
            quad_first: 0,
            ran: false,
            views_drawn: 0,
            gpu_ns: 0,
            vram_bytes: 0,
            query_slot: 0,
            depth_copied: false,
            images_live: false,
            color: Image::empty(),
            depth: Image::empty(),
            depth_copy: Image::empty(),
            fb: std::ptr::null_mut(),
            clear_pass: std::ptr::null_mut(),
            grade: Buffer::empty(),
            water_buf: Buffer::empty(),
            link_buf: Buffer::empty(),
            ggx_buf: Buffer::empty(),
            query_pool: std::ptr::null_mut(),
            desc_layout: std::ptr::null_mut(),
            pipe_layout: std::ptr::null_mut(),
            pool: std::ptr::null_mut(),
            set: std::ptr::null_mut(),
            pipe: std::ptr::null_mut(),
            albedo_pipe: std::ptr::null_mut(),
            portal_pipe: std::ptr::null_mut(),
            portal_layout: std::ptr::null_mut(),
            portal_set_layout: std::ptr::null_mut(),
            portal_pool: std::ptr::null_mut(),
            portal_sets: [std::ptr::null_mut(); 2],
            composite_pipe: std::ptr::null_mut(),
            composite_layout: std::ptr::null_mut(),
            composite_set_layout: std::ptr::null_mut(),
            composite_pool: std::ptr::null_mut(),
            composite_set: std::ptr::null_mut(),
            water_pipe: std::ptr::null_mut(),
            surface_pipe: std::ptr::null_mut(),
            water_layout: std::ptr::null_mut(),
            water_set_layout: std::ptr::null_mut(),
            water_pool: std::ptr::null_mut(),
            water_set: std::ptr::null_mut(),
            ggx_pipe: std::ptr::null_mut(),
            ggx_layout: std::ptr::null_mut(),
            sampler: std::ptr::null_mut(),
            target_w: 0,
            target_h: 0,
        }
    }
}

fn blank_shade() -> ShadePlane {
    ShadePlane {
        origin: [0.0; 3],
        normal: [0.0, 1.0, 0.0],
        tangent: [1.0, 0.0, 0.0],
        bitangent: [0.0, 0.0, 1.0],
        half_u: 1.0,
        half_v: 1.0,
        color: [1.0, 1.0, 1.0],
    }
}

fn preset_index(views: u32, rays: u32) -> u32 {
    match (views, rays) {
        (0, 0) => 0,
        (1, 0) => 1,
        (_, count) if count <= 32_000 => 2,
        _ => 3,
    }
}

impl Gpu {
    fn note_reflections(
        &mut self,
        world: &crate::world::World,
        camera: &genos_scene::Camera,
        aspect: f32,
        quad_first: u32,
        surface: WaterDraw,
    ) {
        let mut settings = world.scene.reflections;
        // The mirror views are built for a perspective eye. A parallel view
        // draws no reflections.
        if camera.parallel_half > 0.0 {
            settings.enabled = false;
        }
        let mut planes = [Reflector::default(); PLANES];
        let mut count = 0u32;
        for reflector in world.reflectors.iter().take(PLANES) {
            let index = usize::try_from(count).unwrap_or(0);
            planes[index] = *reflector;
            count += 1;
        }
        let mut shade = [blank_shade(); PLANES];
        let mut shade_count = 0u32;
        for plane in world.shade_planes.iter().take(PLANES) {
            let index = usize::try_from(shade_count).unwrap_or(0);
            shade[index] = *plane;
            shade_count += 1;
        }
        let mirrors = world
            .reflectors
            .iter()
            .filter(|item| item.kind == ReflectorKind::Mirror)
            .count();
        let portals = world
            .reflectors
            .iter()
            .filter(|item| item.kind == ReflectorKind::Portal)
            .count();
        let water = if settings.water {
            world
                .reflectors
                .iter()
                .filter(|item| item.kind == ReflectorKind::Water)
                .count()
        } else {
            0
        };
        let active = surface.active() || settings.enabled
            && reflections::reflection_frame_active(
                u32::try_from(mirrors + self.reflection.meshes.len()).unwrap_or(0),
                u32::try_from(portals).unwrap_or(0),
                u32::try_from(water).unwrap_or(0),
            );
        let (right, up, forward) = camera.basis();
        let forward = [forward.x, forward.y, forward.z];
        let right = [right.x, right.y, right.z];
        let up = [up.x, up.y, up.z];
        self.reflection.planes = planes;
        self.reflection.plane_count = count;
        self.reflection.shade = shade;
        self.reflection.shade_count = shade_count;
        self.reflection.relative_z = if self.reflection.relative_z == 0.0 {
            genos_scene::CAMERA_NEAR
        } else {
            self.reflection.relative_z
        };
        self.reflection.sky = world.reflection_sky;
        self.reflection.swatch = world.reflection_swatch;
        self.reflection.preset = preset_index(settings.mirror_views, settings.rays);
        self.reflection.water_steps = if settings.water_reflections
            && crate::gate::guard(crate::gate::WATER_REFLECTIONS)
        {
            match self.reflection.preset {
                0 => 0.0,
                1 => 16.0,
                2 => 32.0,
                _ => 48.0,
            }
        } else {
            0.0
        };
        self.reflection.caustics = f32::from(u8::from(
            self.reflection.preset >= 2
                && settings.caustics != genos_scene::Caustics::Off
                && crate::gate::guard(crate::gate::WATER_CAUSTICS),
        ));
        self.reflection.rays = settings.rays;
        self.reflection.eye = [camera.position.x, camera.position.y, camera.position.z];
        self.reflection.forward = forward;
        self.reflection.right = right;
        self.reflection.up = up;
        self.reflection.aspect = aspect;
        self.reflection.enabled = active;
        self.reflection.water_on = water > 0 || surface.active();
        self.reflection.water = surface;
        // The budget is the reflection settings, not the lighting preset.
        self.reflection.view_cap = settings.mirror_views;
        self.reflection.quad_first = quad_first;
        self.reflection.ran = false;
        self.reflection.views_drawn = 0;
        self.reflection.gpu_ns = 0;
    }

    fn reflections_after_lighting(&mut self, matrix: &[f32; 16]) -> Result<(), String> {
        if !self.reflection.enabled {
            return Ok(());
        }
        self.ensure_reflection_targets()?;
        self.reflection.query_slot = u32::try_from(self.flight).unwrap_or(0) * 2;
        self.stamp_reflection(0, 1);
        self.copy_scene_depth();
        self.upload_water_buffer()?;
        // Even at a zero view cap the composite binds both sampled images.
        // Transition them before the first draw after creation or resize.
        self.prepare_reflection_target();
        let mut drawn = 0u32;
        let count = self.reflection.plane_count;
        for index in 0..count {
            let slot = usize::try_from(index).unwrap_or(0);
            let plane = self.reflection.planes[slot];
            if plane.kind == ReflectorKind::Water {
                continue;
            }
            // View cap. A later mirror keeps its albedo.
            let sample = if drawn < self.reflection.view_cap {
                self.raster_reflection_view(plane, None)?;
                drawn += 1;
                1.0
            } else {
                0.0
            };
            self.composite_reflector(matrix, plane.scissor, sample,
                self.reflection.quad_first + index * 6, 6, self.reflection.composite_pipe);
        }
        if self.reflection.water_on {
            if self.reflection.water.active() {
                self.copy_water_background();
                // HDR compose writes before the fragment shader samples it.
                self.memory_barrier(0x800, 0x80, 0x40, 0x20);
            }
            self.draw_water_surfaces(matrix);
        }
        let mut relative = *matrix;
        relative[12..].copy_from_slice(&[0.0, 0.0, self.reflection.relative_z, 0.0]);
        // The opaque face and the composite transform vertices in different
        // orders. Keep the latter four depth ULPs in front (larger Z in reversed-Z).
        for col in relative.chunks_exact_mut(4) {
            col[2] += 4.0 * f32::EPSILON * col[3];
        }
        for index in 0..self.reflection.meshes.len() {
            let mesh = &self.reflection.meshes[index];
            let (plane, view, first, count) = (mesh.plane, mesh.view, mesh.first, mesh.count);
            self.raster_reflection_view(plane, Some(view))?;
            self.composite_reflector(&relative, plane.scissor, 1.0, first, count, self.reflection.mesh_composite);
            drawn += 1;
        }
        self.reflection.views_drawn = drawn;
        if self.reflection.swatch {
            self.draw_ggx_swatch()?;
        }
        self.dispatch_reflection_rays()?;
        self.stamp_reflection(1, 0x2000);
        self.reflection.ran = true;
        Ok(())
    }

    fn raster_reflection_view(&mut self, plane: Reflector, mesh: Option<[f32; 16]>) -> Result<(), String> {
        let eye = Vec3::new(
            self.reflection.eye[0],
            self.reflection.eye[1],
            self.reflection.eye[2],
        );
        let forward = Vec3::new(
            self.reflection.forward[0],
            self.reflection.forward[1],
            self.reflection.forward[2],
        );
        let origin = Vec3::new(plane.origin[0], plane.origin[1], plane.origin[2]);
        let normal = Vec3::new(plane.normal[0], plane.normal[1], plane.normal[2]);
        let portal = plane.kind == ReflectorKind::Portal;
        if portal {
            self.upload_portal_link(&plane)?;
        }
        let view = if let Some(matrix) = mesh {
            matrix
        } else if portal {
            [0.0; 16]
        } else {
            mirror_view_proj(eye, forward, self.reflection.aspect, origin, normal)
        };
        self.begin_target_pass(self.reflection.clear_pass, self.reflection.fb, true);
        unsafe {
            let pipe = if mesh.is_some() {
                self.reflection.mesh_pipe
            } else if portal {
                self.reflection.portal_pipe
            } else {
                self.reflection.albedo_pipe
            };
            (self.fns.cmd_bind_pipe)(self.cmd, 0, pipe);
            if portal {
                (self.fns.cmd_bind_set)(
                    self.cmd,
                    0,
                    self.reflection.portal_layout,
                    0,
                    1,
                    &self.reflection.portal_sets[self.flight],
                    0,
                    std::ptr::null(),
                );
            } else {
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
                (self.fns.cmd_push)(
                    self.cmd,
                    self.layout,
                    1,
                    0,
                    64,
                    view.as_ptr() as *const c_void,
                );
                // A mirror view cuts no scope portal.
                let portal = [0u32; crate::scope::PORTAL_WORDS];
                (self.fns.cmd_push)(
                    self.cmd,
                    self.layout,
                    16,
                    64,
                    crate::scope::PORTAL_BYTES,
                    portal.as_ptr() as *const c_void,
                );
            }
            self.set_viewport(self.extent_w, self.extent_h);
            if mesh.is_some() {
                let [x, y, width, height] = plane.scissor;
                self.set_scissor(x, y, width, height);
            } else {
                self.set_scissor(0, 0, self.extent_w, self.extent_h);
            }
            self.draw_scene_spans(portal);
            (self.fns.cmd_end_rp)(self.cmd);
        }
        self.barrier_reflection_sample();
        Ok(())
    }

    fn composite_reflector(&self, matrix: &[f32; 16], scissor: [u32; 4], sample: f32,
        first: u32, count: u32, pipe: Handle) {
        self.begin_target_pass(self.keep_pass_store, self.framebuffer, false);
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 0, pipe);
            (self.fns.cmd_bind_set)(
                self.cmd,
                0,
                self.reflection.composite_layout,
                0,
                1,
                &self.reflection.composite_set,
                0,
                std::ptr::null(),
            );
            self.set_viewport(self.extent_w, self.extent_h);
            if scissor[2] == 0 || scissor[3] == 0 {
                self.set_scissor(0, 0, self.extent_w, self.extent_h);
            } else {
                self.set_scissor(scissor[0], scissor[1], scissor[2], scissor[3]);
            }
            (self.fns.cmd_push)(
                self.cmd,
                self.reflection.composite_layout,
                0x11,
                0,
                64,
                matrix.as_ptr() as *const c_void,
            );
            let params = [self.extent_w as f32, self.extent_h as f32, sample, 0.0];
            (self.fns.cmd_push)(
                self.cmd,
                self.reflection.composite_layout,
                0x11,
                64,
                16,
                params.as_ptr() as *const c_void,
            );
            self.bind_dynamic_verts();
            (self.fns.cmd_draw)(self.cmd, count, 1, first, 0);
            (self.fns.cmd_end_rp)(self.cmd);
        }
    }

    fn copy_water_background(&self) {
        use pass_sync::{FRAGMENT_SHADER, SHADER_READ, TRANSFER, TRANSFER_WRITE};
        let target = self.reflection.color.image;
        self.barrier_aspect(target, 1, 5, 7, FRAGMENT_SHADER, TRANSFER, SHADER_READ, TRANSFER_WRITE);
        self.copy_color_to(target);
        self.barrier_aspect(target, 1, 7, 5, TRANSFER, FRAGMENT_SHADER, TRANSFER_WRITE, SHADER_READ);
    }

    fn draw_water_surfaces(&self, matrix: &[f32; 16]) {
        let r = &self.reflection;
        // The second instance range uses the lens projection and the same depth.
        let views = if self.scope_mask.is_some() { 2 } else { 1 };
        self.begin_target_pass(self.keep_pass_store, self.framebuffer, false);
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 0, r.water_pipe);
            (self.fns.cmd_bind_set)(
                self.cmd, 0, r.water_layout, 0, 1, &r.water_set, 0, std::ptr::null(),
            );
            self.set_viewport(self.extent_w, self.extent_h);
            let project = |view: &[f32; 16]| {
                (self.fns.cmd_push)(
                    self.cmd, r.water_layout, 1, 0, 64, view.as_ptr() as *const c_void,
                );
            };
            self.bind_dynamic_verts();
            project(matrix);
            for index in 0..r.plane_count {
                let plane = r.planes[usize::try_from(index).unwrap_or(0)];
                if plane.kind != ReflectorKind::Water {
                    continue;
                }
                let [x, y, width, height] = plane.scissor;
                if views == 2 || width == 0 || height == 0 {
                    self.set_scissor(0, 0, self.extent_w, self.extent_h);
                } else {
                    self.set_scissor(x, y, width, height);
                }
                (self.fns.cmd_draw)(self.cmd, 6, views, r.quad_first + index * 6, 0);
            }
            self.set_scissor(0, 0, self.extent_w, self.extent_h);
            if r.water.overlay() {
                project(&crate::world::identity_pose());
                (self.fns.cmd_draw)(self.cmd, 3, 1, r.water.first - 3, 0);
            }
            if r.water.count > 0 {
                let mut relative = *matrix;
                relative[12..].copy_from_slice(&[0.0, 0.0, r.water.relative_z, 0.0]);
                project(&relative);
                (self.fns.cmd_bind_pipe)(self.cmd, 0, r.surface_pipe);
                let cells = r.water.ocean.as_ref().map_or(1, |grid| grid.cells);
                (self.fns.cmd_draw)(self.cmd, r.water.count, cells * views, r.water.first, 0);
            }
            (self.fns.cmd_end_rp)(self.cmd);
        }
    }

    fn draw_ggx_swatch(&mut self) -> Result<(), String> {
        self.upload_ggx_quad()?;
        self.begin_target_pass(self.keep_pass_store, self.framebuffer, false);
        let identity = crate::world::identity_pose();
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 0, self.reflection.ggx_pipe);
            self.set_viewport(self.extent_w, self.extent_h);
            self.set_scissor(0, 0, 8, 8);
            (self.fns.cmd_push)(
                self.cmd,
                self.reflection.ggx_layout,
                1,
                0,
                64,
                identity.as_ptr() as *const c_void,
            );
            let vb = [self.reflection.ggx_buf.buffer];
            let off = [0u64];
            (self.fns.cmd_bind_vb)(self.cmd, 0, 1, vb.as_ptr(), off.as_ptr());
            (self.fns.cmd_draw)(self.cmd, 6, 1, 0, 0);
            (self.fns.cmd_end_rp)(self.cmd);
        }
        Ok(())
    }

    fn dispatch_reflection_rays(&mut self) -> Result<(), String> {
        unsafe {
            (self.fns.cmd_fill_buffer)(
                self.cmd,
                self.reflection.grade.buffer,
                0,
                GRADE_BYTES as u64,
                0,
            );
        }
        self.buffer_barrier(self.reflection.grade.buffer, 0x1000, 0x800, 0x1000, 0x40);
        // One group still runs when the cap is 0, so the shader's cap is the count.
        let launch = self.reflection.rays.max(64);
        let groups = launch.div_ceil(64);
        let pc = [self.reflection.preset, 0u32, 0, 0];
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, self.reflection.pipe);
            (self.fns.cmd_bind_set)(
                self.cmd,
                1,
                self.reflection.pipe_layout,
                0,
                1,
                &self.reflection.set,
                0,
                std::ptr::null(),
            );
            (self.fns.cmd_push)(
                self.cmd,
                self.reflection.pipe_layout,
                0x20,
                0,
                16,
                pc.as_ptr() as *const c_void,
            );
            (self.fns.cmd_dispatch)(self.cmd, groups, 1, 1);
        }
        self.buffer_barrier(self.reflection.grade.buffer, 0x800, 0x4000, 0x40, 0x2000);
        Ok(())
    }

    fn upload_water_buffer(&mut self) -> Result<(), String> {
        let mut bytes = vec![0u8; usize::try_from(WATER_BYTES).unwrap_or(0)];
        let mut at = 0usize;
        let push = |bytes: &mut [u8], at: &mut usize, value: f32| {
            let next = *at + 4;
            if next <= bytes.len() {
                bytes[*at..next].copy_from_slice(&value.to_le_bytes());
            }
            *at = next;
        };
        let push4 = |bytes: &mut [u8], at: &mut usize, value: [f32; 4]| {
            for channel in value {
                push(bytes, at, channel);
            }
        };
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.eye[0],
                self.reflection.eye[1],
                self.reflection.eye[2],
                self.reflection.water.view_tan,
            ],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.forward[0],
                self.reflection.forward[1],
                self.reflection.forward[2],
                self.reflection.water_steps,
            ],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.right[0],
                self.reflection.right[1],
                self.reflection.right[2],
                self.reflection.caustics,
            ],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.up[0],
                self.reflection.up[1],
                self.reflection.up[2],
                self.reflection.aspect,
            ],
        );
        let tan_half = (30.0_f32.to_radians()).tan();
        push4(
            &mut bytes,
            &mut at,
            [0.55, tan_half, self.extent_w as f32, self.extent_h as f32],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.sky[0],
                self.reflection.sky[1],
                self.reflection.sky[2],
                self.reflection.shade_count as f32,
            ],
        );
        let surface = &self.reflection.water;
        push4(
            &mut bytes,
            &mut at,
            [surface.seconds, surface.far, surface.relative_z, surface.immersion],
        );
        for index in 0..PLANES {
            let plane = self.reflection.shade[index];
            push4(
                &mut bytes,
                &mut at,
                [
                    plane.origin[0],
                    plane.origin[1],
                    plane.origin[2],
                    plane.half_u,
                ],
            );
            push4(
                &mut bytes,
                &mut at,
                [
                    plane.normal[0],
                    plane.normal[1],
                    plane.normal[2],
                    plane.half_v,
                ],
            );
            push4(
                &mut bytes,
                &mut at,
                [plane.color[0], plane.color[1], plane.color[2], 0.0],
            );
            push4(
                &mut bytes,
                &mut at,
                [plane.tangent[0], plane.tangent[1], plane.tangent[2], 0.0],
            );
            push4(
                &mut bytes,
                &mut at,
                [
                    plane.bitangent[0],
                    plane.bitangent[1],
                    plane.bitangent[2],
                    0.0,
                ],
            );
        }
        for wake in surface.wakes {
            push4(&mut bytes, &mut at, wake.origin);
            push4(&mut bytes, &mut at, wake.motion);
        }
        push4(&mut bytes, &mut at, surface.light.sun);
        push4(&mut bytes, &mut at, surface.light.sunlight);
        push4(&mut bytes, &mut at, surface.light.ambient);
        push4(&mut bytes, &mut at, surface.light.clouds);
        push4(&mut bytes, &mut at, surface.lens);
        for value in self.scope_mask.map_or([0.; 8], crate::scope::ScopeMask::lighting_words) {
            push(&mut bytes, &mut at, value);
        }
        // Water draws after opaque display formation. Read the radiance
        // saved by compose so the eye path sees the same exposure.
        let linear = self.lighting_active()
            && !self.lighting.hdr.legacy_bytes
            && !self.lighting.agx_pipe.is_null()
            && !self.lighting.compose_hdr_pipe.is_null();
        let gain = (self.scope_lens[7] >> 13) & 7;
        let agx = !self.lighting.hdr.legacy_bytes
            && matches!(self.lighting.hdr.display, genos_scene::DisplayTransform::Agx);
        let scale = self.lighting.exposure_scale;
        push4(
            &mut bytes,
            &mut at,
            [
                if scale > 0. { scale } else { 1. },
                f32::from(u8::from(agx)),
                f32::from(u8::from(linear)),
                gain as f32,
            ],
        );
        debug_assert_eq!(at + OCEAN_BLOCKS * 16, bytes.len());
        if let Some(grid) = &surface.ocean {
            for &block in grid.blocks.as_ref() {
                push4(&mut bytes, &mut at, block);
            }
        } else {
            // A zero grid header selects the CPU mesh.
            at += 16;
            push4(&mut bytes, &mut at, [0., 0., surface.ocean_shade, 0.]);
        }
        let dst = self.reflection.water_buf.buffer;
        // Multiple flights share this buffer. Order both consuming stages around the copy.
        self.buffer_barrier(dst, 0x88, 0x1000, 0x20, 0x1000);
        self.update_buffer(dst, &bytes[..at])?;
        self.buffer_barrier(dst, 0x1000, 0x88, 0x1000, 0x20);
        Ok(())
    }

    fn upload_portal_link(&mut self, plane: &Reflector) -> Result<(), String> {
        let mut bytes = vec![0u8; usize::try_from(LINK_BYTES).unwrap_or(0)];
        let mut at = 0usize;
        let push4 = |bytes: &mut [u8], at: &mut usize, value: [f32; 4]| {
            for channel in value {
                let next = *at + 4;
                if next <= bytes.len() {
                    bytes[*at..next].copy_from_slice(&channel.to_le_bytes());
                }
                *at = next;
            }
        };
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.eye[0],
                self.reflection.eye[1],
                self.reflection.eye[2],
                0.0,
            ],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.forward[0],
                self.reflection.forward[1],
                self.reflection.forward[2],
                0.0,
            ],
        );
        push4(
            &mut bytes,
            &mut at,
            [plane.origin[0], plane.origin[1], plane.origin[2], 0.0],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                plane.normal[0],
                plane.normal[1],
                plane.normal[2],
                self.reflection.aspect,
            ],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                plane.portal_to[0],
                plane.portal_to[1],
                plane.portal_to[2],
                0.0,
            ],
        );
        for basis in [plane.from_basis, plane.to_basis] {
            for column in 0..3 {
                let o = column * 3;
                push4(
                    &mut bytes,
                    &mut at,
                    [basis[o], basis[o + 1], basis[o + 2], 0.0],
                );
            }
        }
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.right[0],
                self.reflection.right[1],
                self.reflection.right[2],
                0.0,
            ],
        );
        push4(
            &mut bytes,
            &mut at,
            [
                self.reflection.up[0],
                self.reflection.up[1],
                self.reflection.up[2],
                0.0,
            ],
        );
        let dst = self.reflection.link_buf.buffer;
        self.update_buffer(dst, &bytes)?;
        self.buffer_barrier(self.reflection.link_buf.buffer, 0x1000, 0x8, 0x1000, 0x20);
        self.write_storage(
            self.reflection.portal_sets[self.flight],
            1,
            &self.instance_bufs[self.flight],
        );
        Ok(())
    }

    fn upload_ggx_quad(&mut self) -> Result<(), String> {
        let width = self.extent_w.max(1) as f32;
        let height = self.extent_h.max(1) as f32;
        let x1 = -1.0 + 16.0 / width;
        let y1 = -1.0 + 16.0 / height;
        let vert = |x: f32, y: f32| GpuVertex {
            pos: [x, y, 0.0],
            albedo: [1.0, 1.0, 1.0],
            normal: [0.0, 0.0, 1.0],
            shade: 1.0,
            uv: [0.0, 0.0],
            joints: [0; 4],
            weights: [0; 4],
        };
        let verts = [
            vert(-1.0, -1.0),
            vert(x1, -1.0),
            vert(x1, y1),
            vert(-1.0, -1.0),
            vert(x1, y1),
            vert(-1.0, y1),
        ];
        let bytes = unsafe {
            std::slice::from_raw_parts(verts.as_ptr() as *const u8, std::mem::size_of_val(&verts))
        };
        let dst = self.reflection.ggx_buf.buffer;
        self.update_buffer(dst, bytes)?;
        self.buffer_barrier(self.reflection.ggx_buf.buffer, 0x1000, 0x4, 0x1000, 0x4);
        Ok(())
    }

    fn update_buffer(&mut self, buffer: Handle, bytes: &[u8]) -> Result<(), String> {
        let cmd = self.cmd;
        self.write_device(cmd, buffer, 0, bytes)
    }

    fn copy_scene_depth(&mut self) {
        if self.reflection.depth_copy.image.is_null() {
            return;
        }
        self.barrier_aspect(self.depth.image, 2, 3, 6, 0x200, 0x1000, 0x400, 0x800);
        let old = if self.reflection.depth_copied { 5 } else { 0 };
        self.barrier_aspect(
            self.reflection.depth_copy.image,
            2,
            old,
            7,
            1,
            0x1000,
            0,
            0x1000,
        );
        self.copy_depth(self.depth.image, 6, self.reflection.depth_copy.image, 7);
        self.barrier_aspect(
            self.reflection.depth_copy.image,
            2,
            7,
            5,
            0x1000,
            0x80,
            0x1000,
            0x20,
        );
        self.barrier_aspect(
            self.depth.image,
            2,
            6,
            3,
            0x1000,
            0x100,
            0x800,
            0x200 | 0x400,
        );
        self.reflection.depth_copied = true;
    }

    fn copy_depth(&self, src: Handle, src_layout: i32, dst: Handle, dst_layout: i32) {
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
            src_layers: Layers,
            src_offset: Offset,
            dst_layers: Layers,
            dst_offset: Offset,
            extent: Extent,
        }
        let layers = Layers {
            aspect: 2,
            mip: 0,
            layer: 0,
            count: 1,
        };
        let region = Region {
            src_layers: layers,
            src_offset: Offset { x: 0, y: 0, z: 0 },
            dst_layers: layers,
            dst_offset: Offset { x: 0, y: 0, z: 0 },
            extent: Extent {
                w: self.extent_w,
                h: self.extent_h,
                d: 1,
            },
        };
        unsafe {
            (self.fns.cmd_copy_image)(
                self.cmd,
                src,
                src_layout,
                dst,
                dst_layout,
                1,
                &region as *const Region as *const u8,
            );
        }
    }

    fn prepare_reflection_target(&mut self) {
        if self.reflection.images_live {
            return;
        }
        self.barrier_aspect(self.reflection.color.image, 1, 0, 5, 1, 0x80, 0, 0x20);
        self.barrier_aspect(self.reflection.depth.image, 2, 0, 5, 1, 0x80, 0, 0x20);
        self.reflection.images_live = true;
    }

    fn barrier_reflection_sample(&self) {
        self.barrier_aspect(
            self.reflection.color.image,
            1,
            6,
            5,
            0x1000,
            0x80,
            0x800,
            0x20,
        );
        self.barrier_aspect(
            self.reflection.depth.image,
            2,
            3,
            5,
            0x200,
            0x80,
            0x400,
            0x20,
        );
    }

    fn barrier_aspect(
        &self,
        image: Handle,
        aspect: u32,
        old: u32,
        new: u32,
        src_stage: u32,
        dst_stage: u32,
        src_access: u32,
        dst_access: u32,
    ) {
        #[repr(C)]
        struct Range {
            aspect: u32,
            mip: u32,
            levels: u32,
            layer: u32,
            layers: u32,
        }
        #[repr(C)]
        struct Barrier {
            s_type: i32,
            next: *const c_void,
            src_access: u32,
            dst_access: u32,
            old: u32,
            new: u32,
            src_queue: u32,
            dst_queue: u32,
            image: Handle,
            range: Range,
        }
        let barrier = Barrier {
            s_type: 45,
            next: std::ptr::null(),
            src_access,
            dst_access,
            old,
            new,
            src_queue: u32::MAX,
            dst_queue: u32::MAX,
            image,
            range: Range {
                aspect,
                mip: 0,
                levels: 1,
                layer: 0,
                layers: 1,
            },
        };
        unsafe {
            (self.fns.cmd_barrier)(
                self.cmd,
                src_stage,
                dst_stage,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &barrier as *const Barrier as *const u8,
            );
        }
    }

    fn begin_target_pass(&self, pass: Handle, fb: Handle, clear: bool) {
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
        let [r, g, b] = self.background;
        let mut clears = [[r, g, b, 1.0], [0.0, 0.0, 0.0, 0.0]];
        let rp = RpBegin {
            s_type: 43,
            next: std::ptr::null(),
            pass,
            fb,
            area: Rect {
                offset: Offset { x: 0, y: 0 },
                extent: Extent {
                    w: self.extent_w,
                    h: self.extent_h,
                },
            },
            clear_count: if clear { 2 } else { 0 },
            clears: if clear {
                clears.as_mut_ptr() as *const f32
            } else {
                std::ptr::null()
            },
        };
        unsafe {
            (self.fns.cmd_begin_rp)(self.cmd, &rp as *const RpBegin as *const u8, 0);
        }
    }

    fn set_viewport(&self, width: u32, height: u32) {
        let viewport = [0.0f32, 0.0, width as f32, height as f32, 0.0, 1.0];
        unsafe {
            (self.fns.cmd_viewport)(self.cmd, 0, 1, viewport.as_ptr());
        }
    }

    fn set_scissor(&self, x: u32, y: u32, w: u32, h: u32) {
        let scissor = [
            i32::try_from(x).unwrap_or(i32::MAX),
            i32::try_from(y).unwrap_or(i32::MAX),
            i32::try_from(w).unwrap_or(i32::MAX),
            i32::try_from(h).unwrap_or(i32::MAX),
        ];
        unsafe {
            (self.fns.cmd_scissor)(self.cmd, 0, 1, scissor.as_ptr());
        }
    }

    fn bind_dynamic_verts(&self) {
        let vb = [self.vertex.buffer];
        let off = [0u64];
        unsafe {
            (self.fns.cmd_bind_vb)(self.cmd, 0, 1, vb.as_ptr(), off.as_ptr());
        }
    }

    fn draw_scene_spans(&self, portal: bool) {
        let mut bound = std::ptr::null_mut();
        unsafe {
            for draw in &self.draws {
                // Portals have no placement buffer. Never draw the unit mesh at the origin.
                if draw.count == 0 || (portal && draw.plants) {
                    continue;
                }
                let buffer = if draw.shapes {
                    self.shapes[draw.page].buffer
                } else {
                    self.vertex.buffer
                };
                if buffer != bound {
                    let vb = [buffer];
                    let off = [0u64];
                    (self.fns.cmd_bind_vb)(self.cmd, 0, 1, vb.as_ptr(), off.as_ptr());
                    bound = buffer;
                }
                if portal {
                    // The portal shader reads the original, unshifted instance index.
                    self.draw_geometry(draw, 1, draw.instance);
                } else {
                    self.draw_span(draw);
                }
            }
        }
    }

    fn stamp_reflection(&self, index: u32, stage: u32) {
        if self.reflection.query_pool.is_null() || self.timestamp_period <= 0.0 {
            return;
        }
        let query = self.reflection.query_slot + index;
        if index == 0 {
            unsafe {
                (self.fns.cmd_reset_query)(self.cmd, self.reflection.query_pool, query, 2);
            }
        }
        unsafe {
            (self.fns.cmd_write_timestamp)(self.cmd, stage, self.reflection.query_pool, query);
        }
    }

    fn bind_water_radiance(&self) {
        let set = self.reflection.water_set;
        if !set.is_null() {
            // A renderer without HDR still needs a valid descriptor.
            let scene = &self.lighting.scene_lin;
            let buffer = if scene.buffer.is_null() { &self.reflection.water_buf } else { scene };
            self.write_storage(set, 4, buffer);
        }
    }

    fn ensure_reflection_targets(&mut self) -> Result<(), String> {
        if self.reflection.pipe.is_null() {
            self.make_reflection_pipes()?;
        }
        if self.reflection.water.count > 0 && self.reflection.surface_pipe.is_null() {
            self.reflection.surface_pipe = self.make_reflect_raster(
                self.reflection.water_layout,
                self.keep_pass_store,
                Some(WATER_SURFACE_SPV),
                Some(REFLECTION_WATER_SPV),
                true,
                true,
            )?;
        }
        let pixels = u64::from(self.extent_w) * u64::from(self.extent_h);
        self.reflection.vram_bytes =
            pixels * 4 * 3 + GRADE_BYTES as u64 + WATER_BYTES + LINK_BYTES + GGX_BYTES;
        if self.reflection.target_w == self.extent_w
            && self.reflection.target_h == self.extent_h
            && !self.reflection.fb.is_null()
        {
            return Ok(());
        }
        self.destroy_reflection_targets();
        self.reflection.color = self.make_image(
            self.format,
            0x10 | 0x4 | 0x1 | 0x2,
            1,
            self.extent_w,
            self.extent_h,
        )?;
        self.reflection.depth =
            self.make_image(126, 0x20 | 0x4, 2, self.extent_w, self.extent_h)?;
        self.reflection.depth_copy =
            self.make_image(126, 0x4 | 0x2, 2, self.extent_w, self.extent_h)?;
        let views = [self.reflection.color.view, self.reflection.depth.view];
        self.reflection.fb = self.make_framebuffer_for(
            self.reflection.clear_pass,
            &views,
            self.extent_w,
            self.extent_h,
        )?;
        self.reflection.target_w = self.extent_w;
        self.reflection.target_h = self.extent_h;
        self.reflection.depth_copied = false;
        self.reflection.images_live = false;
        self.write_combined(self.reflection.composite_set, 0, self.reflection.color.view);
        self.write_combined(self.reflection.composite_set, 1, self.reflection.depth.view);
        self.write_storage(self.reflection.water_set, 0, &self.reflection.water_buf);
        self.write_combined(
            self.reflection.water_set,
            1,
            self.reflection.depth_copy.view,
        );
        self.write_combined(self.reflection.water_set, 2, self.reflection.color.view);
        // Both flights use the same resident scene and weather tail.
        self.write_storage(self.reflection.water_set, 3, &self.frame_scene[0]);
        self.bind_water_radiance();
        Ok(())
    }

    fn make_reflection_pipes(&mut self) -> Result<(), String> {
        self.reflection.clear_pass = self.make_reflect_pass(1, 5, 1, 5, 0)?;
        self.reflection.grade =
            self.make_buffer(GRADE_BYTES as u64, 0x20 | 0x2, Memory::Readback)?;
        self.reflection.water_buf = self.make_buffer(WATER_BYTES, 0x20 | 0x2, Memory::Device)?;
        self.reflection.link_buf = self.make_buffer(LINK_BYTES, 0x20 | 0x2, Memory::Device)?;
        self.reflection.ggx_buf = self.make_buffer(GGX_BYTES, 0x80 | 0x2, Memory::Device)?;
        if self.timestamp_period > 0.0 {
            self.reflection.query_pool = self.make_query_pool_n(4)?;
        }
        self.reflection.sampler = self.make_nearest_sampler()?;
        self.make_ray_pipeline()?;
        self.make_portal_pipeline()?;
        self.make_composite_pipeline()?;
        let started = std::time::Instant::now();
        self.make_water_pipeline()?;
        self.note_pipeline_time("water surface", started);
        self.make_ggx_pipeline()?;
        self.reflection.mesh_pipe = self.make_reflect_raster(
            std::ptr::null_mut(), self.reflection.clear_pass,
            Some(MIRROR_VERT), Some(MIRROR_FRAG), true, true,
        )?;
        self.reflection.albedo_pipe = self.make_reflect_raster(
            std::ptr::null_mut(),
            self.reflection.clear_pass,
            None,
            Some(REFLECTION_ALBEDO_SPV),
            true,
            true,
        )?;
        Ok(())
    }

    fn make_reflect_raster(
        &mut self,
        layout: Handle,
        pass: Handle,
        vert: Option<&'static [u8]>,
        frag: Option<&'static [u8]>,
        depth_test: bool,
        depth_write: bool,
    ) -> Result<Handle, String> {
        let saved_layout = self.layout_override;
        let saved_pass = self.pipe_pass;
        let saved_vert = self.vert_override;
        let saved_frag = self.frag_override;
        let saved_write = self.depth_write_force;
        self.layout_override = layout;
        self.pipe_pass = pass;
        self.vert_override = vert;
        self.frag_override = frag;
        self.depth_write_force = Some(depth_write);
        let pipe = self.make_raster_pipeline(depth_test, false, false, false);
        self.layout_override = saved_layout;
        self.pipe_pass = saved_pass;
        self.vert_override = saved_vert;
        self.frag_override = saved_frag;
        self.depth_write_force = saved_write;
        pipe
    }

    fn make_ray_pipeline(&mut self) -> Result<(), String> {
        self.reflection.desc_layout = self.storage_layout(0x20)?;
        self.reflection.pipe_layout = self.push_layout(self.reflection.desc_layout, 0x20, 0, 16)?;
        let module = self.shader(REFLECTION_FRAME_SPV)?;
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
            layout: self.reflection.pipe_layout,
            base: std::ptr::null_mut(),
            base_index: -1,
        };
        unsafe {
            let result = (self.fns.create_compute)(
                self.device,
                self.pipeline_cache,
                1,
                &pipe as *const Pipe as *const u8,
                std::ptr::null(),
                &mut self.reflection.pipe,
            );
            (self.fns.destroy_shader)(self.device, module, std::ptr::null());
            check(result, "reflection compute pipeline")?;
        }
        self.reflection.pool = self.desc_pool_one(7)?;
        self.reflection.set = self.alloc_one(self.reflection.pool, self.reflection.desc_layout)?;
        self.write_storage(self.reflection.set, 0, &self.reflection.grade);
        Ok(())
    }

    fn make_portal_pipeline(&mut self) -> Result<(), String> {
        self.reflection.portal_set_layout = self.two_storage_layout(0x1)?;
        self.reflection.portal_layout = self.set_only_layout(self.reflection.portal_set_layout)?;
        // Two sets, two storage buffers each.
        self.reflection.portal_pool = self.desc_pool_sets(7, 4, 2)?;
        for slot in 0..2 {
            self.reflection.portal_sets[slot] = self.alloc_one(
                self.reflection.portal_pool,
                self.reflection.portal_set_layout,
            )?;
            self.write_storage(
                self.reflection.portal_sets[slot],
                0,
                &self.reflection.link_buf,
            );
        }
        self.reflection.portal_pipe = self.make_reflect_raster(
            self.reflection.portal_layout,
            self.reflection.clear_pass,
            Some(REFLECTION_PORTAL_SPV),
            Some(REFLECTION_ALBEDO_SPV),
            true,
            true,
        )?;
        Ok(())
    }

    fn make_composite_pipeline(&mut self) -> Result<(), String> {
        self.reflection.composite_set_layout = self.two_sampler_layout()?;
        self.reflection.composite_layout =
            self.push_layout(self.reflection.composite_set_layout, 0x11, 0, 80)?;
        self.reflection.composite_pool = self.desc_pool_kind(1, 2)?;
        self.reflection.composite_set = self.alloc_one(
            self.reflection.composite_pool,
            self.reflection.composite_set_layout,
        )?;
        self.reflection.mesh_composite = self.make_reflect_raster(
            self.reflection.composite_layout, self.keep_pass_store,
            Some(REFLECTION_QUAD_SPV), Some(REFLECTION_COMPOSITE_SPV), true, false,
        )?;
        self.reflection.composite_pipe = self.make_reflect_raster(
            self.reflection.composite_layout,
            self.keep_pass_store,
            Some(REFLECTION_QUAD_SPV),
            Some(REFLECTION_COMPOSITE_SPV),
            false,
            true,
        )?;
        Ok(())
    }

    fn make_water_pipeline(&mut self) -> Result<(), String> {
        self.reflection.water_set_layout = self.storage_sampler_layout()?;
        self.reflection.water_layout =
            self.push_layout(self.reflection.water_set_layout, 1, 0, 64)?;
        self.reflection.water_pool = self.desc_pool_mixed()?;
        self.reflection.water_set =
            self.alloc_one(self.reflection.water_pool, self.reflection.water_set_layout)?;
        self.reflection.water_pipe = self.make_reflect_raster(
            self.reflection.water_layout,
            self.keep_pass_store,
            Some(WATER_SURFACE_SPV),
            Some(REFLECTION_WATER_SPV),
            false,
            false,
        )?;
        Ok(())
    }

    fn make_ggx_pipeline(&mut self) -> Result<(), String> {
        self.reflection.ggx_layout = self.push_only_layout(1, 64)?;
        self.reflection.ggx_pipe = self.make_reflect_raster(
            self.reflection.ggx_layout,
            self.keep_pass_store,
            Some(REFLECTION_QUAD_SPV),
            Some(REFLECTION_GGX_SPV),
            false,
            false,
        )?;
        Ok(())
    }

    fn make_nearest_sampler(&self) -> Result<Handle, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            mag: u32,
            min: u32,
            mip: u32,
            addr_u: u32,
            addr_v: u32,
            addr_w: u32,
            bias: f32,
            aniso_on: u32,
            max_aniso: f32,
            compare_on: u32,
            compare: u32,
            min_lod: f32,
            max_lod: f32,
            border: u32,
            unnorm: u32,
        }
        let info = Info {
            s_type: 31,
            next: std::ptr::null(),
            flags: 0,
            mag: 0,
            min: 0,
            mip: 0,
            addr_u: 2,
            addr_v: 2,
            addr_w: 2,
            bias: 0.0,
            aniso_on: 0,
            max_aniso: 1.0,
            compare_on: 0,
            compare: 0,
            min_lod: 0.0,
            max_lod: 0.0,
            border: 0,
            unnorm: 0,
        };
        type FnCreateSampler =
            unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> i32;
        let create: FnCreateSampler = unsafe {
            std::mem::transmute((self.get_device)(
                self.device,
                b"vkCreateSampler\0".as_ptr() as *const c_char,
            ))
        };
        let mut sampler = std::ptr::null_mut();
        unsafe {
            check(
                create(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut sampler,
                ),
                "sampler",
            )?;
        }
        Ok(sampler)
    }

    fn storage_layout(&self, stages: u32) -> Result<Handle, String> {
        self.binding_layout(&[(0, 7, stages)])
    }

    fn two_storage_layout(&self, stages: u32) -> Result<Handle, String> {
        self.binding_layout(&[(0, 7, stages), (1, 7, stages)])
    }

    fn two_sampler_layout(&self) -> Result<Handle, String> {
        self.binding_layout(&[(0, 1, 0x10), (1, 1, 0x10)])
    }

    fn storage_sampler_layout(&self) -> Result<Handle, String> {
        self.binding_layout(&[(0, 7, 0x11), (1, 1, 0x10), (2, 1, 0x10), (3, 7, 0x10), (4, 7, 0x10)])
    }

    fn binding_layout(&self, bindings: &[(u32, u32, u32)]) -> Result<Handle, String> {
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
        let items: Vec<Binding> = bindings
            .iter()
            .map(|(binding, kind, stages)| Binding {
                binding: *binding,
                kind: *kind,
                count: 1,
                stages: *stages,
                samplers: std::ptr::null(),
            })
            .collect();
        let set_info = SetInfo {
            s_type: 32,
            next: std::ptr::null(),
            flags: 0,
            count: u32::try_from(items.len()).unwrap_or(0),
            bindings: items.as_ptr(),
        };
        let mut layout = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_desc_layout)(
                    self.device,
                    &set_info as *const SetInfo as *const u8,
                    std::ptr::null(),
                    &mut layout,
                ),
                "reflection descriptor layout",
            )?;
        }
        Ok(layout)
    }

    fn push_layout(
        &self,
        set: Handle,
        stage: u32,
        offset: u32,
        size: u32,
    ) -> Result<Handle, String> {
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
        let push = Range {
            stage,
            offset,
            size,
        };
        let sets = [set];
        let layout_info = LayoutInfo {
            s_type: 30,
            next: std::ptr::null(),
            flags: 0,
            set_count: 1,
            sets: sets.as_ptr(),
            push_count: 1,
            push: &push,
        };
        let mut layout = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_layout)(
                    self.device,
                    &layout_info as *const LayoutInfo as *const u8,
                    std::ptr::null(),
                    &mut layout,
                ),
                "reflection pipeline layout",
            )?;
        }
        Ok(layout)
    }

    fn set_only_layout(&self, set: Handle) -> Result<Handle, String> {
        #[repr(C)]
        struct LayoutInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            set_count: u32,
            sets: *const Handle,
            push_count: u32,
            push: *const c_void,
        }
        let sets = [set];
        let layout_info = LayoutInfo {
            s_type: 30,
            next: std::ptr::null(),
            flags: 0,
            set_count: 1,
            sets: sets.as_ptr(),
            push_count: 0,
            push: std::ptr::null(),
        };
        let mut layout = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_layout)(
                    self.device,
                    &layout_info as *const LayoutInfo as *const u8,
                    std::ptr::null(),
                    &mut layout,
                ),
                "portal pipeline layout",
            )?;
        }
        Ok(layout)
    }

    fn push_only_layout(&self, stage: u32, size: u32) -> Result<Handle, String> {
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
        let push = Range {
            stage,
            offset: 0,
            size,
        };
        let layout_info = LayoutInfo {
            s_type: 30,
            next: std::ptr::null(),
            flags: 0,
            set_count: 0,
            sets: std::ptr::null(),
            push_count: 1,
            push: &push,
        };
        let mut layout = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_layout)(
                    self.device,
                    &layout_info as *const LayoutInfo as *const u8,
                    std::ptr::null(),
                    &mut layout,
                ),
                "ggx pipeline layout",
            )?;
        }
        Ok(layout)
    }

    fn desc_pool_one(&self, kind: u32) -> Result<Handle, String> {
        self.desc_pool_kind(kind, 1)
    }

    fn desc_pool_kind(&self, kind: u32, count: u32) -> Result<Handle, String> {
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
        let size = Size { kind, count };
        let pool = PoolInfo {
            s_type: 33,
            next: std::ptr::null(),
            flags: 0,
            max_sets: 1,
            size_count: 1,
            sizes: &size,
        };
        let mut handle = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_desc_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut handle,
                ),
                "reflection descriptor pool",
            )?;
        }
        Ok(handle)
    }

    /// `descriptors` is the number of descriptors of `kind`. `sets` is `maxSets`.
    fn desc_pool_sets(&self, kind: u32, descriptors: u32, sets: u32) -> Result<Handle, String> {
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
        let size = Size {
            kind,
            count: descriptors,
        };
        let pool = PoolInfo {
            s_type: 33,
            next: std::ptr::null(),
            flags: 0,
            max_sets: sets,
            size_count: 1,
            sizes: &size,
        };
        let mut handle = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_desc_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut handle,
                ),
                "reflection descriptor pool",
            )?;
        }
        Ok(handle)
    }

    fn desc_pool_mixed(&self) -> Result<Handle, String> {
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
        let sizes = [Size { kind: 7, count: 3 }, Size { kind: 1, count: 2 }];
        let pool = PoolInfo {
            s_type: 33,
            next: std::ptr::null(),
            flags: 0,
            max_sets: 1,
            size_count: 2,
            sizes: sizes.as_ptr(),
        };
        let mut handle = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_desc_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut handle,
                ),
                "water descriptor pool",
            )?;
        }
        Ok(handle)
    }

    fn alloc_one(&self, pool: Handle, layout: Handle) -> Result<Handle, String> {
        #[repr(C)]
        struct Alloc {
            s_type: i32,
            next: *const c_void,
            pool: Handle,
            count: u32,
            layouts: *const Handle,
        }
        let layouts = [layout];
        let alloc = Alloc {
            s_type: 34,
            next: std::ptr::null(),
            pool,
            count: 1,
            layouts: layouts.as_ptr(),
        };
        let mut set = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.alloc_desc)(self.device, &alloc as *const Alloc as *const u8, &mut set),
                "reflection descriptor set",
            )?;
        }
        Ok(set)
    }

    fn write_storage(&self, set: Handle, binding: u32, buffer: &Buffer) {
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
        let info = BufInfo {
            buffer: buffer.buffer,
            offset: 0,
            range: u64::MAX,
        };
        let write = Write {
            s_type: 35,
            next: std::ptr::null(),
            set,
            binding,
            element: 0,
            count: 1,
            kind: 7,
            image: std::ptr::null(),
            buffer: &info,
            texel: std::ptr::null(),
        };
        unsafe {
            (self.fns.update_desc)(
                self.device,
                1,
                &write as *const Write as *const u8,
                0,
                std::ptr::null(),
            );
        }
    }

    fn write_combined(&self, set: Handle, binding: u32, view: Handle) {
        #[repr(C)]
        struct ImageInfo {
            sampler: Handle,
            view: Handle,
            layout: u32,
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
            image: *const ImageInfo,
            buffer: *const c_void,
            texel: *const c_void,
        }
        let info = ImageInfo {
            sampler: self.reflection.sampler,
            view,
            layout: 5,
        };
        let write = Write {
            s_type: 35,
            next: std::ptr::null(),
            set,
            binding,
            element: 0,
            count: 1,
            kind: 1,
            image: &info,
            buffer: std::ptr::null(),
            texel: std::ptr::null(),
        };
        unsafe {
            (self.fns.update_desc)(
                self.device,
                1,
                &write as *const Write as *const u8,
                0,
                std::ptr::null(),
            );
        }
    }

    fn make_reflect_pass(
        &mut self,
        color_load: u32,
        color_initial: u32,
        depth_load: u32,
        depth_initial: u32,
        depth_store: u32,
    ) -> Result<Handle, String> {
        #[repr(C)]
        struct Att {
            flags: u32,
            format: i32,
            samples: u32,
            load: u32,
            store: u32,
            stencil_load: u32,
            stencil_store: u32,
            initial: u32,
            final_layout: u32,
        }
        #[repr(C)]
        struct Ref {
            attachment: u32,
            layout: u32,
        }
        #[repr(C)]
        struct Subpass {
            flags: u32,
            pipeline: u32,
            input_count: u32,
            input: *const Ref,
            color_count: u32,
            color: *const Ref,
            resolve: *const Ref,
            depth: *const Ref,
            preserve_count: u32,
            preserve: *const u32,
        }
        #[repr(C)]
        struct Dep {
            src: u32,
            dst: u32,
            src_stage: u32,
            dst_stage: u32,
            src_access: u32,
            dst_access: u32,
            flags: u32,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            att_count: u32,
            atts: *const Att,
            sub_count: u32,
            subs: *const Subpass,
            dep_count: u32,
            deps: *const Dep,
        }
        let color_final = 6;
        let atts = [
            Att {
                flags: 0,
                format: self.format,
                samples: 1,
                load: color_load,
                store: 0,
                stencil_load: 1,
                stencil_store: 1,
                initial: color_initial,
                final_layout: color_final,
            },
            Att {
                flags: 0,
                format: 126,
                samples: 1,
                load: depth_load,
                store: depth_store,
                stencil_load: 1,
                stencil_store: 1,
                initial: depth_initial,
                final_layout: 3,
            },
        ];
        let color = Ref {
            attachment: 0,
            layout: 2,
        };
        let depth = Ref {
            attachment: 1,
            layout: 3,
        };
        let sub = Subpass {
            flags: 0,
            pipeline: 0,
            input_count: 0,
            input: std::ptr::null(),
            color_count: 1,
            color: &color,
            resolve: std::ptr::null(),
            depth: &depth,
            preserve_count: 0,
            preserve: std::ptr::null(),
        };
        let into = pass_sync::reflect_pass_in();
        let out = pass_sync::reflect_pass_out();
        let deps = [
            Dep {
                src: u32::MAX,
                dst: 0,
                src_stage: into.src_stage,
                dst_stage: into.dst_stage,
                src_access: into.src_access,
                dst_access: into.dst_access,
                flags: 0,
            },
            Dep {
                src: 0,
                dst: u32::MAX,
                src_stage: out.src_stage,
                dst_stage: out.dst_stage,
                src_access: out.src_access,
                dst_access: out.dst_access,
                flags: 0,
            },
        ];
        let info = Info {
            s_type: 38,
            next: std::ptr::null(),
            flags: 0,
            att_count: 2,
            atts: atts.as_ptr(),
            sub_count: 1,
            subs: &sub,
            dep_count: 2,
            deps: deps.as_ptr(),
        };
        let mut pass = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_render_pass)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut pass,
                ),
                "reflection pass",
            )?;
        }
        Ok(pass)
    }

    fn read_reflection_grade(&self) -> Result<reflections::ReflectionGrade, String> {
        if !self.reflection.ran || self.reflection.grade.buffer.is_null() {
            return Ok(reflections::ReflectionGrade {
                ran: false,
                rays: 0,
                views: 0,
                gpu_ns: 0,
                vram_bytes: 0,
            });
        }
        let mut bytes = vec![0u8; GRADE_BYTES];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            check(
                (self.fns.map_mem)(
                    self.device,
                    self.reflection.grade.memory,
                    0,
                    self.reflection.grade.size,
                    0,
                    &mut mapped,
                ),
                "map reflection grade",
            )?;
            std::ptr::copy_nonoverlapping(mapped as *const u8, bytes.as_mut_ptr(), GRADE_BYTES);
            (self.fns.unmap_mem)(self.device, self.reflection.grade.memory);
        }
        let mut grade = reflections::reflection_grade_from_bytes(&bytes).unwrap_or(
            reflections::ReflectionGrade {
                ran: false,
                rays: 0,
                views: 0,
                gpu_ns: 0,
                vram_bytes: 0,
            },
        );
        grade.views = self.reflection.views_drawn;
        grade.gpu_ns = self.read_reflection_ns();
        grade.vram_bytes = self.reflection.vram_bytes;
        Ok(grade)
    }

    fn read_reflection_ns(&self) -> u64 {
        if self.reflection.query_pool.is_null() || self.timestamp_period <= 0.0 {
            return 0;
        }
        let mut raw = [0u64; 2];
        let waited = unsafe {
            (self.fns.get_query_results)(
                self.device,
                self.reflection.query_pool,
                self.reflection.query_slot,
                2,
                std::mem::size_of::<[u64; 2]>(),
                raw.as_mut_ptr() as *mut c_void,
                8,
                0x1 | 0x2,
            )
        };
        if waited != 0 {
            return 0;
        }
        let delta = tick_delta(raw[0], raw[1], self.timestamp_bits);
        let nanos = delta as f64 * f64::from(self.timestamp_period);
        if !nanos.is_finite() || nanos < 0.0 {
            return 0;
        }
        format!("{:.0}", nanos.round()).parse::<u64>().unwrap_or(u64::MAX)
    }

    fn destroy_reflection_targets(&mut self) {
        unsafe {
            if !self.reflection.fb.is_null() {
                (self.fns.destroy_framebuffer)(self.device, self.reflection.fb, std::ptr::null());
                self.reflection.fb = std::ptr::null_mut();
            }
        }
        let mut color = std::mem::replace(&mut self.reflection.color, Image::empty());
        let mut depth = std::mem::replace(&mut self.reflection.depth, Image::empty());
        let mut copy = std::mem::replace(&mut self.reflection.depth_copy, Image::empty());
        self.destroy_image(&mut color);
        self.destroy_image(&mut depth);
        self.destroy_image(&mut copy);
        self.reflection.target_w = 0;
        self.reflection.target_h = 0;
        self.reflection.images_live = false;
        self.reflection.depth_copied = false;
    }

    fn destroy_reflection(&mut self) {
        self.destroy_reflection_targets();
        let pipes = [
            self.reflection.water_pipe,
            self.reflection.surface_pipe,
            self.reflection.pipe,
            self.reflection.mesh_pipe,
            self.reflection.mesh_composite,
            self.reflection.albedo_pipe,
            self.reflection.portal_pipe,
            self.reflection.composite_pipe,
            self.reflection.ggx_pipe,
        ];
        let layouts = [
            self.reflection.pipe_layout,
            self.reflection.portal_layout,
            self.reflection.composite_layout,
            self.reflection.water_layout,
            self.reflection.ggx_layout,
        ];
        let pools = [
            self.reflection.pool,
            self.reflection.portal_pool,
            self.reflection.composite_pool,
            self.reflection.water_pool,
        ];
        let sets = [
            self.reflection.desc_layout,
            self.reflection.portal_set_layout,
            self.reflection.composite_set_layout,
            self.reflection.water_set_layout,
        ];
        unsafe {
            for pipe in pipes {
                if !pipe.is_null() {
                    (self.fns.destroy_pipeline)(self.device, pipe, std::ptr::null());
                }
            }
            for layout in layouts {
                if !layout.is_null() {
                    (self.fns.destroy_layout)(self.device, layout, std::ptr::null());
                }
            }
            for pool in pools {
                if !pool.is_null() {
                    (self.fns.destroy_desc_pool)(self.device, pool, std::ptr::null());
                }
            }
            for layout in sets {
                if !layout.is_null() {
                    (self.fns.destroy_desc_layout)(self.device, layout, std::ptr::null());
                }
            }
            if !self.reflection.clear_pass.is_null() {
                (self.fns.destroy_render_pass)(self.device, self.reflection.clear_pass, std::ptr::null());
            }
            if !self.reflection.query_pool.is_null() {
                (self.fns.destroy_query_pool)(
                    self.device,
                    self.reflection.query_pool,
                    std::ptr::null(),
                );
            }
            if !self.reflection.sampler.is_null() {
                type FnDestroySampler = unsafe extern "system" fn(Handle, Handle, *const c_void);
                let destroy: FnDestroySampler = std::mem::transmute((self.get_device)(
                    self.device,
                    b"vkDestroySampler\0".as_ptr() as *const c_char,
                ));
                destroy(self.device, self.reflection.sampler, std::ptr::null());
            }
        }
        let mut grade = std::mem::replace(&mut self.reflection.grade, Buffer::empty());
        let mut water = std::mem::replace(&mut self.reflection.water_buf, Buffer::empty());
        let mut link = std::mem::replace(&mut self.reflection.link_buf, Buffer::empty());
        let mut ggx = std::mem::replace(&mut self.reflection.ggx_buf, Buffer::empty());
        self.destroy_buffer(&mut grade);
        self.destroy_buffer(&mut water);
        self.destroy_buffer(&mut link);
        self.destroy_buffer(&mut ggx);
        self.reflection = ReflectionGpu::idle();
    }
}
