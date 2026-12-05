//! Feature-by-feature comparison with a region's photo. Each feature is a
//! named box on a region's reference image; the mesh is rendered through
//! the region's camera and the same box cut from the render and the photo.
//! A feature scores by how far the strong edges of one crop lie from the
//! other's (in world millimetres both ways, averaged) and by the gaps of
//! the region's landmarks that fall inside the box.
//!
//! Edges alone barely notice a feature's shape (a round eye and an almond
//! one both put edges near the same places), so each feature also compares
//! its **recess masks**: on the mesh, pixels sunk more than
//! [`RECESS_DEPTH`] (of the region radius) below a closing of the depth map (a lid fissure, the
//! mouth line, a nostril); on the photo, pixels darker than a closing of
//! the luminance by the crop's Otsu cut (the same thin dark features).
//! Both closings use a window [`RECESS_REACH`] (of the region radius) wide. The masks score by
//! overlap (intersection over union) and by their centroid shift and 2σ width and height.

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
    /// The recess masks: overlap, centroid shift (world units), and each
    /// mask's 2σ [width, height] (world units), photo then mesh.
    pub recess: Recess,
    /// Photo crop beside the mesh crop, then both with their recess masks
    /// tinted: width, height, rgb.
    pub sheet: (usize, usize, Vec<u8>),
}

/// Recess-mask comparison of one feature.
#[derive(Clone, Debug, Default)]
pub struct Recess {
    pub iou: f64,
    pub shift: f64,
    pub photo_size: [f64; 2],
    pub mesh_size: [f64; 2],
    /// Mean distance from each mask's pixels to the other's, both ways.
    pub chamfer: f64,
}

impl Recess {
    /// One number to rank by, world units: centroid shift, the width and
    /// height mismatch and twice the mask chamfer, scaled up by how little
    /// the masks overlap.
    #[must_use]
    pub fn score(&self) -> f64 {
        let size = (self.photo_size[0] - self.mesh_size[0]).abs() + (self.photo_size[1] - self.mesh_size[1]).abs();
        (self.shift + size + 2.0 * self.chamfer) * (2.0 - self.iou)
    }
}

/// A mesh pixel this far below the depth closing is a recess, as a share
/// of the region radius (0.8 mm on a 160 mm head region).
pub const RECESS_DEPTH: f64 = 0.005;
/// The closing window as a share of the region radius (4 mm on a head):
/// wider than a fissure or lip line.
pub const RECESS_REACH: f64 = 0.025;

/// Max (or min) over a (2k+1)² window, separably.
fn window(v: &[f64], w: usize, h: usize, k: usize, max: bool) -> Vec<f64> {
    let pick = |a: f64, b: f64| if max { a.max(b) } else { a.min(b) };
    let mut rows = v.to_vec();
    for y in 0..h {
        for x in 0..w {
            let (lo, hi) = (x.saturating_sub(k), (x + k).min(w - 1));
            rows[y * w + x] = (lo..=hi).map(|i| v[y * w + i]).reduce(pick).unwrap_or(0.0);
        }
    }
    let mut out = rows.clone();
    for y in 0..h {
        let (lo, hi) = (y.saturating_sub(k), (y + k).min(h - 1));
        for x in 0..w {
            out[y * w + x] = (lo..=hi).map(|j| rows[j * w + x]).reduce(pick).unwrap_or(0.0);
        }
    }
    out
}

/// How far each value sits below the closing (max then min filter).
fn below_closing(v: &[f64], w: usize, h: usize, k: usize) -> Vec<f64> {
    let closed = window(&window(v, w, h, k, true), w, h, k, false);
    closed.iter().zip(v).map(|(c, x)| c - x).collect()
}

/// Otsu's cut of values in 0..=255.
fn otsu(v: &[f64]) -> f64 {
    let mut hist = [0.0_f64; 256];
    for x in v {
        hist[index(x.clamp(0.0, 255.0))] += 1.0;
    }
    let total: f64 = hist.iter().sum();
    let mean: f64 = hist.iter().enumerate().map(|(i, n)| count(i) * n).sum::<f64>() / total.max(1.0);
    let (mut weight, mut sum, mut best, mut cut) = (0.0, 0.0, -1.0, 0.0);
    for (i, n) in hist.iter().enumerate() {
        weight += n / total.max(1.0);
        sum += count(i) * n / total.max(1.0);
        if weight <= 0.0 || weight >= 1.0 {
            continue;
        }
        let between = (mean * weight - sum).powi(2) / (weight * (1.0 - weight));
        if between > best {
            best = between;
            cut = count(i);
        }
    }
    cut
}

/// Centroid and 2σ [width, height] of a mask, in pixels.
fn moments(mask: &[bool], w: usize) -> Option<([f64; 2], [f64; 2])> {
    let pts: Vec<[f64; 2]> = mask.iter().enumerate().filter(|(_, m)| **m).map(|(i, _)| [count(i % w), count(i / w)]).collect();
    if pts.len() < 3 {
        return None;
    }
    let n = count(pts.len());
    let c = [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n];
    let var = |k: usize| (pts.iter().map(|p| (p[k] - c[k]).powi(2)).sum::<f64>() / n).sqrt() * 2.0;
    Some((c, [var(0), var(1)]))
}

