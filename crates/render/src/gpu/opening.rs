//! Present the opening dock or a complete image without a world draw.
mod pixels;
use super::{check, identity_instance, note_startup, screen_quads, Gpu, Handle, ScreenRect, OUT_OF_DATE, SUBOPTIMAL, VK_SUCCESS};
use std::{ffi::c_void, time::Instant};

impl super::Renderer {
    /// Refresh a loading overlay before the first world draw. This leaves
    /// scene history, profiling and the game frame counter untouched.
    ///
    /// # Errors
    /// Returns the upload or presentation error.
    pub fn present_loading(&mut self, overlay: &[ScreenRect]) -> Result<(), String> {
        let result = self.gpu.present_flat_frame(overlay, None)?;
        if matches!(result, OUT_OF_DATE | SUBOPTIMAL) {
            self.gpu.recreate_surface()?;
            (self.width, self.height) = self.picture_extent();
        }
        Ok(())
    }
}

impl Gpu {
    pub(super) fn present_opening(&mut self, overlay: &[ScreenRect]) -> Result<(), String> {
        let start = Instant::now();
        self.present_flat_frame(overlay, None)?;
        note_startup(
            if overlay.is_empty() {
                "first present (clear)"
            } else {
                "first present (dock)"
            },
            start,
        );
        Ok(())
    }

    fn present_flat_frame(&mut self, overlay: &[ScreenRect], pixels: Option<&[u8]>) -> Result<super::VkResult, String> {
        let target = self.presentation.ok_or("flat frame requires a window")?;
        if pixels.is_some() {
            self.bind_flight();
        }
        if self.cmd.is_null() || self.swapchain.is_null() || self.render_done.is_null() {
            return Ok(VK_SUCCESS);
        }
        if self.flight_live[self.flight] {
            self.wait_fence(self.fence, "flat frame wait")?;
            self.flight_live[self.flight] = false;
        }
        if !overlay.is_empty() {
            let vertices = screen_quads(overlay);
            self.write_instances(&[identity_instance()])?;
            self.upload(&vertices)?;
            self.note_overlay_count(u32::try_from(vertices.len()).map_err(|_| "opening overlay is too large")?);
        }
        // SAFETY: the flight fence above protects this command buffer.
        unsafe {
            check((self.fns.reset_cmd)(self.cmd, 0), "reset cmd")?;
        }
        self.begin_reused(self.cmd)?;
        let upload = pixels.map(|bytes| self.stage_pixels(bytes)).transpose()?;
        let (acquire, index) = self.acquire_index(target);
        if acquire == OUT_OF_DATE {
            return Ok(acquire);
        }
        if acquire != VK_SUCCESS && acquire != SUBOPTIMAL {
            return Err(format!("acquire failed: {acquire}"));
        }
        let Some(&swap) = self.swap_images.get(index as usize) else {
            return Err("swapchain image missing".into());
        };
        self.render_done = *self.present_sems.get(index as usize).ok_or("missing present semaphore")?;
        let fences = [self.fence];
        // SAFETY: all handles belong to this device. The submission owns this
        // command slot until the next fence wait, before reuse.
        unsafe {
            check((self.fns.reset_fences)(self.device, 1, fences.as_ptr()), "reset fence")?;
            // Match the acquire wait stage before transitioning the first image.
            self.image_barrier(swap, 0, 7, super::pass_sync::TRANSFER, 0x1000, 0, 0x1000);
            if let Some((source, offset)) = upload {
                if self.scaled_output() {
                    let color = self.color.image;
                    self.image_barrier(color, 0, 7, 0x1000, 0x1000, 0, 0x1000);
                    self.copy_image_buffer(color, 7, source, self.extent_w, self.extent_h, false, offset);
                    self.image_barrier(color, 7, 6, 0x1000, 0x1000, 0x1000, 0x800);
                    self.present_color(swap);
                } else {
                    self.copy_image_buffer(swap, 7, source, self.extent_w, self.extent_h, false, offset);
                }
            } else if overlay.is_empty() {
                let color = [0.04f32, 0.04, 0.05, 1.0];
                #[repr(C)]
                struct Range {
                    aspect: u32,
                    mip: u32,
                    levels: u32,
                    layer: u32,
                    layers: u32,
                }
                let range = Range {
                    aspect: 1,
                    mip: 0,
                    levels: 1,
                    layer: 0,
                    layers: 1,
                };
                (self.fns.cmd_clear_color)(self.cmd, swap, 7, color.as_ptr().cast(), 1, &range as *const Range as *const u8);
            } else {
                // The draw list is empty. This uses the normal raster pass and
                // the same overlay shader as the next frame, without lighting.
                self.raster_scene(self.framebuffer, self.extent_w, self.extent_h, &crate::identity_pose(), true);
                self.present_color(swap);
                self.note_overlay_count(0);
            }
            self.image_barrier(swap, 7, 1000001002, 0x1000, 0x2000, 0x1000, 0);
            check((self.fns.end_cmd)(self.cmd), "end cmd")?;
            #[repr(C)]
            struct Submit {
                s_type: i32,
                next: *const c_void,
                wait_count: u32,
                waits: *const Handle,
                stages: *const u32,
                cmd_count: u32,
                cmds: *const Handle,
                signal_count: u32,
                signals: *const Handle,
            }
            let wait_sem = [self.image_ready];
            let wait_stage = [0x1000u32];
            let signal_sem = [self.render_done];
            let cmd = [self.cmd];
            let submit = Submit {
                s_type: 4,
                next: std::ptr::null(),
                wait_count: 1,
                waits: wait_sem.as_ptr(),
                stages: wait_stage.as_ptr(),
                cmd_count: 1,
                cmds: cmd.as_ptr(),
                signal_count: 1,
                signals: signal_sem.as_ptr(),
            };
            check(
                (self.fns.queue_submit)(self.queue, 1, &submit as *const Submit as *const u8, self.fence),
                "flat frame submit",
            )?;
        }
        self.present_index = index;
        if upload.is_some() {
            self.flight_live[self.flight] = true;
            return self.present();
        }
        let result = self.queue_present()?;
        self.wait_fence(self.fence, "loading present")?;
        Ok(result)
    }
}
