#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]

//! Presented-picture antialiasing. The draw reads one mode. `Off` is the
//! single-sample color image.

/// Filter for the color image that is presented and read back.
///
/// `Off` keeps the single-sample raster. The other modes are different methods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Antialias {
    #[default]
    Off,
    /// Luminance-edge post-process.
    Fxaa,
    /// Native-resolution temporal reconstruction with two jitter positions.
    Taa2x,
    /// Four jitter positions.
    Taa4x,
    /// Eight jitter positions (the original TAA mode).
    Taa,
    /// AMD FSR 3.1 at native resolution.
    Fsr,
    /// NVIDIA DLAA at native resolution.
    Dlaa,
}

impl Antialias {
    pub const fn is_temporal(self) -> bool {
        !matches!(self, Self::Off | Self::Fxaa)
    }

    /// Installed modes. SDK support on the selected GPU is checked on first use.
    pub fn installed(self) -> bool {
        !matches!(self, Self::Fsr | Self::Dlaa) || crate::gpu::native_library(self).is_some()
    }

    /// # Errors
    /// Returns an error if `value` does not name a known antialiasing mode.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "off" => Ok(Self::Off),
            "fxaa" => Ok(Self::Fxaa),
            "dlaa" => Ok(Self::Dlaa),
            "fsr" => Ok(Self::Fsr),
            "taa2x" => Ok(Self::Taa2x),
            "taa4x" => Ok(Self::Taa4x),
            "taa" | "taa8x" => Ok(Self::Taa),
            _ => Err(format!("unknown antialiasing mode {value}")),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Fxaa => "fxaa",
            Self::Dlaa => "dlaa",
            Self::Fsr => "fsr",
            Self::Taa2x => "taa2x",
            Self::Taa4x => "taa4x",
            Self::Taa => "taa",
        }
    }


    /// Panel code. `0` is off; `1` is FXAA, and so is `2` (SSAA went with the old
    /// lighting: the lighting passes draw at the presented size).
    pub fn from_picture(code: u8) -> Self {
        match code {
            1 | 2 => Self::Fxaa,
            3 => Self::Taa,
            4 => Self::Fsr,
            5 => Self::Dlaa,
            _ => Self::Off,
        }
    }

    /// Bits per channel and red's bit offset in each packed display pixel.
    /// The FXAA buffers hold one u32 per pixel, so skip floating-point scRGB.
    pub(crate) fn fxaa_layout(self, format: i32) -> Option<[u32; 2]> {
        use crate::hdr_output::{FORMAT_A2B10, FORMAT_A2R10, FORMAT_BGRA8, FORMAT_RGBA8};

        if self == Self::Off {
            return None;
        }
        match format {
            FORMAT_RGBA8 => Some([8, 0]),
            FORMAT_BGRA8 => Some([8, 16]),
            FORMAT_A2B10 => Some([10, 0]),
            FORMAT_A2R10 => Some([10, 20]),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Antialias::{Fxaa, Off};
    use crate::hdr_output::{FORMAT_A2B10, FORMAT_A2R10, FORMAT_BGRA8, FORMAT_R16F, FORMAT_RGBA8};

    #[test]
    fn fxaa_uses_the_display_channels_and_skips_unsupported_pixels() {
        assert_eq!(Fxaa.fxaa_layout(FORMAT_A2B10), Some([10, 0]));
        assert_eq!(Fxaa.fxaa_layout(FORMAT_A2R10), Some([10, 20]));
        assert_eq!(Fxaa.fxaa_layout(FORMAT_RGBA8), Some([8, 0]));
        assert_eq!(Fxaa.fxaa_layout(FORMAT_BGRA8), Some([8, 16]));
        assert_eq!(Fxaa.fxaa_layout(FORMAT_R16F), None);
        assert_eq!(Fxaa.fxaa_layout(0), None);
        assert_eq!(Off.fxaa_layout(FORMAT_A2B10), None);
    }
}
