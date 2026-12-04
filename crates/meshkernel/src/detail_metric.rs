//! Interior detail against a reference: where a silhouette can't see (eye
//! sockets, the nose bridge, lips, ear folds), compare shading instead.
//!
//! The mesh is rendered into the same height-normalised frame as
//! `reference_score`, lit by a headlight (brightness is how squarely a
//! surface faces the camera, which is close to a flat studio light on a clay
//! sculpt). Inside the overlap of the two silhouettes, eroded so the outline
//! doesn't count, it compares:
//! - brightness, by normalised cross-correlation: do the shapes face the same
//!   way?
//! - the brightness gradient (a Sobel magnitude), by correlation: are the
//!   creases and edges in the same places?
//! - the detail ratio: the mesh's mean gradient over the reference's. Below 1,
//!   the mesh is smoother than the reference.

use crate::landmarks::face_rows;
use crate::reference::{count, grid, morph, View, Window};
use crate::Mesh;

/// One band of the detail comparison, top first.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailBand {
    pub top: f64,
    pub bottom: f64,
    pub pixels: usize,
    pub gradient_ncc: f64,
    pub detail_ratio: f64,
}

/// The mesh's interior shading against a reference.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailScore {
    pub width: usize,
    pub height: usize,
    /// Pixels compared: inside both silhouettes, away from the outline.
    pub pixels: usize,
    pub luma_ncc: f64,
    pub gradient_ncc: f64,
    pub detail_ratio: f64,
    pub bands: Vec<DetailBand>,
    /// Front views only: the eyes, nose base, mouth and chin in both images.
    pub landmarks: Vec<Landmark>,
    pub reference: Vec<f64>,
    pub mesh: Vec<f64>,
    pub mask: Vec<bool>,
}

/// One face landmark's height in both images, in figure heights (`v`).
#[derive(Clone, Debug, PartialEq)]
pub struct Landmark {
    pub name: &'static str,
    pub reference: Option<f64>,
    pub mesh: Option<f64>,
    /// The contrast each was found with; under about 0.03 it's a guess.
    pub reference_strength: f64,
    pub mesh_strength: f64,
    /// `mesh - reference`: above 0, the mesh's feature sits too high.
    pub delta: Option<f64>,
    /// The same delta in world units, to move the mesh by.
    pub delta_world: Option<f64>,
}

fn ncc(a: &[f64], b: &[f64]) -> f64 {
    if a.len() < 2 {
        return 0.0;
    }
    let n = count(a.len());
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    if aa <= 1e-12 || bb <= 1e-12 {
        0.0
    } else {
        ab / (aa * bb).sqrt()
    }
}

fn sobel(values: &[f64], cols: usize, rows: usize) -> Vec<f64> {
    let mut out = vec![0.0; cols * rows];
    for r in 1..rows.saturating_sub(1) {
        for c in 1..cols.saturating_sub(1) {
            let at = |dr: usize, dc: usize| values[(r + dr - 1) * cols + c + dc - 1];
            let gx = at(0, 2) + 2.0 * at(1, 2) + at(2, 2) - at(0, 0) - 2.0 * at(1, 0) - at(2, 0);
            let gy = at(2, 0) + 2.0 * at(2, 1) + at(2, 2) - at(0, 0) - 2.0 * at(0, 1) - at(0, 2);
            out[r * cols + c] = gx.hypot(gy);
        }
    }
    out
}

fn axes(view: View) -> ([f64; 3], [f64; 3], [f64; 3]) {
    match view {
        View::Front => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        View::Side => ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
    }
}

