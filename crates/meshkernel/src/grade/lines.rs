//! Flat line renders: a mesh drawn the way concept art draws it, as black
//! lines on white (the outline, where one surface passes in front of
//! another, and creases), so our own meshes can stand in for a drawing as
//! matched references and controls. Built on the shaded raster: a line
//! wherever coverage, depth or the normal jumps between neighbouring
//! pixels.

use crate::reference::count;
use crate::shade::Camera;
use crate::Mesh;

/// A one-bit drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineImage {
    pub width: usize,
    pub height: usize,
    /// Row-major, top row first; true is ink.
    pub ink: Vec<bool>,
}

impl LineImage {
    #[must_use]
    pub fn at(&self, x: usize, y: usize) -> bool {
        x < self.width && y < self.height && self.ink[y * self.width + x]
    }

    /// Draw a straight line of ink from `a` to `b` (pixels), `thick` wide:
    /// for tests that add guide lines and dimension marks to a render.
    pub fn rule(&mut self, from: (f64, f64), to: (f64, f64), thick: usize) {
        let steps = (to.0 - from.0)
            .abs()
            .max((to.1 - from.1).abs())
            .ceil()
            .max(1.0);
        let parts = (1..=100_000usize).find(|k| count(*k) >= steps).unwrap_or(1);
        let half = count(thick) / 2.0;
        for step in 0..=parts {
            let along = count(step) / count(parts);
            let cx = from.0 + (to.0 - from.0) * along;
            let cy = from.1 + (to.1 - from.1) * along;
            for dy in 0..thick.max(1) {
                for dx in 0..thick.max(1) {
                    let col = crate::reference::cell(cx - half + count(dx) + 0.5, self.width);
                    let row = crate::reference::cell(cy - half + count(dy) + 0.5, self.height);
                    if let (Some(col), Some(row)) = (col, row) {
                        self.ink[row * self.width + col] = true;
                    }
                }
            }
        }
    }

    /// Ink as black on white RGB PNG bytes.
    #[must_use]
    pub fn png(&self) -> Vec<u8> {
        let rgb: Vec<u8> = self
            .ink
            .iter()
            .flat_map(|i| if *i { [0u8; 3] } else { [255u8; 3] })
            .collect();
        crate::raster::png(&rgb, self.width, self.height)
    }

    /// Brightness 0 (ink) or 255, row-major.
    #[must_use]
    pub fn luma(&self) -> Vec<u8> {
        self.ink.iter().map(|i| if *i { 0 } else { 255 }).collect()
    }
}

/// When a line is drawn between neighbouring pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// The surface turning more than this many degrees between
    /// neighbouring pixels: a crease.
    pub crease_degrees: f64,
    /// A depth step over this share of the camera's half-height: one
    /// surface in front of another.
    pub depth_share: f64,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            crease_degrees: 30.0,
            depth_share: 0.04,
        }
    }
}

impl Mesh {
    /// The mesh as a line drawing seen from `camera`, `size` pixels square.
    #[must_use]
    pub fn line_render(&self, camera: &Camera, size: usize, style: Style) -> LineImage {
        let shaded = self.shade(camera, size, true);
        let (wide, tall) = (shaded.width, shaded.height);
        let step = style.depth_share * camera.extent;
        let mut ink = vec![false; wide * tall];
        for row in 0..tall {
            for col in 0..wide {
                let here = row * wide + col;
                for (nc, nr) in [(col + 1, row), (col, row + 1)] {
                    if nc >= wide || nr >= tall {
                        continue;
                    }
                    let there = nr * wide + nc;
                    let (covered, next_covered) = (shaded.covered[here], shaded.covered[there]);
                    let line = if covered != next_covered {
                        true
                    } else if covered {
                        (shaded.depth[here] - shaded.depth[there]).abs() > step
                    } else {
                        false
                    };
                    if line {
                        // Ink the nearer pixel, or the covered one.
                        let near =
                            !next_covered || (covered && shaded.depth[here] >= shaded.depth[there]);
                        ink[if near { here } else { there }] = true;
                    }
                }
            }
        }
        // Creases: the surface's slope across the pixel turns sharply. The
        // raster's normals are smoothed across shared vertices, so a box's
        // edges are found from the depth, which is exact per face.
        let pixel = 2.0 * camera.extent / count(tall.max(1));
        let slope = |a: usize, b: usize| ((shaded.depth[b] - shaded.depth[a]) / pixel).atan();
        let turn = style.crease_degrees.to_radians();
        for row in 1..tall.saturating_sub(1) {
            for col in 1..wide.saturating_sub(1) {
                let here = row * wide + col;
                let around = [here - 1, here + 1, here - wide, here + wide];
                if !shaded.covered[here] || around.iter().any(|k| !shaded.covered[*k]) {
                    continue;
                }
                let bend = (slope(here, here + 1) - slope(here - 1, here))
                    .abs()
                    .max((slope(here, here + wide) - slope(here - wide, here)).abs());
                if bend > turn {
                    ink[here] = true;
                }
            }
        }
        LineImage {
            width: wide,
            height: tall,
            ink,
        }
    }
}
