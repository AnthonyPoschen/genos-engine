//! Feature-by-feature comparison with a region's photo. Each feature is a
//! named box on a region's reference image; the mesh is rendered through
//! the region's camera and the same box cut from the render and the photo.
//! A feature scores by how far the strong edges of one crop lie from the
//! other's (in world millimetres both ways, averaged) and by the gaps of
//! the region's landmarks that fall inside the box.

use std::collections::BTreeMap;

use crate::views::{Overlay, Shading};
use crate::Mesh;

/// A named box `[left, top, right, bottom]` in a region's reference pixels.
#[derive(Clone, Debug)]
pub struct Feature {
    pub name: String,
    pub region: String,
    pub bbox: [f64; 4],
}

/// One feature's scores and its photo | mesh crop.
#[derive(Clone, Debug)]
pub struct FeatureScore {
    pub name: String,
    /// Mean distance from each crop's edges to the other's, in world units.
    pub edge_gap: f64,
    /// Landmark gaps inside the box, in world units, by landmark name.
    pub landmarks: BTreeMap<String, f64>,
    /// Photo crop beside the mesh crop: width, height, rgb.
    pub sheet: (usize, usize, Vec<u8>),
}

/// The share of a crop's pixels taken as its strong edges.
const EDGE_SHARE: f64 = 0.12;

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn index(x: f64) -> usize {
    if x.is_finite() && x > 0.0 { format!("{:.0}", x.floor()).parse().unwrap_or(0) } else { 0 }
}

/// Crop `[c0, r0, c1, r1)` of a square `size` rgb image.
fn crop(rgb: &[u8], size: usize, rect: [usize; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    for row in rect[1]..rect[3] {
        let start = (row * size + rect[0]) * 3;
        out.extend_from_slice(&rgb[start..start + (rect[2] - rect[0]) * 3]);
    }
    out
}

/// Pixels in the top [`EDGE_SHARE`] of the gradient magnitude.
fn edges(rgb: &[u8], w: usize, h: usize) -> Vec<bool> {
    let grey: Vec<f64> = rgb.chunks(3).map(|p| f64::from(p[0]) * 0.3 + f64::from(p[1]) * 0.59 + f64::from(p[2]) * 0.11).collect();
    let mut mag = vec![0.0; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let g = |dx: usize, dy: usize| grey[(y + dy - 1) * w + x + dx - 1];
            let gx = g(2, 0) + 2.0 * g(2, 1) + g(2, 2) - g(0, 0) - 2.0 * g(0, 1) - g(0, 2);
            let gy = g(0, 2) + 2.0 * g(1, 2) + g(2, 2) - g(0, 0) - 2.0 * g(1, 0) - g(2, 0);
            mag[y * w + x] = gx.hypot(gy);
        }
    }
    let mut sorted: Vec<f64> = mag.iter().copied().filter(|m| *m > 0.0).collect();
    sorted.sort_by(f64::total_cmp);
    let Some(cut) = sorted.get(index(count(sorted.len()) * (1.0 - EDGE_SHARE))).copied() else {
        return vec![false; w * h];
    };
    mag.iter().map(|m| *m > 0.0 && *m >= cut).collect()
}

/// Distance in pixels from every pixel to the nearest set one (two-pass
/// chamfer, 1 and √2 steps).
fn distance(set: &[bool], w: usize, h: usize) -> Vec<f64> {
    let far = count(w + h);
    let mut d: Vec<f64> = set.iter().map(|s| if *s { 0.0 } else { far }).collect();
    let diag = std::f64::consts::SQRT_2;
    for y in 0..h {
        for x in 0..w {
            let mut best = d[y * w + x];
            if x > 0 { best = best.min(d[y * w + x - 1] + 1.0); }
            if y > 0 {
                best = best.min(d[(y - 1) * w + x] + 1.0);
                if x > 0 { best = best.min(d[(y - 1) * w + x - 1] + diag); }
                if x + 1 < w { best = best.min(d[(y - 1) * w + x + 1] + diag); }
            }
            d[y * w + x] = best;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let mut best = d[y * w + x];
            if x + 1 < w { best = best.min(d[y * w + x + 1] + 1.0); }
            if y + 1 < h {
                best = best.min(d[(y + 1) * w + x] + 1.0);
                if x + 1 < w { best = best.min(d[(y + 1) * w + x + 1] + diag); }
                if x > 0 { best = best.min(d[(y + 1) * w + x - 1] + diag); }
            }
            d[y * w + x] = best;
        }
    }
    d
}

