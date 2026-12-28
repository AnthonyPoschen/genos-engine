//! Grid fill: close a hole with a grid of quads instead of one n-gon.
//!
//! The rim must have an even count `n`. It is cut into four sides of
//! `a, b, a, b` edges (`a + b = n / 2`), and the inside is laid out as an
//! `a × b` grid. Interior points come from a Coons patch: the blend of the
//! two pairs of opposite sides minus the blend of the four corners, so a
//! flat rim gives a flat grid and a curved rim gives a smoothly curved one.
//!
//! Where the four corners sit decides whether an uneven rim folds the
//! grid. Unless the caller sets `offset`, every rotation is laid out and
//! scored against the rim's own normal: fewest folded quads first, then the
//! squarest worst corner. An odd rim is refused: a quad grid cannot close
//! it, and splitting one rim edge first is the honest fix.

use std::collections::BTreeSet;

use crate::select::Mode;
use crate::vec3::{add, cross, dot, length, scale, sub};
use crate::{Change, Mesh};

type P = [f64; 3];

/// How to lay the grid over the rim.
#[derive(Clone, Copy, Debug, Default)]
pub struct GridFill {
    /// Edges along the first side; `None` picks `n / 4`.
    pub span: Option<usize>,
    /// Which rim vertex is the first corner; `None` tries them all.
    pub offset: Option<usize>,
    /// Relaxation passes over the interior points after the patch.
    pub smooth: u32,
}

fn lerp(p: P, q: P, t: f64) -> P {
    add(scale(p, 1.0 - t), scale(q, t))
}

fn frac(i: usize, n: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap_or(u32::MAX)) / f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// Rim index of grid point (i, j) when it lies on the rim. The rim runs
/// bottom (j = 0, i up), right (i = a, j up), top (j = b, i down), left
/// (i = 0, j down), starting at the first corner.
fn on_rim(i: usize, j: usize, span: usize, other: usize) -> Option<usize> {
    let n = 2 * (span + other);
    if j == 0 {
        Some(i)
    } else if i == span {
        Some(span + j)
    } else if j == other {
        Some(span + other + (span - i))
    } else if i == 0 {
        Some((2 * span + other + (other - j)) % n)
    } else {
        None
    }
}

/// The Coons-patch grid over the rim rotated to start at `first`.
fn layout(rim: &[P], span: usize, first: usize) -> Vec<Vec<P>> {
    let n = rim.len();
    let other = n / 2 - span;
    let at = |k: usize| rim[(first + k) % n];
    let edge = |i: usize, j: usize| on_rim(i, j, span, other).map(at);
    let (c00, c10) = (at(0), at(span));
    let (c11, c01) = (at(span + other), at(2 * span + other));
    (0..=span)
        .map(|i| {
            (0..=other)
                .map(|j| {
                    edge(i, j).unwrap_or_else(|| {
                        let (u, v) = (frac(i, span), frac(j, other));
                        let bottom = edge(i, 0).unwrap_or_default();
                        let top = edge(i, other).unwrap_or_default();
                        let left = edge(0, j).unwrap_or_default();
                        let right = edge(span, j).unwrap_or_default();
                        let sides = add(lerp(bottom, top, v), lerp(left, right, u));
                        sub(sides, lerp(lerp(c00, c10, u), lerp(c01, c11, u), v))
                    })
                })
                .collect()
        })
        .collect()
}

/// The quads of a laid-out grid, as corner positions in fill winding.
fn quads(grid: &[Vec<P>]) -> impl Iterator<Item = [P; 4]> + '_ {
    grid.windows(2).flat_map(|pair| {
        (0..pair[0].len() - 1).map(move |j| [pair[0][j], pair[1][j], pair[1][j + 1], pair[0][j + 1]])
    })
}

fn newell(points: &[P]) -> P {
    let mut normal = [0.0; 3];
    for (k, p) in points.iter().enumerate() {
        let q = points[(k + 1) % points.len()];
        normal = add(normal, [(p[1] - q[1]) * (p[2] + q[2]), (p[2] - q[2]) * (p[0] + q[0]), (p[0] - q[0]) * (p[1] + q[1])]);
    }
    normal
}

/// (folded quads, worst corner sine against the rim normal): lower folds win,
/// then a larger worst sine.
fn score(grid: &[Vec<P>], up: P) -> (usize, f64) {
    let mut folds = 0;
    let mut worst = f64::INFINITY;
    for quad in quads(grid) {
        if dot(newell(&quad), up) <= 0.0 {
            folds += 1;
        }
        for k in 0..4 {
            let into = sub(quad[k], quad[(k + 3) % 4]);
            let out = sub(quad[(k + 1) % 4], quad[k]);
            let span = length(into) * length(out);
            if span > 1e-30 {
                worst = worst.min(dot(cross(into, out), up) / span);
            }
        }
    }
    (folds, worst)
}

