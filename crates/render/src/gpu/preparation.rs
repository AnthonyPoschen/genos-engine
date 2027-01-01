//! Prepare a destination using the normal GPU path, without acquiring a
//! swapchain image. A borrow ties completion to one world, view and renderer.
use super::{
    cone_clip_stale, cone_world_key, pack, view_proj, Camera, Renderer, World, LANDSCAPE_PAIRS,
    VK_NOT_READY,
};

#[derive(Clone, Copy)]
pub(super) enum DrawTarget {
    Prepare,
    Present { readback: bool },
}

/// A single destination being prepared behind the last visible picture.
///
/// Drive this from the render loop. Dropping it cancels further draws. Work
/// already queued retires on the renderer's normal flight fences.
#[must_use = "poll the preparation from the render loop"]
pub struct ScenePreparation<'a> {
    renderer: &'a mut Renderer,
    world: &'a World,
    camera: &'a Camera,
    submitted: bool,
    can_present: bool,
    ready: bool,
}

impl Renderer {
    /// Write the world into the resident scene buffer. This does not present.
    pub fn retain_scene(&mut self, world: &World) -> Result<(), String> {
        let camera = Camera::opening();
        let matrix = view_proj(&camera, 1.0);
        let eye = [camera.position.x, camera.position.y, camera.position.z];
        self.begin_geometry(world.frame_budget_bytes);
        let mut pack = pack::pack_frame(world, &matrix, eye, &mut self.memory);
        let aspect = self.width as f32 / self.height.max(1) as f32;
        pack::apply_view(&mut pack, &camera, aspect);
        self.gpu.wait_all_inflight()?;
        self.sync_fields(world, &mut |_| {})?;
        self.gpu.upload_scene(&pack)?;
        Ok(())
    }

    /// Start preparing a world and view. This only takes the borrows.
    /// Present a loading screen first, then poll once per event loop tick.
    /// Drop the handle before drawing, resizing or starting another target.
    pub fn prepare_scene<'a>(
        &'a mut self,
        world: &'a World,
        camera: &'a Camera,
    ) -> ScenePreparation<'a> {
        ScenePreparation {
            renderer: self,
            world,
            camera,
            submitted: false,
            can_present: false,
            ready: false,
        }
    }

    fn destination_resident(&self, world: &World) -> bool {
        let gpu = &self.gpu;
        if self.nanite_world.deferred_visible || gpu.ray.preparing() {
            return false;
        }
        // The coarsest page is pinned at registration. Finer mips may be
        // refused under memory pressure and keep streaming after reveal.
        if gpu
            .stream_sources
            .iter()
            .any(|atlas| atlas.sampled && atlas.shown.is_none())
        {
            return false;
        }
        let settings = gpu.lighting.settings.cone;
        if !settings.enabled {
            return true;
        }
        let field = &gpu.cone;
        let samples = field.dispatch.surfaces != 0
            || field
                .dispatch
                .distant
                .regions
                .iter()
                .any(|r| r.samples != 0);
        self.cone_field_fine()
            && field.key == cone_world_key(world)
            && !cone_clip_stale(field.clip_eye, field.eye)
            && field.pending.is_empty()
            && !field.fresh
            && field.sun_turns == 0
            && field.light_flush == 0
            && (!settings.bounce
                || !samples
                || (field.visibility_pairs == LANDSCAPE_PAIRS && !field.resident_relight.active()))
    }
}

impl ScenePreparation<'_> {
    /// Check GPU completion without waiting. When the queues are available,
    /// record at most one hidden draw. CPU scene packing and driver work
    /// still run on the caller. A successful poll never reveals the scene.
    ///
    /// # Errors
    /// Reports device and draw errors. Drop the handle after an error.
    pub fn poll(&mut self) -> Result<bool, String> {
        self.can_present = false;
        if self.ready {
            return Ok(true);
        }
        let gpu = &self.renderer.gpu;
        let lighting = &gpu.lighting;
        for (live, fence) in gpu
            .flight_live
            .iter()
            .copied()
            .zip(gpu.fences)
            .chain([(lighting.world_busy, lighting.world_fence)])
        {
            if live {
                // SAFETY: only submitted, still-owned fences are queried.
                let status = unsafe { (gpu.fns.fence_status)(gpu.device, fence) };
                if status == VK_NOT_READY {
                    return Ok(false);
                }
                gpu.check_gpu(status, "scene preparation")?;
            }
        }
        if self.submitted && self.renderer.destination_resident(self.world) {
            self.ready = true;
            return Ok(true);
        }
        // Only admit a loading image after retiring the previous one.
        // Replacing it on every busy poll could starve the destination.
        self.can_present = true;
        // Poll the worker directly when another draw cannot advance the
        // destination. Otherwise a static loading screen can burn thousands
        // of frames while the clip volumes are being built.
        if self.submitted
            && !self.renderer.nanite_world.deferred_visible
            && gpu.lighting.settings.cone.enabled
            && gpu
                .cone
                .building
                .as_ref()
                .is_some_and(|(_, _, job)| !job.is_finished())
            && !gpu.ray.preparing()
        {
            return Ok(false);
        }
        self.submitted = false;
        self.renderer.timed_draw(
            self.world,
            self.camera,
            &[],
            DrawTarget::Prepare,
            false,
            None,
        )?;
        self.submitted = true;
        Ok(false)
    }

    /// Optionally animate the loading image between polls using
    /// [Renderer::present_pixels]. Returns false when this poll has no free
    /// slot, or the game already supplied an image for it. A static image
    /// needs no redraw.
    ///
    /// # Errors
    /// Reports invalid image sizes, upload or presentation failures.
    pub fn try_present_pixels(
        &mut self,
        width: u32,
        height: u32,
        bgra: &[u8],
    ) -> Result<bool, String> {
        if !std::mem::take(&mut self.can_present) {
            return Ok(false);
        }
        self.renderer.present_pixels(width, height, bgra)?;
        if self.renderer.picture_extent() != (width, height) {
            self.ready = false;
            self.submitted = false;
        }
        Ok(true)
    }
}
