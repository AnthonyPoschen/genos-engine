//! Reference images: a front or side silhouette to align the mesh against
//! and score, so an agent can hill-climb toward the reference.
//!
//! Both silhouettes are normalised to figure height. The mesh's bounds and the
//! reference's foreground bounds are each scaled so the figure is one unit
//! tall, standing on `v = 0`, centred on `u = 0`. A window in those units
//! picks what to score: the whole figure, or a zoomed region such as the head.

use std::collections::BTreeMap;

use crate::Mesh;

/// Which way the camera looks at the figure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Looking along −Z: screen right is +X.
    Front,
    /// Looking along −X: screen right is −Z.
    Side,
}

impl View {
    /// # Errors
    /// A name other than `front` or `side`.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "front" => Ok(Self::Front),
            "side" => Ok(Self::Side),
            other => Err(format!("view is front or side, not {other}")),
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Side => "side",
        }
    }

    pub(crate) fn screen(self, p: [f64; 3]) -> [f64; 2] {
        match self {
            Self::Front => [p[0], p[1]],
            Self::Side => [-p[2], p[1]],
        }
    }
}

/// A reference silhouette, cropped tight to its foreground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub view: View,
    pub path: String,
    /// Where the image came from: `user`, a URL, or `generated: <brief>`.
    pub source: String,
    /// The licence it is used under, for example `user-supplied` or `CC0`.
    pub licence: String,
    pub width: usize,
    pub height: usize,
    /// Row-major, 1 where the figure is.
    pub cells: Vec<u8>,
    /// Brightness over the same crop, 0 to 255.
    pub luma: Vec<u8>,
}

/// How to cut a silhouette out of an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extract {
    /// `[x, y, width, height]` in pixels; `None` is the whole image.
    pub crop: Option<[usize; 4]>,
    /// Largest per-channel difference from the background colour (the crop's
    /// top-left pixel) that still counts as background.
    pub tolerance: u8,
    /// Erode then dilate this many pixels, to drop thin lines and dots.
    pub open: usize,
    pub mirror: bool,
}

impl Default for Extract {
    fn default() -> Self {
        Self {
            crop: None,
            tolerance: 24,
            open: 1,
            mirror: false,
        }
    }
}

/// What part of the normalised figure to score, and at what resolution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// `[u0, v0, u1, v1]`: figure-height units, `u` across, `v` up.
    pub rect: [f64; 4],
    /// Rows in the scoring grid; columns follow the window's aspect.
    pub rows: usize,
    /// Horizontal bands to report widths for.
    pub bands: usize,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            rect: [-0.75, -0.03, 0.75, 1.03],
            rows: 256,
            bands: 16,
        }
    }
}

/// One horizontal band of the window, top first.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    /// `v` range of the band, top then bottom.
    pub top: f64,
    pub bottom: f64,
    pub reference: usize,
    pub mesh: usize,
    /// In the reference, not the mesh: the mesh needs to grow here.
    pub missing: usize,
    /// In the mesh, not the reference: the mesh needs to shrink here.
    pub excess: usize,
    pub iou: f64,
}

/// A score of the mesh against one reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub iou: f64,
    pub width: usize,
    pub height: usize,
    pub bands: Vec<Band>,
    /// Per pixel: 0 neither, 1 reference only, 2 mesh only, 3 both.
    pub cells: Vec<u8>,
}

