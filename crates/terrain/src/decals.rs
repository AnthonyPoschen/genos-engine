//! Bake ordered surface markings into the receiver's XZ albedo tile.
use genos_load::Image;
use genos_math::floor_i32;

pub enum Paint<'a> {
    Color([u8; 4]),
    Image(&'a Image),
}

pub struct Decal<'a> {
    pub center: [f64; 2],
    pub size: [f64; 2],
    /// Radians from +X toward +Z.
    pub yaw: f64,
    pub paint: Paint<'a>,
}

pub struct Tile {
    size: [u32; 2],
    origin: [f64; 2],
    step: [f64; 2],
    pixels: Vec<u8>,
}

fn positive(values: [f64; 2]) -> bool {
    values.into_iter().all(|v| v.is_finite() && v > 0.)
}

fn validate(image: &Image) -> Result<(), String> {
    let count = u64::from(image.width) * u64::from(image.height);
    if count == 0 || count > 16_777_216 || usize::try_from(count * 4) != Ok(image.pixels.len()) {
        return Err("expected RGBA8 image with 1 to 16777216 pixels".into());
    }
    Ok(())
}

fn index(value: f64, limit: u32) -> u32 {
    u32::try_from(floor_i32(value))
        .unwrap_or_default()
        .min(limit)
}

fn sample(image: &Image, u: f64, v: f64) -> [u8; 4] {
    let x = index(u * f64::from(image.width), image.width - 1);
    let y = index(v * f64::from(image.height), image.height - 1);
    image.pixel(x, y).unwrap_or_default()
}

impl Tile {
    /// Start an opaque sRGB tile, with a repeating base anchored at world zero.
    ///
    /// # Errors
    /// Returns an error for an invalid image, extent or resolution.
    pub fn new(
        base: &Image,
        repeat: [f64; 2],
        bounds: [f64; 4],
        size: [u32; 2],
    ) -> Result<Self, String> {
        validate(base)?;
        let [width, height] = size;
        let count = u64::from(width) * u64::from(height);
        if count == 0 || count > 16_777_216 {
            return Err("expected 1 to 16777216 output pixels".into());
        }
        let [left, top, right, bottom] = bounds;
        let step = [
            (right - left) / f64::from(width),
            (bottom - top) / f64::from(height),
        ];
        if !positive(repeat) || !positive(step) {
            return Err("expected increasing finite bounds and positive repeat".into());
        }
        let mut pixels = Vec::with_capacity(usize::try_from(count * 3).map_err(|e| e.to_string())?);
        let columns: Vec<_> = (0..width)
            .map(|x| ((left + (f64::from(x) + 0.5) * step[0]) / repeat[0]).rem_euclid(1.))
            .collect();
        for y in 0..height {
            let v = ((top + (f64::from(y) + 0.5) * step[1]) / repeat[1]).rem_euclid(1.);
            for &u in &columns {
                pixels.extend_from_slice(&sample(base, u, v)[..3]);
            }
        }
        Ok(Self {
            size,
            origin: [left, top],
            step,
            pixels,
        })
    }

    #[must_use]
    pub fn rgb(&self) -> &[u8] {
        &self.pixels
    }

    /// Composite one rotated stamp in metres. Sample 16 points per texel
    /// inside its clipped bounds, accumulating premultiplied colour.
    ///
    /// # Errors
    /// Rejects malformed images, nonfinite transforms and empty stamps.
    pub fn stamp(&mut self, decal: &Decal<'_>) -> Result<(), String> {
        if !positive(decal.size)
            || !decal.center.into_iter().all(f64::is_finite)
            || !decal.yaw.is_finite()
        {
            return Err("expected positive decal size and finite center and yaw".into());
        }
        if let Paint::Image(image) = decal.paint {
            validate(image)?;
        }
        let (sin, cos) = decal.yaw.sin_cos();
        let [width, depth] = decal.size;
        let range = |axis: usize, span: f64| {
            let center = decal.center[axis] - self.origin[axis];
            let pixel = self.step[axis];
            index((center - span / 2.) / pixel, self.size[axis])
                ..index(((center + span / 2.) / pixel).ceil(), self.size[axis])
        };
        let columns = range(0, cos.abs() * width + sin.abs() * depth);
        let rows = range(1, sin.abs() * width + cos.abs() * depth);
        for row in rows {
            for column in columns.clone() {
                let mut alpha = 0;
                let mut ink = [0; 3];
                for j in 0..4 {
                    let z = self.origin[1] - decal.center[1]
                        + (f64::from(row) + (f64::from(j) + 0.5) * 0.25) * self.step[1];
                    for i in 0..4 {
                        let x = self.origin[0] - decal.center[0]
                            + (f64::from(column) + (f64::from(i) + 0.5) * 0.25) * self.step[0];
                        let u = (cos * x + sin * z) / width + 0.5;
                        let v = (cos * z - sin * x) / depth + 0.5;
                        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                            continue;
                        }
                        let rgba = match decal.paint {
                            Paint::Color(color) => color,
                            Paint::Image(image) => sample(image, u, v),
                        };
                        let weight = u32::from(rgba[3]);
                        alpha += weight;
                        for (sum, c) in ink.iter_mut().zip(rgba) {
                            *sum += weight * u32::from(c);
                        }
                    }
                }
                let offset = usize::try_from((row * self.size[0] + column) * 3)
                    .map_err(|e| e.to_string())?;
                let full = 16 * 255;
                for (dst, sum) in self.pixels[offset..offset + 3].iter_mut().zip(ink) {
                    *dst = u8::try_from((sum + (full - alpha) * u32::from(*dst) + full / 2) / full)
                        .unwrap_or(255);
                }
            }
        }
        Ok(())
    }
}