/// Whole-frame recess fields: the photo's darkness below its closing, the
/// mesh's depth below its closing, and the pixels within the closing's
/// reach of the background (left out of both masks: a silhouette sinks
/// under any closing that reaches past it).
struct Fields {
    dark: Vec<f64>,
    sunk: Vec<f64>,
    edge: Vec<bool>,
}

fn fields(photo: &[u8], depth: &[f64], size: usize, radius: f64) -> Fields {
    let px = 2.0 * radius / count(size);
    let k = index(RECESS_REACH * radius / px).max(1);
    let lum: Vec<f64> = photo.chunks(3).map(|p| f64::from(p[0]) * 0.3 + f64::from(p[1]) * 0.59 + f64::from(p[2]) * 0.11).collect();
    let floor = depth.iter().copied().filter(|d| d.is_finite()).fold(f64::INFINITY, f64::min);
    let height: Vec<f64> = depth.iter().map(|d| if d.is_finite() { *d } else { floor }).collect();
    let open: Vec<f64> = depth.iter().map(|d| if d.is_finite() { 0.0 } else { 1.0 }).collect();
    Fields {
        dark: below_closing(&lum, size, size, k),
        sunk: below_closing(&height, size, size, k),
        edge: window(&open, size, size, k, true).iter().map(|e| *e > 0.5).collect(),
    }
}

/// Compare the photo's thin dark features with the mesh's recesses inside
/// one crop (`rect` of a `size` frame).
fn recess(f: &Fields, size: usize, rect: [usize; 4], radius: f64) -> (Recess, Vec<bool>, Vec<bool>) {
    let px = 2.0 * radius / count(size);
    let w = rect[2] - rect[0];
    let at: Vec<usize> = (rect[1]..rect[3]).flat_map(|r| (rect[0]..rect[2]).map(move |c| r * size + c)).collect();
    let inside: Vec<f64> = at.iter().filter(|i| !f.edge[**i]).map(|i| f.dark[*i]).collect();
    let cut = otsu(&inside).max(12.0);
    let photo: Vec<bool> = at.iter().map(|i| !f.edge[*i] && f.dark[*i] > cut).collect();
    let mesh: Vec<bool> = at.iter().map(|i| !f.edge[*i] && f.sunk[*i] > RECESS_DEPTH * radius).collect();
    let both = photo.iter().zip(&mesh).filter(|(a, b)| **a && **b).count();
    let either = photo.iter().zip(&mesh).filter(|(a, b)| **a || **b).count();
    let iou = if either == 0 { 1.0 } else { count(both) / count(either) };
    let diag = count(w).hypot(count(rect[3] - rect[1]));
    let (shift, photo_size, mesh_size) = match (moments(&photo, w), moments(&mesh, w)) {
        (Some((a, sa)), Some((b, sb))) => ((a[0] - b[0]).hypot(a[1] - b[1]) * px, sa.map(|x| x * px), sb.map(|x| x * px)),
        (Some((_, sa)), None) => (diag * px * 0.5, sa.map(|x| x * px), [0.0; 2]),
        (None, Some((_, sb))) => (diag * px * 0.5, [0.0; 2], sb.map(|x| x * px)),
        (None, None) => (0.0, [0.0; 2], [0.0; 2]),
    };
    let h = rect[3] - rect[1];
    let chamfer = f64::midpoint(one_way(&photo, &distance(&mesh, w, h)), one_way(&mesh, &distance(&photo, w, h))) * px;
    (Recess { iou, shift, photo_size, mesh_size, chamfer }, photo, mesh)
}

fn tint(rgb: &[u8], mask: &[bool]) -> Vec<u8> {
    rgb.chunks(3)
        .zip(mask)
        .flat_map(|(p, m)| if *m { [255, p[1] / 3, p[2] / 3] } else { [p[0], p[1], p[2]] })
        .collect()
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
        let mut frames: BTreeMap<String, (Vec<u8>, Vec<u8>, Fields)> = BTreeMap::new();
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
                let shaded = self.render_shaded(&crate::views::region_camera(&bare), size, Shading::Matcap).shaded;
                let depth = shaded.depth.iter().zip(&shaded.covered).map(|(d, c)| if *c { *d } else { f64::NEG_INFINITY }).collect();
                let depth: Vec<f64> = depth;
                let found = fields(&photo, &depth, size, region.radius);
                frames.insert(f.region.clone(), (mesh, photo, found));
            }
            let (mesh, photo, found) = &frames[&f.region];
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
            let (recess, photo_mask, mesh_mask) = recess(found, size, rect, region.radius);
            let (shot_tint, mesh_tint) = (tint(&shot, &photo_mask), tint(&rendered, &mesh_mask));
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
            let mut sheet = Vec::with_capacity((4 * w + 12) * h * 3);
            for r in 0..h {
                for (k, panel) in [&shot, &rendered, &shot_tint, &mesh_tint].into_iter().enumerate() {
                    if k > 0 {
                        sheet.extend_from_slice(&[24; 12]);
                    }
                    sheet.extend_from_slice(&panel[r * w * 3..(r + 1) * w * 3]);
                }
            }
            out.push(FeatureScore { name: f.name.clone(), edge_gap, landmarks, recess, sheet: (4 * w + 12, h, sheet) });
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