impl Mesh {
    /// Compare the mesh's interior shading with the reference called `name`.
    /// `part` sets the framing; every face is drawn, so nearer parts occlude.
    ///
    /// # Errors
    /// An unknown reference or part, or nothing to draw.
    pub fn reference_detail(
        &self,
        name: &str,
        part: Option<&str>,
        window: &Window,
    ) -> Result<DetailScore, String> {
        let reference = self
            .references
            .get(name)
            .ok_or_else(|| format!("no reference called {name}"))?;
        let (want, inside_ref) = reference.sample_luma(window);
        let (cols, rows) = grid(window);
        let [_, v0, _, v1] = window.rect;
        let shaded = self.shade_in_window(reference.view, part, window)?;
        let mut both: Vec<u8> = inside_ref
            .iter()
            .zip(&shaded.covered)
            .map(|(r, m)| u8::from(*r > 0 && *m))
            .collect();
        for _ in 0..2 {
            both = morph(&both, cols, rows, false);
        }
        let mask: Vec<bool> = both.iter().map(|b| *b > 0).collect();
        let have: Vec<f64> = shaded.shade.clone();
        let (gw, gh) = (sobel(&want, cols, rows), sobel(&have, cols, rows));
        let pick = |values: &[f64], from: usize, to: usize| -> Vec<f64> {
            (from..to).filter(|i| mask[*i]).map(|i| values[i]).collect()
        };
        let ratio = |a: &[f64], b: &[f64]| {
            let sb: f64 = b.iter().sum();
            if sb <= 1e-12 {
                0.0
            } else {
                a.iter().sum::<f64>() / sb
            }
        };
        let all = cols * rows;
        let bands_n = window.bands.clamp(1, rows);
        let bands = (0..bands_n)
            .map(|b| {
                let (r0, r1) = (b * rows / bands_n, (b + 1) * rows / bands_n);
                let (hm, rm) = (
                    pick(&gh, r0 * cols, r1 * cols),
                    pick(&gw, r0 * cols, r1 * cols),
                );
                DetailBand {
                    top: v1 - count(r0) / count(rows) * (v1 - v0),
                    bottom: v1 - count(r1) / count(rows) * (v1 - v0),
                    pixels: hm.len(),
                    gradient_ncc: ncc(&hm, &rm),
                    detail_ratio: ratio(&hm, &rm),
                }
            })
            .collect();
        let (hg, rg) = (pick(&gh, 0, all), pick(&gw, 0, all));
        let landmarks = if reference.view == View::Front {
            let ref_inside: Vec<bool> = inside_ref.iter().map(|r| *r > 0).collect();
            let ours = face_rows(&want, &ref_inside, cols, rows, None);
            let theirs = face_rows(&have, &shaded.covered, cols, rows, Some(&ours));
            let unit = self.frame_bounds(reference.view, part)?.2;
            let v_of = |row: usize| v1 - (count(row) + 0.5) / count(rows) * (v1 - v0);
            ours.named()
                .into_iter()
                .zip(theirs.named())
                .map(|((name, r), (_, m))| {
                    let (rv, mv) = (r.map(|f| v_of(f.row)), m.map(|f| v_of(f.row)));
                    let delta = rv.zip(mv).map(|(a, b)| b - a);
                    Landmark {
                        name,
                        reference: rv,
                        mesh: mv,
                        reference_strength: r.map_or(0.0, |f| f.strength),
                        mesh_strength: m.map_or(0.0, |f| f.strength),
                        delta,
                        delta_world: delta.map(|d| d * unit),
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(DetailScore {
            width: cols,
            height: rows,
            pixels: hg.len(),
            luma_ncc: ncc(&pick(&have, 0, all), &pick(&want, 0, all)),
            gradient_ncc: ncc(&hg, &rg),
            detail_ratio: ratio(&hg, &rg),
            bands,
            landmarks,
            reference: want,
            mesh: have,
            mask,
        })
    }
}

impl DetailScore {
    /// Three panels: the reference's brightness, the mesh under the headlight,
    /// and where their gradients differ (green: the reference has an edge the
    /// mesh lacks; red: the mesh has one the reference doesn't).
    #[must_use]
    pub fn png(&self) -> Vec<u8> {
        let (cols, rows) = (self.width, self.height);
        let (gw, gh) = (
            sobel(&self.reference, cols, rows),
            sobel(&self.mesh, cols, rows),
        );
        let scale_of = |g: &[f64]| {
            let inside: Vec<f64> = (0..g.len())
                .filter(|i| self.mask[*i])
                .map(|i| g[i])
                .collect();
            let mean = if inside.is_empty() {
                1.0
            } else {
                inside.iter().sum::<f64>() / count(inside.len())
            };
            mean.max(1e-9)
        };
        let (sw, sh) = (scale_of(&gw), scale_of(&gh));
        let total = cols * 3 + 8;
        let mut rgb = vec![20u8; total * rows * 3];
        let put = |rgb: &mut Vec<u8>, r: usize, c: usize, colour: [u8; 3]| {
            let i = (r * total + c) * 3;
            rgb[i..i + 3].copy_from_slice(&colour);
        };
        for r in 0..rows {
            for c in 0..cols {
                let at = r * cols + c;
                let grey = crate::shade::byte(self.reference[at] * 255.0);
                put(&mut rgb, r, c, [grey, grey, grey]);
                let clay = crate::shade::byte(self.mesh[at] * 255.0);
                put(&mut rgb, r, cols + 4 + c, [clay, clay, clay]);
                let colour = if self.mask[at] {
                    let diff = gw[at] / sw - gh[at] / sh;
                    let level = crate::shade::byte(diff.abs() * 90.0);
                    if diff > 0.0 {
                        [30, level.max(40), 30]
                    } else {
                        [level.max(40), 30, 30]
                    }
                } else {
                    [20, 20, 24]
                };
                put(&mut rgb, r, cols * 2 + 8 + c, colour);
            }
        }
        crate::raster::png(&rgb, total, rows)
    }
}

impl crate::reference::Reference {
    /// Brightness (0 to 1) and the silhouette, resampled onto a window's grid.
    #[must_use]
    pub fn sample_luma(&self, window: &Window) -> (Vec<f64>, Vec<u8>) {
        let (cols, rows) = grid(window);
        let [u0, v0, u1, v1] = window.rect;
        let unit_ref = count(self.height);
        let centre_ref = count(self.width) / 2.0;
        let mut want = vec![0.0; cols * rows];
        let mut inside = vec![0u8; cols * rows];
        for r in 0..rows {
            let v = v1 - (count(r) + 0.5) / count(rows) * (v1 - v0);
            let Some(py) = crate::reference::cell((1.0 - v) * unit_ref, self.height) else {
                continue;
            };
            for c in 0..cols {
                let u = u0 + (count(c) + 0.5) / count(cols) * (u1 - u0);
                if let Some(px) = crate::reference::cell(centre_ref + u * unit_ref, self.width) {
                    let at = py * self.width + px;
                    inside[r * cols + c] = self.cells[at];
                    want[r * cols + c] = f64::from(self.luma.get(at).copied().unwrap_or(0)) / 255.0;
                }
            }
        }
        (want, inside)
    }
}

impl Mesh {
    /// The mesh under a headlight in a reference view's height-normalised frame.
    ///
    /// # Errors
    /// An unknown part, or nothing to draw.
    pub fn shade_in_window(
        &self,
        view: View,
        part: Option<&str>,
        window: &Window,
    ) -> Result<crate::shade::Shaded, String> {
        let (cols, rows) = grid(window);
        let [u0, v0, u1, v1] = window.rect;
        let (lo, mid, unit) = self.frame_bounds(view, part)?;
        let (right, up, toward) = axes(view);
        Ok(self.shade_with(
            cols,
            rows,
            |p| {
                let s = view.screen(p);
                let u = (s[0] - mid) / unit;
                let v = (s[1] - lo[1]) / unit;
                [
                    (u - u0) / (u1 - u0) * count(cols),
                    (v1 - v) / (v1 - v0) * count(rows),
                    p[0] * toward[0] + p[1] * toward[1] + p[2] * toward[2],
                ]
            },
            (right, up, toward),
            true,
        ))
    }

    /// The figure's frame in a view: the lowest screen point, the horizontal
    /// middle and the height (one figure height in world units).
    fn frame_bounds(&self, view: View, part: Option<&str>) -> Result<([f64; 2], f64, f64), String> {
        // The mesh, framed as the silhouette score frames it.
        let faces: Vec<u64> = match part {
            Some(p) => self.part_faces(p)?,
            None => self.model.faces.keys().copied().collect(),
        };
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for f in &faces {
            for v in &self.model.faces[f] {
                if let Some(p) = self.model.vertices.get(v) {
                    let s = view.screen(*p);
                    for k in 0..2 {
                        lo[k] = lo[k].min(s[k]);
                        hi[k] = hi[k].max(s[k]);
                    }
                }
            }
        }
        if lo[0] > hi[0] {
            return Err("nothing to draw".into());
        }
        Ok((lo, f64::midpoint(lo[0], hi[0]), (hi[1] - lo[1]).max(1e-9)))
    }
}
