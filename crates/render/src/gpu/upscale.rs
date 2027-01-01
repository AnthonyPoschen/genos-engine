//! Optional spatial scaling at the SDR presentation boundary.
use super::{Gpu, Handle, Renderer};
use crate::hdr_output::{
    HdrSwapchain, COLOR_SPACE_HDR10, COLOR_SPACE_SCRGB, FORMAT_BGRA8, FORMAT_RGBA8,
};

const LINEAR_BLIT: u32 = 0x400 | 0x800 | 0x1000; // BLIT_SRC, BLIT_DST, SAMPLED_IMAGE_FILTER_LINEAR

fn scaled(native: [u32; 2], percent: u32) -> [u32; 2] {
    native.map(|n| {
        u32::try_from((u64::from(n) * u64::from(percent) + 50) / 100)
            .unwrap_or(n)
            .max(1)
    })
}

impl Renderer {
    /// Window dimensions before any internal rendering scale.
    #[must_use]
    pub fn surface_extent(&self) -> [u32; 2] {
        self.gpu.native
    }

    /// Scale the rendered SDR image, including overlays, before presentation.
    /// HDR-capable surfaces and devices without filtered blits stay native.
    /// Readbacks continue to use the internal picture dimensions.
    pub fn set_render_scale(&mut self, percent: u32) -> Result<(), String> {
        if !(50..=100).contains(&percent) {
            return Err("--render-scale must be between 50 and 100".into());
        }
        if self.gpu.presentation.is_some() && percent != self.gpu.scale {
            self.gpu.scale = percent;
            self.gpu.recreate_surface()?;
            (self.width, self.height) = self.picture_extent();
        }
        Ok(())
    }
}

impl Gpu {
    pub(super) fn recreate_surface(&mut self) -> Result<(), String> {
        self.recreate(self.native[0], self.native[1])
    }

    pub(super) fn apply_scale(&mut self, formats: &[u8]) {
        self.native = [self.extent_w, self.extent_h];
        if self.scale == 100 {
            return;
        }
        // The first surface exists before scene HDR settings are known.
        // Do not change picture dimensions when the scene switches to HDR.
        let hdr = formats.chunks_exact(8).any(|pair| {
            matches!(
                i32::from_ne_bytes([pair[4], pair[5], pair[6], pair[7]]),
                COLOR_SPACE_HDR10 | COLOR_SPACE_SCRGB
            )
        });
        if hdr
            || self.hdr_output != HdrSwapchain::Sdr
            || !matches!(self.format, FORMAT_RGBA8 | FORMAT_BGRA8)
            || !self.supports_optimal_features(self.format, LINEAR_BLIT)
        {
            eprintln!("game display: using native size for HDR or unsupported linear blit");
            return;
        }
        [self.extent_w, self.extent_h] = scaled(self.native, self.scale);
    }

    pub(super) fn supports_optimal_features(&self, format: i32, required: u32) -> bool {
        // SAFETY: Vulkan core instance procedure. VkFormatProperties contains
        // three VkFormatFeatureFlags words, with optimal tiling in word one.
        unsafe {
            let ptr = (self.get_instance)(
                self.instance,
                c"vkGetPhysicalDeviceFormatProperties".as_ptr(),
            );
            if ptr.is_null() {
                return false;
            }
            let get: unsafe extern "system" fn(Handle, i32, *mut u32) = std::mem::transmute(ptr);
            let mut properties = [0u32; 3];
            get(self.physical, format, properties.as_mut_ptr());
            properties[1] & required == required
        }
    }

    pub(super) fn scaled_output(&self) -> bool {
        self.native != [self.extent_w, self.extent_h]
    }

    pub(super) fn present_color(&self, target: Handle) {
        if !self.scaled_output() {
            self.copy_color_to(target);
            return;
        }
        #[repr(C)]
        struct Blit {
            src_layers: [u32; 4],
            src_offsets: [[i32; 3]; 2],
            dst_layers: [u32; 4],
            dst_offsets: [[i32; 3]; 2],
        }
        let offsets = |size: [u32; 2]| {
            let [w, h] = size.map(|n| i32::try_from(n).unwrap_or(i32::MAX));
            [[0; 3], [w, h, 1]]
        };
        let region = Blit {
            src_layers: [1, 0, 0, 1],
            src_offsets: offsets([self.extent_w, self.extent_h]),
            dst_layers: [1, 0, 0, 1],
            dst_offsets: offsets(self.native),
        };
        // SAFETY: the same transfer layouts and command buffer as copy_color_to.
        // apply_scale checks the format bits before selecting this path.
        unsafe {
            (self.fns.cmd_blit)(
                self.cmd,
                self.color.image,
                6,
                target,
                7,
                1,
                std::ptr::from_ref(&region).cast(),
                1,
            );
        }
    }
}

#[test]
fn scaled_picture_rounds_each_axis_and_keeps_minimal_windows_drawable() {
    assert_eq!(scaled([3440, 1369], 75), [2580, 1027]);
    assert_eq!(scaled([1920, 1080], 100), [1920, 1080]);
    assert_eq!(scaled([1, 1], 50), [1, 1]);
}
