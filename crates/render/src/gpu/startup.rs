use super::{Gpu, Renderer, ScreenRect};
use std::ffi::c_void;
use std::path::Path;

impl Renderer {
    pub fn open(
        display: *mut c_void,
        surface: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<(Self, genos_window::ShutdownPermit), String> {
        Self::open_with_overlay(display, surface, width, height, &[])
    }

    /// Present an initial set of screen rectangles before compiling lighting.
    /// This transient presentation does not advance scene history or frame counters.
    /// An empty slice preserves the normal clear on launch.
    ///
    /// # Errors
    /// Returns the device, swapchain or pipeline error that prevented startup.
    pub fn open_with_overlay(
        display: *mut c_void,
        surface: *mut c_void,
        width: u32,
        height: u32,
        overlay: &[ScreenRect],
    ) -> Result<(Self, genos_window::ShutdownPermit), String> {
        Self::open_window(display, surface, width, height, overlay, false, None)
    }

    /// Open one window with GI counters for its performance panel.
    ///
    /// # Errors
    /// Returns the device, swapchain or pipeline error that prevented startup.
    pub fn open_with_metrics(
        display: *mut c_void,
        surface: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<(Self, genos_window::ShutdownPermit), String> {
        Self::open_window(display, surface, width, height, &[], true, None)
    }

    /// Open a window with a writable pipeline cache outside the installation.
    ///
    /// # Errors
    /// Returns the renderer startup error.
    pub fn open_with_cache(
        display: *mut c_void,
        surface: *mut c_void,
        width: u32,
        height: u32,
        cache: &Path,
    ) -> Result<(Self, genos_window::ShutdownPermit), String> {
        Self::open_window(display, surface, width, height, &[], false, Some(cache))
    }

    /// Present a loading overlay before compiling lighting and use the game's pipeline cache.
    ///
    /// # Errors
    /// Returns the renderer startup error.
    pub fn open_with_loading(
        display: *mut c_void,
        surface: *mut c_void,
        width: u32,
        height: u32,
        overlay: &[ScreenRect],
        cache: &Path,
    ) -> Result<(Self, genos_window::ShutdownPermit), String> {
        Self::open_window(display, surface, width, height, overlay, false, Some(cache))
    }

    fn open_window(
        display: *mut c_void,
        surface: *mut c_void,
        width: u32,
        height: u32,
        overlay: &[ScreenRect],
        metrics: bool,
        cache: Option<&Path>,
    ) -> Result<(Self, genos_window::ShutdownPermit), String> {
        let mut gpu = Gpu::open(
            Some((display, surface)),
            width,
            height,
            overlay,
            metrics,
            cache,
        )?;
        gpu.window_owned = true;
        Ok((Self::from_gpu(gpu), genos_window::ShutdownPermit::issue()))
    }

    /// Draw into SDR color targets without a display connection. Drop retires all GPU work.
    ///
    /// # Errors
    /// Returns the Vulkan startup error or an invalid extent.
    pub fn open_offscreen(width: u32, height: u32) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("offscreen dimensions must be positive".into());
        }
        Gpu::open(None, width, height, &[], false, None).map(Self::from_gpu)
    }
}