pub(crate) fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The pixel holding `value` in `0..cap`, or `None` outside.
pub(crate) fn cell(value: f64, cap: usize) -> Option<usize> {
    if !value.is_finite() || value < 0.0 || value >= count(cap) {
        return None;
    }
    let (mut lo, mut hi) = (0usize, cap);
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if count(mid) <= value {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

/// Cut the figure out of PNG or JPEG bytes.
///
/// # Errors
/// The image doesn't decode, the crop is outside it, or nothing differs from
/// the background.
pub fn extract(bytes: &[u8], options: Extract) -> Result<(usize, usize, Vec<u8>), String> {
    extract_with_luma(bytes, options).map(|(w, h, cells, _)| (w, h, cells))
}

/// As [`extract`], with the image's brightness (0 to 255) over the same crop.
///
/// # Errors
/// As [`extract`].
#[allow(clippy::type_complexity)]
pub fn extract_with_luma(
    bytes: &[u8],
    options: Extract,
) -> Result<(usize, usize, Vec<u8>, Vec<u8>), String> {
    let image = genos_load::decode_image(bytes).map_err(|e| format!("image: {e:?}"))?;
    let (iw, ih) = (
        usize::try_from(image.width).unwrap_or(0),
        usize::try_from(image.height).unwrap_or(0),
    );
    let [cx, cy, cw, ch] = options.crop.unwrap_or([0, 0, iw, ih]);
    if cw == 0 || ch == 0 || cx + cw > iw || cy + ch > ih {
        return Err(format!(
            "crop {cx},{cy} {cw}x{ch} is outside the {iw}x{ih} image"
        ));
    }
    let rgb = |x: usize, y: usize| {
        let i = ((cy + y) * iw + cx + x) * 4;
        [
            image.pixels.get(i).copied().unwrap_or(0),
            image.pixels.get(i + 1).copied().unwrap_or(0),
            image.pixels.get(i + 2).copied().unwrap_or(0),
        ]
    };
    let back = rgb(0, 0);
    let mut mask = vec![0u8; cw * ch];
    let mut bright = vec![0u8; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            let p = rgb(x, y);
            let far = (0..3).any(|k| p[k].abs_diff(back[k]) > options.tolerance);
            let sx = if options.mirror { cw - 1 - x } else { x };
            mask[y * cw + sx] = u8::from(far);
            let sum = u32::from(p[0]) * 3 + u32::from(p[1]) * 6 + u32::from(p[2]);
            bright[y * cw + sx] = u8::try_from(sum / 10).unwrap_or(u8::MAX);
        }
    }
    for _ in 0..options.open {
        mask = morph(&mask, cw, ch, false);
    }
    for _ in 0..options.open {
        mask = morph(&mask, cw, ch, true);
    }
    let mask = fill_holes(&largest_component(&mask, cw, ch), cw, ch);
    let (mut x0, mut y0, mut x1, mut y1) = (cw, ch, 0, 0);
    for y in 0..ch {
        for x in 0..cw {
            if mask[y * cw + x] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return Err("no foreground differs from the background colour".to_owned());
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut cells = Vec::with_capacity(w * h);
    let mut luma = Vec::with_capacity(w * h);
    for y in y0..y1 {
        cells.extend_from_slice(&mask[y * cw + x0..y * cw + x1]);
        luma.extend_from_slice(&bright[y * cw + x0..y * cw + x1]);
    }
    Ok((w, h, cells, luma))
}

/// One pass of 3×3 dilation (`grow`) or erosion; outside the image is empty.
pub(crate) fn morph(mask: &[u8], w: usize, h: usize, grow: bool) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut any = false;
            let mut all = true;
            for dy in 0..3usize {
                for dx in 0..3usize {
                    let on = x + dx >= 1
                        && y + dy >= 1
                        && x + dx - 1 < w
                        && y + dy - 1 < h
                        && mask[(y + dy - 1) * w + x + dx - 1] > 0;
                    any |= on;
                    all &= on;
                }
            }
            out[y * w + x] = u8::from(if grow { any } else { all });
        }
    }
    out
}

/// Keep the largest 8-connected region; ties go to the first in row order.
fn largest_component(mask: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut label = vec![0usize; width * height];
    let mut sizes = vec![0usize];
    for start in 0..width * height {
        if mask[start] == 0 || label[start] != 0 {
            continue;
        }
        let id = sizes.len();
        let mut size = 0;
        let mut stack = vec![start];
        label[start] = id;
        while let Some(i) = stack.pop() {
            size += 1;
            let (x, y) = (i % width, i / width);
            for dy in 0..3usize {
                for dx in 0..3usize {
                    if (dx, dy) == (1, 1) || x + dx < 1 || y + dy < 1 {
                        continue;
                    }
                    let (nx, ny) = (x + dx - 1, y + dy - 1);
                    if nx >= width || ny >= height {
                        continue;
                    }
                    let n = ny * width + nx;
                    if mask[n] > 0 && label[n] == 0 {
                        label[n] = id;
                        stack.push(n);
                    }
                }
            }
        }
        sizes.push(size);
    }
    let best = (1..sizes.len()).fold(0, |b, i| if sizes[i] > sizes[b] { i } else { b });
    label
        .iter()
        .map(|l| u8::from(best > 0 && *l == best))
        .collect()
}

/// Fill background enclosed by the figure: a silhouette has no holes that
/// don't reach the image border.
fn fill_holes(mask: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut outside = vec![false; width * height];
    let mut stack: Vec<usize> = (0..width * height)
        .filter(|&i| {
            let (x, y) = (i % width, i / width);
            mask[i] == 0 && (x == 0 || y == 0 || x + 1 == width || y + 1 == height)
        })
        .collect();
    for i in &stack {
        outside[*i] = true;
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % width, i / width);
        let mut near = Vec::with_capacity(4);
        if x > 0 {
            near.push(i - 1);
        }
        if x + 1 < width {
            near.push(i + 1);
        }
        if y > 0 {
            near.push(i - width);
        }
        if y + 1 < height {
            near.push(i + width);
        }
        for n in near {
            if mask[n] == 0 && !outside[n] {
                outside[n] = true;
                stack.push(n);
            }
        }
    }
    outside.iter().map(|o| u8::from(!o)).collect()
}