/// Relax interior grid points toward their four neighbours; the rim stays.
fn relax(grid: &mut [Vec<P>], passes: u32) {
    for _ in 0..passes {
        let before = grid.to_vec();
        for (i, row) in grid.iter_mut().enumerate().skip(1).take(before.len().saturating_sub(2)) {
            for (j, point) in row.iter_mut().enumerate().skip(1).take(before[i].len().saturating_sub(2)) {
                let near = [before[i - 1][j], before[i + 1][j], before[i][j - 1], before[i][j + 1]];
                *point = scale(near.iter().fold([0.0; 3], |s, p| add(s, *p)), 0.25);
            }
        }
    }
}

impl Mesh {
    /// Fill the one selected boundary loop with a quad grid.
    ///
    /// # Errors
    /// The selection is not one boundary loop, the rim count is odd or
    /// under four, or `span` / `offset` are out of range.
    pub fn grid_fill_selection(&mut self, how: GridFill) -> Result<Change, String> {
        let loops = self.boundary_loops_in_selection();
        let [lp] = loops.as_slice() else {
            return Err(format!("grid fill needs one selected boundary loop, not {}", loops.len()));
        };
        // Boundary loops run with the surrounding faces; the fill runs against them.
        let rim: Vec<u64> = lp.iter().rev().copied().collect();
        let count = rim.len();
        if count % 2 == 1 {
            return Err(format!(
                "grid fill needs an even rim, and this hole has {count} edges: split one rim edge \
                 first (select it and select_subdivide), or use select_fill for one n-gon"
            ));
        }
        if count < 4 {
            return Err(format!("grid fill needs at least 4 rim edges, not {count}"));
        }
        let half = count / 2;
        let span = how.span.unwrap_or(count / 4).max(1);
        if span >= half {
            return Err(format!("span {span} must be between 1 and {} for a rim of {count}", half - 1));
        }
        let pos: Vec<P> = rim.iter().map(|&v| self.position(v)).collect::<Result<_, _>>()?;
        let first = match how.offset {
            Some(o) if o >= count => return Err(format!("offset {o} must be below the rim count {count}")),
            Some(o) => o,
            None => {
                let up = newell(&pos);
                let mut best: Option<(usize, (usize, f64))> = None;
                for first in 0..count {
                    let s = score(&layout(&pos, span, first), up);
                    if best.is_none_or(|(_, b)| s.0 < b.0 || (s.0 == b.0 && s.1 > b.1 + 1e-12)) {
                        best = Some((first, s));
                    }
                }
                best.map_or(0, |(first, _)| first)
            }
        };
        let change = self.add_grid_patch(&rim, &pos, span, first, how.smooth, false);
        self.selection.mode = Mode::Face;
        self.flush_faces(change.added_faces.iter().copied().collect::<BTreeSet<_>>());
        Ok(change)
    }

    pub(crate) fn grid_cap(&mut self, rim: &[u64]) {
        let pos: Vec<_> = rim.iter().map(|id| self.model.vertices[id]).collect();
        self.add_grid_patch(rim, &pos, rim.len() / 4, 0, 8, true);
    }

    fn add_grid_patch(&mut self, rim: &[u64], pos: &[P], span: usize, first: usize, smooth: u32, choose_diagonal: bool) -> Change {
        let count = rim.len();
        let mut grid = layout(pos, span, first);
        relax(&mut grid, smooth);
        let other = count / 2 - span;
        let mut change = Change::default();
        let ids: Vec<Vec<u64>> = grid
            .iter()
            .enumerate()
            .map(|(i, row)| {
                row.iter()
                    .enumerate()
                    .map(|(j, p)| {
                        if let Some(k) = on_rim(i, j, span, other) {
                            rim[(first + k) % count]
                        } else {
                            let id = self.add_vertex(*p);
                            change.added_vertices.push(id);
                            id
                        }
                    })
                    .collect()
            })
            .collect();
        for pair in ids.windows(2) {
            for j in 0..other {
                let mut corners = [pair[0][j], pair[1][j], pair[1][j + 1], pair[0][j + 1]];
                if choose_diagonal {
                    let [a, b, c, d] = corners.map(|id| self.model.vertices[&id]);
                    let angle = crate::junk::smallest_angle;
                    if angle([a, b, c]).min(angle([a, c, d])) < angle([b, c, d]).min(angle([b, d, a])) {
                        corners.rotate_left(1);
                    }
                }
                let id = self.push_face(corners.to_vec());
                change.added_faces.push(id);
            }
        }
        change
    }
}
