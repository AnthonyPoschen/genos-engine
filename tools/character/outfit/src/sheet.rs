use super::{fs, num, Path, Result};
use genos_meshkernel::bitmap_font::{draw_text, Style};
use num_traits::ToPrimitive;
pub struct Sheet {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}
fn weights(src: usize, dst: usize) -> Vec<Vec<(usize, f64)>> {
    let scale = num(src) / num(dst);
    let width = scale.max(1.);
    let sinc = |x: f64| {
        if x.abs() < 1e-9 {
            1.
        } else {
            let t = x * std::f64::consts::PI;
            t.sin() / t
        }
    };
    (0..dst)
        .map(|k| {
            let center = (num(k) + 0.5) * scale - 0.5;
            let lo = (center - 3. * width).ceil().to_usize().unwrap_or(0);
            let hi = (center + 3. * width)
                .floor()
                .to_usize()
                .unwrap_or(0)
                .min(src - 1);
            let mut row: Vec<_> = (lo..=hi)
                .map(|i| {
                    let d = (num(i) - center) / width;
                    (i, sinc(d) * sinc(d / 3.))
                })
                .collect();
            let total = row.iter().map(|(_, w)| w).sum::<f64>();
            for (_, w) in &mut row {
                *w /= total;
            }
            row
        })
        .collect()
}
impl Sheet {
    #[must_use]
    pub fn new(width: usize, height: usize, color: [u8; 3]) -> Self {
        Self {
            width,
            height,
            rgb: color.repeat(width * height),
        }
    }
    /// # Errors
    /// Unreadable or unsupported image.
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let im = genos_load::decode_image(&fs::read(path)?).map_err(|e| format!("{e:?}"))?;
        Ok(Self {
            width: usize::try_from(im.width)?,
            height: usize::try_from(im.height)?,
            rgb: im
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| p[..3].iter().copied())
                .collect(),
        })
    }
    /// # Errors
    /// Invalid crop.
    pub fn crop(&self, [x0, y0, x1, y1]: [usize; 4]) -> Result<Self> {
        if x1 > self.width || y1 > self.height || x0 >= x1 || y0 >= y1 {
            return Err("invalid image crop".into());
        }
        let mut rgb = vec![];
        for y in y0..y1 {
            rgb.extend_from_slice(&self.rgb[(y * self.width + x0) * 3..(y * self.width + x1) * 3]);
        }
        Ok(Self {
            width: x1 - x0,
            height: y1 - y0,
            rgb,
        })
    }
    /// Separable Lanczos filter, keeping fractional channels through both passes.
    pub fn paste(&mut self, src: &Self, [left, top]: [usize; 2], [w, h]: [usize; 2]) {
        let xs = weights(src.width, w);
        let ys = weights(src.height, h);
        let mut tmp = vec![0.; src.height * w * 3];
        for y in 0..src.height {
            for (x, row) in xs.iter().enumerate() {
                for c in 0..3 {
                    tmp[(y * w + x) * 3 + c] = row
                        .iter()
                        .map(|&(i, f)| f * f64::from(src.rgb[(y * src.width + i) * 3 + c]))
                        .sum::<f64>();
                }
            }
        }
        for (y, row) in ys.iter().enumerate() {
            for x in 0..w {
                for c in 0..3 {
                    let v = row
                        .iter()
                        .map(|&(i, f)| f * tmp[(i * w + x) * 3 + c])
                        .sum::<f64>();
                    self.rgb[((y + top) * self.width + x + left) * 3 + c] =
                        v.round().clamp(0., 255.).to_u8().unwrap_or(0);
                }
            }
        }
    }
    pub fn text(&mut self, at: [usize; 2], label: &str, colour: [u8; 3]) {
        draw_text(
            &mut self.rgb,
            self.width,
            self.height,
            at.map(|i| isize::try_from(i).unwrap_or_default()),
            label,
            Style {
                scale: 1,
                colour,
                backing: None,
            },
        );
    }
    /// # Errors
    /// Output path is unavailable or image too large.
    pub fn write(&self, path: impl AsRef<Path>) -> Result {
        fs::write(
            path,
            genos_load::encode_rgb(
                u32::try_from(self.width)?,
                u32::try_from(self.height)?,
                &self.rgb,
            ),
        )?;
        Ok(())
    }
}