/// Grid columns and rows for a window, at least one each.
pub(crate) fn grid(window: &Window) -> (usize, usize) {
    let [u0, v0, u1, v1] = window.rect;
    let rows = window.rows.max(1);
    let aspect = ((u1 - u0) / (v1 - v0).max(1e-9)).max(1e-3);
    let cols = cell(count(rows) * aspect, usize::MAX >> 12)
        .unwrap_or(rows)
        .max(1);
    (cols, rows)
}

impl Reference {
    /// The reference silhouette resampled onto a window's grid.
    #[must_use]
    pub fn sample(&self, window: &Window) -> Vec<u8> {
        let (cols, rows) = grid(window);
        let [u0, v0, u1, v1] = window.rect;
        let unit = count(self.height);
        let centre = count(self.width) / 2.0;
        let mut out = vec![0u8; cols * rows];
        for r in 0..rows {
            let v = v1 - (count(r) + 0.5) / count(rows) * (v1 - v0);
            let Some(py) = cell((1.0 - v) * unit, self.height) else {
                continue;
            };
            for c in 0..cols {
                let u = u0 + (count(c) + 0.5) / count(cols) * (u1 - u0);
                if let Some(px) = cell(centre + u * unit, self.width) {
                    out[r * cols + c] = self.cells[py * self.width + px];
                }
            }
        }
        out
    }
}

impl Mesh {
    /// Load a reference silhouette from an image file under `name`.
    ///
    /// # Errors
    /// The file can't be read or holds no figure.
    pub fn set_reference(
        &mut self,
        name: &str,
        view: View,
        path: &str,
        provenance: (&str, &str),
        options: Extract,
    ) -> Result<&Reference, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
        let (width, height, cells, luma) = extract_with_luma(&bytes, options)?;
        let reference = Reference {
            view,
            path: path.to_owned(),
            source: provenance.0.to_owned(),
            licence: provenance.1.to_owned(),
            width,
            height,
            cells,
            luma,
        };
        self.references
            .insert(name.to_owned(), std::sync::Arc::new(reference));
        Ok(&self.references[name])
    }

    /// The mesh silhouette (of `part`, or everything) on a window's grid.
    ///
    /// # Errors
    /// An unknown part, or nothing to draw.
    pub fn silhouette(
        &self,
        view: View,
        part: Option<&str>,
        window: &Window,
    ) -> Result<Vec<u8>, String> {
        let faces: Vec<u64> = match part {
            Some(p) => self.part_faces(p)?,
            None => self.model.faces.keys().copied().collect(),
        };
        let mut used: BTreeMap<u64, [f64; 2]> = BTreeMap::new();
        for f in &faces {
            for v in &self.model.faces[f] {
                if let Some(p) = self.model.vertices.get(v) {
                    used.insert(*v, view.screen(*p));
                }
            }
        }
        if used.is_empty() {
            return Err("nothing to draw".to_owned());
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in used.values() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let unit = (hi[1] - lo[1]).max(1e-9);
        let mid = f64::midpoint(lo[0], hi[0]);
        let (cols, rows) = grid(window);
        let [u0, v0, u1, v1] = window.rect;
        let to_grid = |p: [f64; 2]| {
            let u = (p[0] - mid) / unit;
            let v = (p[1] - lo[1]) / unit;
            [
                (u - u0) / (u1 - u0) * count(cols),
                (v1 - v) / (v1 - v0) * count(rows),
            ]
        };
        let mut out = vec![0u8; cols * rows];
        for f in &faces {
            let pts: Vec<[f64; 2]> = self.model.faces[f]
                .iter()
                .filter_map(|v| used.get(v).map(|p| to_grid(*p)))
                .collect();
            for k in 1..pts.len().saturating_sub(1) {
                fill(&mut out, cols, rows, [pts[0], pts[k], pts[k + 1]]);
            }
        }
        Ok(out)
    }

    /// Score the mesh against the reference called `name`.
    ///
    /// # Errors
    /// An unknown reference or part.
    pub fn reference_score(
        &self,
        name: &str,
        part: Option<&str>,
        window: &Window,
    ) -> Result<Score, String> {
        let reference = self
            .references
            .get(name)
            .ok_or_else(|| format!("no reference called {name}"))?;
        let want = reference.sample(window);
        let have = self.silhouette(reference.view, part, window)?;
        let (cols, rows) = grid(window);
        let cells: Vec<u8> = want.iter().zip(&have).map(|(r, m)| r + 2 * m).collect();
        let bands_n = window.bands.clamp(1, rows);
        let [_, v0, _, v1] = window.rect;
        let mut bands = Vec::with_capacity(bands_n);
        for b in 0..bands_n {
            let (r0, r1) = (b * rows / bands_n, (b + 1) * rows / bands_n);
            let tally = |k: u8| {
                cells[r0 * cols..r1 * cols]
                    .iter()
                    .fold(0, |n, c| n + usize::from(*c == k))
            };
            let (only_ref, only_mesh, both) = (tally(1), tally(2), tally(3));
            let union = only_ref + only_mesh + both;
            bands.push(Band {
                top: v1 - count(r0) / count(rows) * (v1 - v0),
                bottom: v1 - count(r1) / count(rows) * (v1 - v0),
                reference: only_ref + both,
                mesh: only_mesh + both,
                missing: only_ref,
                excess: only_mesh,
                iou: if union == 0 {
                    1.0
                } else {
                    count(both) / count(union)
                },
            });
        }
        let both = cells.iter().fold(0, |n, c| n + usize::from(*c == 3));
        let union = cells.iter().filter(|c| **c > 0).count();
        Ok(Score {
            iou: if union == 0 {
                1.0
            } else {
                count(both) / count(union)
            },
            width: cols,
            height: rows,
            bands,
            cells,
        })
    }
}