/// Mean distance from `a`'s set pixels to `b`'s.
fn one_way(a: &[bool], to_b: &[f64]) -> f64 {
    let (sum, n) = a.iter().zip(to_b).filter(|(s, _)| **s).fold((0.0, 0usize), |(s, n), (_, d)| (s + d, n + 1));
    if n == 0 { 0.0 } else { sum / count(n) }
}

impl Mesh {
    /// Score each feature against its region's photo at render `size`.
    ///
    /// # Errors
    /// An unknown region, one with no reference image, or a box outside it.
    pub fn feature_compare(&self, features: &[Feature], size: usize) -> Result<Vec<FeatureScore>, String> {
        let mut frames: BTreeMap<String, (Vec<u8>, Vec<u8>)> = BTreeMap::new();
        let mut out = Vec::new();
        for f in features {
            let region = self.regions.get(&f.region).ok_or_else(|| format!("no region {}", f.region))?;
            let path = region.reference.as_deref().ok_or("the region has no reference image")?;
            let dims = crate::trace::image_size(path)?;
            if !frames.contains_key(&f.region) {
                // Bare crops: no outline or landmark marks drawn on either.
                let mut bare = region.clone();
                bare.outline = None;
                bare.landmarks.clear();
                bare.marks.clear();
                let mesh = self.overlay_rgb(&bare, size, Shading::Matcap, Overlay::Blend(0.0), &[])?;
                let photo = self.overlay_rgb(&bare, size, Shading::Matcap, Overlay::Blend(1.0), &[])?;
                frames.insert(f.region.clone(), (mesh, photo));
            }
            let (mesh, photo) = &frames[&f.region];
            let one = crate::trace::pixel_to_view(region, dims, [f.bbox[0], f.bbox[1]]);
            let two = crate::trace::pixel_to_view(region, dims, [f.bbox[2], f.bbox[3]]);
            let half = count(size) / 2.0;
            let col = |v: f64| index(((v / region.radius + 1.0) * half).clamp(0.0, count(size)));
            let row = |v: f64| index(((1.0 - v / region.radius) * half).clamp(0.0, count(size)));
            let rect = [col(one[0].min(two[0])), row(one[1].max(two[1])), col(one[0].max(two[0])), row(one[1].min(two[1]))];
            let (w, h) = (rect[2].saturating_sub(rect[0]), rect[3].saturating_sub(rect[1]));
            if w < 8 || h < 8 {
                return Err(format!("feature {}: the box is outside the region's view or under 8 pixels", f.name));
            }
            let (rendered, shot) = (crop(mesh, size, rect), crop(photo, size, rect));
            let (em, ep) = (edges(&rendered, w, h), edges(&shot, w, h));
            let px = 2.0 * region.radius / count(size);
            let edge_gap = f64::midpoint(one_way(&ep, &distance(&em, w, h)), one_way(&em, &distance(&ep, w, h))) * px;
            let (lo, hi) = ([one[0].min(two[0]), one[1].min(two[1])], [one[0].max(two[0]), one[1].max(two[1])]);
            let landmarks = match self.reference_compare(region, 256, &[]) {
                Ok(c) => c
                    .landmarks
                    .iter()
                    .filter(|g| g.photo[0] >= lo[0] && g.photo[0] <= hi[0] && g.photo[1] >= lo[1] && g.photo[1] <= hi[1])
                    .map(|g| (g.name.clone(), g.offset()[0].hypot(g.offset()[1])))
                    .collect(),
                Err(_) => BTreeMap::new(),
            };
            let mut sheet = Vec::with_capacity((2 * w + 4) * h * 3);
            for r in 0..h {
                sheet.extend_from_slice(&shot[r * w * 3..(r + 1) * w * 3]);
                sheet.extend_from_slice(&[24; 12]);
                sheet.extend_from_slice(&rendered[r * w * 3..(r + 1) * w * 3]);
            }
            out.push(FeatureScore { name: f.name.clone(), edge_gap, landmarks, sheet: (2 * w + 4, h, sheet) });
        }
        Ok(out)
    }
}

/// Stack sheets top to bottom on a dark ground: width, height, rgb.
#[must_use]
pub fn stack(sheets: &[&(usize, usize, Vec<u8>)]) -> (usize, usize, Vec<u8>) {
    let w = sheets.iter().map(|s| s.0).max().unwrap_or(1);
    let mut rgb = Vec::new();
    for (sw, sh, data) in sheets {
        for r in 0..*sh {
            rgb.extend_from_slice(&data[r * sw * 3..(r + 1) * sw * 3]);
            rgb.extend(std::iter::repeat_n(24u8, (w - sw) * 3));
        }
        rgb.extend(std::iter::repeat_n(24u8, w * 3 * 6));
    }
    let h = rgb.len() / (w * 3);
    (w, h, rgb)
}
