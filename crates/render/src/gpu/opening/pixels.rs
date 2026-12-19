use super::super::{copy_to_mapped, Gpu, Handle, Renderer, OUT_OF_DATE, SUBOPTIMAL};
use crate::hdr_output::{
    pack_f32, rec2020_from_rec709, FORMAT_A2B10, FORMAT_A2R10, FORMAT_BGRA8, FORMAT_R16F,
    FORMAT_RGBA8,
};
use genos_math::tonemap::{pq_st2084, GRAPHICS_WHITE_NITS};
use std::borrow::Cow;

impl Renderer {
    /// Present one opaque, tightly packed BGRA8 sRGB image, top row first.
    /// Use the current picture extent. This skips all world passes.
    pub fn present_pixels(&mut self, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if width == 0 || height == 0 || bytes != Some(bgra.len()) {
            return Err(format!(
                "invalid BGRA8 frame {width}x{height} with {} bytes",
                bgra.len()
            ));
        }
        if self.picture_extent() != (width, height) {
            return Err(format!(
                "BGRA8 frame {width}x{height} does not match surface {:?}",
                self.picture_extent()
            ));
        }
        let pixels = encode(self.gpu.format, bgra)?;
        self.gpu.bind_flight();
        let result = self.gpu.present_flat_frame(&[], Some(&pixels))?;
        if matches!(result, OUT_OF_DATE | SUBOPTIMAL) {
            self.gpu.recreate(width, height)?;
            (self.width, self.height) = self.picture_extent();
        }
        Ok(())
    }
}

impl Gpu {
    pub(super) fn stage_pixels(&mut self, bytes: &[u8]) -> Result<(Handle, u64), String> {
        let slot = self
            .stage_slot(self.cmd)
            .ok_or("pixel upload has no staging slot")?;
        let size = u64::try_from(bytes.len()).map_err(|_| "pixel upload size overflow")?;
        let (source, offset, mapped) = self.stage_reserve(slot, size)?;
        copy_to_mapped(mapped, bytes.as_ptr(), bytes.len());
        Ok((source, offset))
    }
}

fn encode(format: i32, bgra: &[u8]) -> Result<Cow<'_, [u8]>, String> {
    match format {
        FORMAT_BGRA8 => Ok(Cow::Borrowed(bgra)),
        FORMAT_RGBA8 => {
            let mut rgba = bgra.to_vec();
            for pixel in rgba.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            Ok(Cow::Owned(rgba))
        }
        FORMAT_R16F => {
            let codes = crate::gltf_draw::srgb_lut()
                .into_iter()
                .map(|linear| {
                    let value =
                        linear * pack_f32(crate::hdr_output::scrgb_code(GRAPHICS_WHITE_NITS));
                    let pair = crate::lighting_sh::pack_half_2x16(value, 0.);
                    u16::try_from(pair & 0xffff)
                        .unwrap_or_default()
                        .to_ne_bytes()
                })
                .collect::<Vec<_>>();
            let mut out = Vec::with_capacity(bgra.len() * 2);
            for &[b, g, r, _] in bgra.as_chunks::<4>().0 {
                for channel in [r, g, b] {
                    out.extend_from_slice(&codes[usize::from(channel)]);
                }
                out.extend_from_slice(&0x3c00u16.to_ne_bytes());
            }
            Ok(Cow::Owned(out))
        }
        FORMAT_A2B10 | FORMAT_A2R10 => {
            let linear = crate::gltf_draw::srgb_lut();
            let pq = pq_codes();
            let code = |v: f64| pq[usize::from(crate::pack::unorm16(pack_f32(v)))];
            let mut out = Vec::with_capacity(bgra.len());
            for &[b, g, r, _] in bgra.as_chunks::<4>().0 {
                let rgb = [r, g, b].map(|c| f64::from(linear[usize::from(c)]));
                let [r, g, b] = rec2020_from_rec709(rgb).map(code);
                let (high, low) = if format == FORMAT_A2B10 {
                    (b, r)
                } else {
                    (r, b)
                };
                out.extend_from_slice(&(3 << 30 | high << 20 | g << 10 | low).to_ne_bytes());
            }
            Ok(Cow::Owned(out))
        }
        _ => Err(format!("unsupported surface format {format} for BGRA8")),
    }
}

fn pq_codes() -> &'static [u32] {
    static CODES: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    CODES.get_or_init(|| {
        (0..=65535)
            .map(|i| {
                let pq = pq_st2084(f64::from(i) * GRAPHICS_WHITE_NITS / 65535.);
                let code = u32::from(crate::pack::unorm16(pack_f32(pq)));
                (code * 1023 + 32767) / 65535
            })
            .collect()
    })
}

#[test]
fn opaque_red_matches_each_surface_encoding() -> Result<(), String> {
    let red = [0, 0, 255, 255];
    assert_eq!(encode(FORMAT_BGRA8, &red)?.as_ref(), red);
    assert_eq!(encode(FORMAT_RGBA8, &red)?.as_ref(), [255, 0, 0, 255]);
    let scrgb = encode(FORMAT_R16F, &red)?;
    let rgba = crate::hdr_output::rgba_f32_from_rgba16f(&scrgb, 1);
    assert!((rgba[0] - 2.5375).abs() < 0.001);
    assert_eq!(&rgba[1..], &[0., 0., 1.]);
    for (format, high, low) in [(FORMAT_A2B10, 225, 545), (FORMAT_A2R10, 545, 225)] {
        let expected: u32 = 3 << 30 | high << 20 | 335 << 10 | low;
        assert_eq!(encode(format, &red)?.as_ref(), expected.to_ne_bytes());
    }
    Ok(())
}
