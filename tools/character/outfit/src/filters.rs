//! Image operations shared by fabric checks and texture baking.
use crate::{num, Vec3};
use num_traits::ToPrimitive;
#[must_use]
pub fn linear(c: Vec3) -> Vec3 {
    c.map(|x| {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    })
}
#[must_use]
pub fn bytes(c: Vec3) -> [u8; 3] {
    c.to_array().map(|x| {
        x.round_ties_even()
            .clamp(0., 255.)
            .to_u8()
            .unwrap_or_default()
    })
}
#[must_use]
pub fn srgb(c: Vec3) -> [u8; 3] {
    bytes(
        c.map(|x| {
            if x <= 0.003_130_8 {
                x * 12.92
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            }
        }) * 255.,
    )
}
#[must_use]
pub fn reflect(i: usize, plus: usize, minus: usize, n: usize) -> usize {
    let x = (i + plus + 2 * n - minus % (2 * n)) % (2 * n);
    if x >= n {
        2 * n - 1 - x
    } else {
        x
    }
}
#[must_use]
pub fn gaussian(mut data: Vec<f64>, width: usize, sigma: f64) -> Vec<f64> {
    if sigma <= 0. {
        return data;
    }
    let height = data.len() / width;
    let radius = (sigma * 4. + 0.5).to_usize().unwrap_or(0);
    let mut weights: Vec<_> = (0..=radius * 2)
        .map(|i| (-0.5 * (num(i.abs_diff(radius)) / sigma).powi(2)).exp())
        .collect();
    let sum = weights.iter().sum::<f64>();
    for w in &mut weights {
        *w /= sum;
    }
    for vertical in [true, false] {
        let mut next = vec![0.; data.len()];
        for (k, value) in next.iter_mut().enumerate() {
            let x = k % width;
            let y = k / width;
            for (i, w) in weights.iter().enumerate() {
                let j = if vertical {
                    reflect(y, i, radius, height) * width + x
                } else {
                    y * width + reflect(x, i, radius, width)
                };
                *value += data[j] * w;
            }
        }
        data = next;
    }
    data
}
/// Nearest marked texel. First find the nearest row in each column,
/// then the lower envelope of squared distances across each row.
#[must_use]
pub fn nearest_pixels(mask: &[bool], size: usize) -> Vec<usize> {
    let mut nearest = vec![usize::MAX; mask.len()];
    for x in 0..size {
        let mut above = usize::MAX;
        for y in 0..size {
            let i = y * size + x;
            if mask[i] {
                above = i;
            }
            nearest[i] = above;
        }
        let mut below = usize::MAX;
        for y in (0..size).rev() {
            let i = y * size + x;
            if mask[i] {
                below = i;
            }
            if below != usize::MAX && (nearest[i] == usize::MAX || below - i < i - nearest[i]) {
                nearest[i] = below;
            }
        }
    }
    for (y, row) in nearest.chunks_exact_mut(size).enumerate() {
        let mut candidates = Vec::<(usize, f64)>::new();
        let height =
            |index: usize| num(y.abs_diff(index / size)).powi(2) + num(index % size).powi(2);
        for &index in row.iter().filter(|&&i| i != usize::MAX) {
            let mut start = f64::NEG_INFINITY;
            while let Some(&(prev, lo)) = candidates.last() {
                start = (height(index) - height(prev)) / (2. * num(index % size - prev % size));
                if start > lo {
                    break;
                }
                candidates.pop();
            }
            if candidates.is_empty() {
                start = f64::NEG_INFINITY;
            }
            candidates.push((index, start));
        }
        if candidates.is_empty() {
            continue;
        }
        let mut j = 0;
        for (x, pixel) in row.iter_mut().enumerate() {
            while j + 1 < candidates.len() && candidates[j + 1].1 < num(x) {
                j += 1;
            }
            *pixel = candidates[j].0;
        }
    }
    nearest
}