/// Where a reference's landmarks sit, in figure heights from the feet.
#[derive(Clone, Debug, PartialEq)]
pub struct Landmarks {
    /// Width over height of the cropped figure.
    pub aspect: f64,
    /// The narrowest row between 0.75 and 0.97: the neck on a full figure,
    /// under the chin or nose on a head.
    pub neck: f64,
    /// The widest row above 0.5.
    pub widest_upper: f64,
    /// The widest row below 0.5.
    pub widest_lower: f64,
}

impl Reference {
    /// Landmark heights, to check that views of one subject agree.
    #[must_use]
    pub fn landmarks(&self) -> Landmarks {
        let rows = self.height.max(1);
        let widths: Vec<usize> = (0..rows)
            .map(|r| {
                self.cells[r * self.width..(r + 1) * self.width]
                    .iter()
                    .fold(0, |n, c| n + usize::from(*c > 0))
            })
            .collect();
        let v = |r: usize| 1.0 - (count(r) + 0.5) / count(rows);
        let pick = |lo: f64, hi: f64, narrow: bool| {
            let mut best: Option<(usize, usize)> = None;
            for (r, w) in widths.iter().enumerate() {
                if v(r) < lo || v(r) > hi {
                    continue;
                }
                let better = best.is_none_or(|(_, b)| if narrow { *w < b } else { *w > b });
                if better {
                    best = Some((r, *w));
                }
            }
            best.map_or(f64::midpoint(lo, hi), |(r, _)| v(r))
        };
        Landmarks {
            aspect: count(self.width) / count(rows),
            neck: pick(0.75, 0.97, true),
            widest_upper: pick(0.5, 1.0, false),
            widest_lower: pick(0.0, 0.5, false),
        }
    }
}

impl Score {
    /// The overlap as a PNG: grey both, green reference only (grow here),
    /// red mesh only (shrink here).
    #[must_use]
    pub fn png(&self) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(self.cells.len() * 3);
        for c in &self.cells {
            rgb.extend_from_slice(match c {
                1 => &[40, 200, 90],
                2 => &[220, 60, 50],
                3 => &[175, 175, 182],
                _ => &[28, 30, 36],
            });
        }
        crate::raster::png(&rgb, self.width, self.height)
    }
}

fn fill(out: &mut [u8], cols: usize, rows: usize, t: [[f64; 2]; 3]) {
    let area =
        (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
    if area.abs() < 1e-12 {
        return;
    }
    let lo_y = t.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let hi_y = t.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let lo_x = t.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let hi_x = t.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let r0 = cell(lo_y.max(0.0), rows).unwrap_or(rows);
    let r1 = cell(hi_y, rows).unwrap_or(rows.saturating_sub(1));
    let c0 = cell(lo_x.max(0.0), cols).unwrap_or(cols);
    let c1 = cell(hi_x, cols).unwrap_or(cols.saturating_sub(1));
    for r in r0..=r1.min(rows.saturating_sub(1)) {
        for c in c0..=c1.min(cols.saturating_sub(1)) {
            let p = [count(c) + 0.5, count(r) + 0.5];
            let edge = |a: [f64; 2], b: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let w = [edge(t[0], t[1]), edge(t[1], t[2]), edge(t[2], t[0])];
            if w.iter().all(|e| *e >= 0.0) || w.iter().all(|e| *e <= 0.0) {
                out[r * cols + c] = 1;
            }
        }
    }
}
