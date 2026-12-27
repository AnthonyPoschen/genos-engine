use genos_lighting_tools::{number, Result};
use std::{fs, path::Path};
pub fn rgb(word: u32) -> [f64; 3] {
    let scale = 2f64.powi(i32::try_from(word >> 27).unwrap_or_default() - 24);
    [0, 9, 18].map(|i| scale * f64::from((word >> i) & 511u32))
}
pub fn lum([r, g, b]: [f64; 3]) -> f64 {
    r * 0.2126 + g * 0.7152 + b * 0.0722
}
fn peak(values: &[f64]) -> f64 {
    let mut sorted: Vec<_> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return 1e-6;
    }
    sorted.sort_unstable_by(f64::total_cmp);
    let n = (sorted.len() - 1) * 199;
    let lo = sorted[n / 200];
    let hi = sorted[n.div_ceil(200)];
    (lo + (hi - lo) * number(n % 200) / 200.).max(1e-6)
}
fn code(v: f64) -> u8 {
    let scaled = (255. * v.clamp(0., 1.)).floor();
    if scaled <= 0. || !scaled.is_finite() {
        return 0;
    }
    let rounded = (scaled + 4_503_599_627_370_496.).to_bits();
    rounded.to_le_bytes()[0]
}
pub fn plot(
    path: &Path,
    width: usize,
    scale: usize,
    values: &[f64],
    heat: bool,
    hi: Option<f64>,
) -> Result {
    let high = hi.unwrap_or_else(|| peak(values));
    let mut pixels = Vec::with_capacity(values.len() * 3);
    for &v in values {
        let t = (v / high).clamp(0., 1.);
        if heat {
            pixels.extend([code(3. * t), code(3. * t - 1.), code(3. * t - 2.)]);
        } else {
            pixels.extend([code(t.powf(1. / 2.2)); 3]);
        }
    }
    save(path, width, scale, &pixels)
}
pub fn color(path: &Path, width: usize, values: &[f64]) -> Result {
    let high = peak(values);
    let pixels: Vec<_> = values
        .iter()
        .map(|v| code((v / high).clamp(0., 1.).powf(1. / 2.2)))
        .collect();
    save(path, width, 8, &pixels)
}
fn save(path: &Path, width: usize, scale: usize, pixels: &[u8]) -> Result {
    let mut rgb = vec![];
    for row in pixels.chunks_exact(3 * width) {
        let mut line = vec![];
        for p in row.as_chunks::<3>().0 {
            for _ in 0..scale {
                line.extend_from_slice(p);
            }
        }
        for _ in 0..scale {
            rgb.extend_from_slice(&line);
        }
    }
    let data = genos_load::encode_rgb(
        u32::try_from(width * scale)?,
        u32::try_from(pixels.len() / 3 / width * scale)?,
        &rgb,
    );
    fs::write(path, data)?;
    Ok(())
}
pub fn histogram(path: &Path, points: &[[f64; 2]]) -> Result {
    if points.is_empty() {
        return Ok(());
    }
    let bins = |axis: usize| {
        let min = points.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
        let max = points
            .iter()
            .map(|p| p[axis])
            .fold(f64::NEG_INFINITY, f64::max);
        let (lo, hi) = if max > min {
            (min, max)
        } else {
            (min - 0.5, max + 0.5)
        };
        (1..256)
            .map(|i| lo + (hi - lo) * f64::from(i) / 256.)
            .collect::<Vec<_>>()
    };
    let x = bins(0);
    let z = bins(1);
    let mut hist = vec![0f64; 256 * 256];
    for &[px, pz] in points {
        hist[x.partition_point(|&v| v <= px) + 256 * z.partition_point(|&v| v <= pz)] += 1.;
    }
    for v in &mut hist {
        *v = v.ln_1p();
    }
    plot(path, 256, 3, &hist, true, None)
}
