use crate::Result;
use std::{fs, path::Path};

pub struct Image {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}
fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / count(v.len())
}

impl Image {
    pub fn read(path: &Path) -> Result<Self> {
        let data = fs::read(path)?;
        let (width, height, rgb) = if data.starts_with(b"P6\n") {
            let mut parts = data[3..].splitn(2, |b| *b == b'\n');
            let header = std::str::from_utf8(parts.next().ok_or("no PPM header")?)?;
            let mut fields = header.split_whitespace();
            let w = fields.next().ok_or("missing width")?.parse()?;
            let h = fields.next().ok_or("missing height")?.parse()?;
            if fields.next() != Some("255") {
                return Err("ppm depth must be 255".into());
            }
            (w, h, parts.next().ok_or("ppm pixels are short")?.to_vec())
        } else {
            let mut reader = png::Decoder::new(data.as_slice()).read_info()?;
            let info = reader.info();
            if info.bit_depth != png::BitDepth::Eight
                || info.interlaced
                || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
            {
                return Err("png must be 8-bit rgb or rgba, not interlaced".into());
            }
            let mut bytes = vec![0; reader.output_buffer_size()];
            let frame = reader.next_frame(&mut bytes)?;
            let rgb = bytes
                .chunks_exact(frame.color_type.samples())
                .flat_map(|c| c[..3].iter().copied())
                .collect();
            (
                usize::try_from(frame.width)?,
                usize::try_from(frame.height)?,
                rgb,
            )
        };
        if width == 0
            || height == 0
            || width.checked_mul(height).and_then(|n| n.checked_mul(3)) != Some(rgb.len())
        {
            return Err("invalid image dimensions".into());
        }
        Ok(Self { width, height, rgb })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut encoder = png::Encoder::new(
            fs::File::create(path)?,
            u32::try_from(self.width)?,
            u32::try_from(self.height)?,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header()?.write_image_data(&self.rgb)?;
        Ok(())
    }

    fn blurred(&self, y: &[f64]) -> Vec<f64> {
        let w = self.width;
        let mut result = Vec::with_capacity(y.len());
        for row in 0..self.height {
            for x in 0..w {
                let mut total = 0.;
                let mut n = 0.;
                for r in row.saturating_sub(2)..(row + 3).min(self.height) {
                    for col in x.saturating_sub(2)..(x + 3).min(w) {
                        total += y[r * w + col];
                        n += 1.;
                    }
                }
                result.push(total / n);
            }
        }
        result
    }

    fn edges(&self, luma: &[f64]) -> Vec<f64> {
        let (w, h) = (self.width, self.height);
        if w < 3 || h < 3 {
            return vec![0.; luma.len()];
        }
        (0..luma.len())
            .map(|i| {
                let (x, row) = (i % w, i / w);
                let (left, right, top, bottom) = (
                    x.saturating_sub(1),
                    (x + 1).min(w - 1),
                    row.saturating_sub(1),
                    (row + 1).min(h - 1),
                );
                let gx = -luma[top * w + left] + luma[top * w + right] - 2. * luma[row * w + left]
                    + 2. * luma[row * w + right]
                    - luma[bottom * w + left]
                    + luma[bottom * w + right];
                let gy = -luma[top * w + left] - 2. * luma[top * w + x] - luma[top * w + right]
                    + luma[bottom * w + left]
                    + 2. * luma[bottom * w + x]
                    + luma[bottom * w + right];
                (gx * gx + gy * gy).sqrt()
            })
            .collect()
    }

    fn gaussian(&self, src: &[f64], radius: i32, sigma: f64) -> Vec<f64> {
        let mut kernel: Vec<_> = (-radius..=radius)
            .map(|i| (-0.5 * (f64::from(i) / sigma).powi(2)).exp())
            .collect();
        let total = kernel.iter().sum::<f64>();
        for v in &mut kernel {
            *v /= total;
        }
        let pass = |plane: &[f64], step: usize, span: usize| {
            (0..plane.len())
                .map(|i| {
                    let x = i / step % span;
                    kernel
                        .iter()
                        .enumerate()
                        .map(|(k, weight)| {
                            let p = (x + k).saturating_sub(kernel.len() / 2).min(span - 1);
                            plane[i - x * step + p * step] * weight
                        })
                        .sum::<f64>()
                })
                .collect::<Vec<_>>()
        };
        pass(&pass(src, 1, self.width), self.width, self.height)
    }

    fn planes(&self) -> [Vec<f64>; 5] {
        let mut y = vec![];
        let mut cx = vec![];
        let mut cy = vec![];
        for rgb in self.rgb.as_chunks::<3>().0 {
            let (r, g, b) = (
                f64::from(rgb[0]) / 255.,
                f64::from(rgb[1]) / 255.,
                f64::from(rgb[2]) / 255.,
            );
            y.push(0.2126 * r + 0.7152 * g + 0.0722 * b);
            cx.push(0.5 * (r - g));
            cy.push(0.5 * (r.midpoint(g) - b));
        }
        [
            self.gaussian(&y, 9, 0.04 * 67.),
            self.gaussian(&cx, 31, 0.15 * 67.),
            self.gaussian(&cy, 31, 0.15 * 67.),
            self.edges(&y),
            self.blurred(&y),
        ]
    }

    pub fn compare(&self, other: &Self, diff: Option<&Path>) -> Result<[f64; 3]> {
        if (self.width, self.height) != (other.width, other.height) {
            return Err("pictures differ in size".into());
        }
        let mut delta: Vec<_> = self
            .rgb
            .iter()
            .zip(&other.rgb)
            .map(|(a, b)| a.abs_diff(*b))
            .collect();
        let error = delta.iter().map(|&d| f64::from(d) / 255.).sum::<f64>() / count(delta.len());
        if let Some(path) = diff {
            let peak = u32::from(delta.iter().copied().max().unwrap_or_default().max(1));
            for sample in &mut delta {
                let n = u32::from(*sample) * 255;
                let q = n / peak;
                let r = n % peak;
                *sample =
                    u8::try_from(q + u32::from(r * 2 > peak || (r * 2 == peak && q % 2 == 1)))?;
            }
            Self {
                width: self.width,
                height: self.height,
                rgb: delta,
            }
            .save(path)?;
        }
        let [y, cx, cy, edges, blur] = self.planes();
        let [yy, xx, zz, other_edges, other_blur] = other.planes();
        let floor = (mean(&blur) * 0.25).max(0.02);
        let mut flip = 0.;
        let mut rel = 0.;
        for i in 0..y.len() {
            let color = 1.
                - (-(((yy[i] - y[i]) / 0.2).powi(2)
                    + ((xx[i] - cx[i]) / 0.1).powi(2)
                    + ((zz[i] - cy[i]) / 0.1).powi(2))
                .sqrt())
                .exp();
            let feature = (other_edges[i] - edges[i]).abs() / (other_edges[i].max(edges[i]) + 0.05);
            flip += color.powf(1. - feature.clamp(0., 1.)).clamp(0., 1.);
            rel += (other_blur[i] - blur[i]).abs() / blur[i].max(floor);
        }
        Ok([error, flip / count(y.len()), rel / count(y.len())])
    }
}
