use genos_character_outfit::filters::{gaussian, reflect};
use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{num, Vec3};
use std::f64::consts::PI;
pub struct Stats {
    pub coverage: Vec<f64>,
    pub blob: Vec<f64>,
    pub density: Vec<f64>,
    pub orientation: f64,
}
pub fn classify(p: Vec3, palette: &[Vec3], light: f64) -> usize {
    let mut best = f64::INFINITY;
    let mut class = 0;
    for (i, &c) in palette.iter().enumerate() {
        let d = ((p - c) * Vec3::new(light, 1., 1.)).length_squared();
        if d < best {
            best = d;
            class = i;
        }
    }
    class
}
fn mode(classes: &[usize], width: usize, n: usize) -> Vec<usize> {
    let h = classes.len() / width;
    let mut scores = vec![-1.; classes.len()];
    let mut out = vec![0; classes.len()];
    for k in 0..n {
        let mut first = vec![0.; classes.len()];
        for (i, v) in first.iter_mut().enumerate() {
            let y = i / width;
            let x = i % width;
            *v = num([y.saturating_sub(1), y, (y + 1).min(h - 1)]
                .iter()
                .filter(|&&j| classes[j * width + x] == k)
                .count())
                / 3.;
        }
        for row in 0..h {
            let base = row * width;
            let mut sum = first[base] + first[base] + first[base + 1];
            for x in 0..width {
                let i = base + x;
                if x > 0 {
                    sum += first[base + (x + 1).min(width - 1)] - first[base + x.saturating_sub(2)];
                }
                if sum / 3. > scores[i] {
                    scores[i] = sum / 3.;
                    out[i] = k;
                }
            }
        }
    }
    out
}
fn distance(mask: &[bool], width: usize, outside: bool) -> Vec<usize> {
    let height = mask.len() / width;
    let mut dist = vec![width + height; mask.len()];
    for (i, &set) in mask.iter().enumerate() {
        if set {
            dist[i] = 0;
            continue;
        }
        if outside
            && (i < width || i % width == 0 || i % width == width - 1 || i >= mask.len() - width)
        {
            dist[i] = 1;
        }
        if i >= width {
            dist[i] = dist[i].min(dist[i - width] + 1);
        }
        if i % width > 0 {
            dist[i] = dist[i].min(dist[i - 1] + 1);
        }
    }
    for i in (0..mask.len()).rev() {
        if i + width < mask.len() {
            dist[i] = dist[i].min(dist[i + width] + 1);
        }
        if i % width + 1 < width {
            dist[i] = dist[i].min(dist[i + 1] + 1);
        }
    }
    dist
}
fn width(mask: &[bool], w: usize, scale: f64, area: usize) -> f64 {
    let h = mask.len() / w;
    let pad = 80.min(w - 1).min(h - 1);
    let stride = w + pad * 2;
    let mirror = |i: usize, n: usize| {
        let x = i.abs_diff(pad);
        if x >= n {
            2 * n - 2 - x
        } else {
            x
        }
    };
    let background: Vec<_> = (0..(h + 2 * pad) * stride)
        .map(|i| !mask[mirror(i / stride, h) * w + mirror(i % stride, w)])
        .collect();
    let depths = distance(&background, stride, true);
    let (mut low, mut high) = (1, 80);
    while low < high {
        let r = usize::midpoint(low, high);
        let erosion: Vec<_> = depths.iter().map(|&d| d > r).collect();
        let dilation = distance(&erosion, stride, false);
        let left = (0..mask.len())
            .filter(|&i| dilation[(pad + i / w) * stride + pad + i % w] <= r)
            .count();
        if left * 2 < area {
            high = r;
        } else {
            low = r + 1;
        }
    }
    num(low * 2 + 1) / scale
}
fn components(mut mask: Vec<bool>, width: usize, scale: f64) -> usize {
    let mut count = 0;
    let h = mask.len() / width;
    for i in 0..mask.len() {
        if !mask[i] {
            continue;
        }
        mask[i] = false;
        let mut stack = vec![i];
        let mut area = 0;
        while let Some(k) = stack.pop() {
            area += 1;
            let x = k % width;
            let y = k / width;
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let j = yy * width + xx;
                    if mask[j] {
                        mask[j] = false;
                        stack.push(j);
                    }
                }
            }
        }
        if 2. * (num(area) / PI).sqrt() / scale >= 0.4 {
            count += 1;
        }
    }
    count
}
fn orientation(lum: Vec<f64>, w: usize, scale: f64) -> f64 {
    let data = gaussian(lum, w, 0.25 * scale);
    let h = data.len() / w;
    let (mut gx, mut gy) = (0., 0.);
    for i in 0..data.len() {
        let get = |x, y| data[reflect(i / w, y, 1, h) * w + reflect(i % w, x, 1, w)];
        let mut dx = 0.;
        let mut dy = 0.;
        for (k, f) in [1., 2., 1.].iter().enumerate() {
            dx += f * (get(2, k) - get(0, k));
            dy += f * (get(k, 2) - get(k, 0));
        }
        gx += dx * dx;
        gy += dy * dy;
    }
    (gx - gy) / (gx + gy).max(1e-9)
}
pub fn measure(
    classes: &[usize],
    w: usize,
    palette: &[Vec3],
    colors: &[[u8; 3]],
    scale: f64,
) -> (Stats, Sheet) {
    let filtered = mode(classes, w, palette.len());
    let mut stats = Stats {
        coverage: vec![],
        blob: vec![],
        density: vec![],
        orientation: orientation(filtered.iter().map(|&k| palette[k].x).collect(), w, scale),
    };
    for k in 0..palette.len() {
        let mask: Vec<_> = filtered.iter().map(|&v| v == k).collect();
        let area = mask.iter().filter(|&&p| p).count();
        stats.coverage.push(num(area) / num(mask.len()));
        stats.blob.push(if area == 0 {
            0.
        } else {
            width(&mask, w, scale, area)
        });
        stats
            .density
            .push(num(components(mask, w, scale)) * scale * scale * 100. / num(filtered.len()));
    }
    let sheet = Sheet {
        width: w,
        height: filtered.len() / w,
        rgb: filtered.iter().flat_map(|&i| colors[i]).collect(),
    };
    (stats, sheet)
}
