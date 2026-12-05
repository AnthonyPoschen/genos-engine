//! Gross form against the reference: how well a region's mesh outline
//! matches the outline traced on its reference, in the same view and at the
//! same scale. The mesh side is the silhouette of chosen faces (the
//! feature's faces, by selection or part) facing the view; the reference
//! side is the traced polygon. Both are rasterised over the region's view
//! square and compared as overlap (intersection over union), plus the ratios of their widths, heights and
//! areas (mesh over reference) and the offset of their centres. A mouth
//! half as wide as the reference's, or lips half as thick, shows as a low
//! overlap and a ratio well off 1, before anyone looks at a single detail.

use std::collections::BTreeSet;

use crate::shade::Camera;
use crate::vec3::{cross, dot, sub, V3};
use crate::Mesh;

/// The comparison, mesh over reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub iou: f64,
    pub width_ratio: f64,
    pub height_ratio: f64,
    pub area_ratio: f64,
    /// Mesh centre minus reference centre, `[right, up]` in world units.
    pub offset: [f64; 2],
    /// `[min right, min up, max right, max up]` of each.
    pub mesh_box: [f64; 4],
    pub reference_box: [f64; 4],
}

fn inside(point: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut yes = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > point[1]) != (b[1] > point[1])
            && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            yes = !yes;
        }
        j = i;
    }
    yes
}

fn in_triangle(p: [f64; 2], t: [[f64; 2]; 3]) -> bool {
    let side =
        |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let (d0, d1, d2) = (side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0]));
    !((d0 < 0.0 || d1 < 0.0 || d2 < 0.0) && (d0 > 0.0 || d1 > 0.0 || d2 > 0.0))
}

/// Cells marked, and their bounding box and centre.
struct Mask {
    cells: Vec<bool>,
}

impl Mask {
    fn stats(&self, grid: usize, radius: f64) -> (usize, [f64; 4], [f64; 2]) {
        let step = 2.0 * radius / f64::from(u32::try_from(grid).unwrap_or(1));
        let at = |i: usize| -radius + (f64::from(u32::try_from(i).unwrap_or(0)) + 0.5) * step;
        let (mut count, mut bx, mut sum) =
            (0, [f64::MAX, f64::MAX, f64::MIN, f64::MIN], [0.0, 0.0]);
        for (k, on) in self.cells.iter().enumerate() {
            if *on {
                let (x, y) = (at(k % grid), at(k / grid));
                count += 1;
                bx = [bx[0].min(x), bx[1].min(y), bx[2].max(x), bx[3].max(y)];
                sum = [sum[0] + x, sum[1] + y];
            }
        }
        let n = f64::from(u32::try_from(count.max(1)).unwrap_or(1));
        (count, bx, [sum[0] / n, sum[1] / n])
    }
}

impl Mesh {
    /// Compare the silhouette of `faces` (those facing the view) with the
    /// traced `outline`, both in `camera`'s `[right, up]` over the square of
    /// half-size `radius`, on a `grid` by `grid` raster.
    ///
    /// # Errors
    /// Fewer than three outline points, no faces facing the view, or an
    /// outline that covers no cell.
    pub fn outline_fit(
        &self,
        camera: &Camera,
        radius: f64,
        outline: &[[f64; 2]],
        faces: &BTreeSet<u64>,
        grid: usize,
    ) -> Result<Fit, String> {
        if outline.len() < 3 {
            return Err("the outline needs at least three points".into());
        }
        let grid = grid.clamp(32, 1024);
        let step = 2.0 * radius / f64::from(u32::try_from(grid).unwrap_or(1));
        let at = |i: usize| -radius + (f64::from(u32::try_from(i).unwrap_or(0)) + 0.5) * step;
        let mesh = Mask {
            cells: self.mesh_cells(camera, radius, faces, grid)?,
        };
        let reference = Mask {
            cells: (0..grid * grid)
                .map(|k| inside([at(k % grid), at(k / grid)], outline))
                .collect(),
        };
        let (both, either) = mesh
            .cells
            .iter()
            .zip(&reference.cells)
            .fold((0_u32, 0_u32), |(b, e), (m, r)| {
                (b + u32::from(*m && *r), e + u32::from(*m || *r))
            });
        let (count_m, box_m, centre_m) = mesh.stats(grid, radius);
        let (count_r, box_r, centre_r) = reference.stats(grid, radius);
        if count_r == 0 {
            return Err("the outline covers no part of the view".into());
        }
        let ratio = |m: f64, r: f64| m / r.max(1e-12);
        let as_f = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
        Ok(Fit {
            iou: f64::from(both) / f64::from(either.max(1)),
            width_ratio: ratio(box_m[2] - box_m[0] + step, box_r[2] - box_r[0] + step),
            height_ratio: ratio(box_m[3] - box_m[1] + step, box_r[3] - box_r[1] + step),
            area_ratio: ratio(as_f(count_m), as_f(count_r)),
            offset: [centre_m[0] - centre_r[0], centre_m[1] - centre_r[1]],
            mesh_box: box_m,
            reference_box: box_r,
        })
    }

    /// The cells of a `grid` by `grid` raster over the view square of
    /// half-size `radius` that the silhouette of `faces` (those facing the
    /// view) covers. Row 0 is the lowest `up`, column 0 the lowest `right`.
    ///
    /// # Errors
    /// None of the faces face the view.
    pub(crate) fn mesh_cells(
        &self,
        camera: &Camera,
        radius: f64,
        faces: &BTreeSet<u64>,
        grid: usize,
    ) -> Result<Vec<bool>, String> {
        let grid = grid.clamp(32, 2048);
        let (right, up, toward) = camera.axes();
        let flat = |p: V3| {
            let d = sub(p, camera.center);
            [dot(d, right), dot(d, up)]
        };
        let step = 2.0 * radius / f64::from(u32::try_from(grid).unwrap_or(1));
        let at = |i: usize| -radius + (f64::from(u32::try_from(i).unwrap_or(0)) + 0.5) * step;
        let index = |v: f64| {
            let k = ((v + radius) / step).floor();
            if k < 0.0 {
                0
            } else {
                (0..grid)
                    .rev()
                    .find(|i| f64::from(u32::try_from(*i).unwrap_or(0)) <= k)
                    .unwrap_or(0)
            }
        };
        let mut cells = vec![false; grid * grid];
        let mut facing = 0;
        for face in faces {
            let Some(corners) = self.model.faces.get(face) else {
                continue;
            };
            let pts: Vec<V3> = corners
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            if pts.len() < 3 || dot(cross(sub(pts[1], pts[0]), sub(pts[2], pts[0])), toward) <= 0.0
            {
                continue;
            }
            facing += 1;
            let flat_pts: Vec<[f64; 2]> = pts.iter().map(|p| flat(*p)).collect();
            for k in 1..flat_pts.len() - 1 {
                let tri = [flat_pts[0], flat_pts[k], flat_pts[k + 1]];
                let lo = [
                    tri.iter().map(|p| p[0]).fold(f64::MAX, f64::min),
                    tri.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
                ];
                let hi = [
                    tri.iter().map(|p| p[0]).fold(f64::MIN, f64::max),
                    tri.iter().map(|p| p[1]).fold(f64::MIN, f64::max),
                ];
                for row in index(lo[1])..=index(hi[1]) {
                    for col in index(lo[0])..=index(hi[0]) {
                        if in_triangle([at(col), at(row)], tri) {
                            cells[row * grid + col] = true;
                        }
                    }
                }
            }
        }
        if facing == 0 {
            return Err("none of the faces face the view".into());
        }
        Ok(cells)
    }

    /// The boundary edges of `faces`, as `[right, up]` segments in `camera`'s
    /// view: the mesh outline to draw over a focus image.
    #[must_use]
    pub fn faces_outline(&self, camera: &Camera, faces: &BTreeSet<u64>) -> Vec<[[f64; 2]; 2]> {
        let (right, up, _) = camera.axes();
        let mut uses: std::collections::BTreeMap<[u64; 2], usize> =
            std::collections::BTreeMap::new();
        for face in faces {
            if let Some(c) = self.model.faces.get(face) {
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
                }
            }
        }
        let flat = |v: u64| {
            let d = sub(
                self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]),
                camera.center,
            );
            [dot(d, right), dot(d, up)]
        };
        uses.into_iter()
            .filter(|(_, n)| *n == 1)
            .map(|(e, _)| [flat(e[0]), flat(e[1])])
            .collect()
    }

    /// The faces of `faces` the viewer sees first along the view: the
    /// silhouette of a part as it shows, with the lids, the brow or a
    /// collar in front of it taking away what they cover.
    #[must_use]
    pub fn visible_faces(&self, camera: &Camera, faces: &BTreeSet<u64>) -> BTreeSet<u64> {
        let (_, _, toward) = camera.axes();
        faces
            .iter()
            .filter(|face| {
                let Some(corners) = self.model.faces.get(face) else {
                    return false;
                };
                let pts: Vec<V3> = corners
                    .iter()
                    .filter_map(|v| self.model.vertices.get(v).copied())
                    .collect();
                if pts.is_empty() {
                    return false;
                }
                let n = f64::from(u32::try_from(pts.len()).unwrap_or(1));
                let centre = pts.iter().fold([0.0; 3], |a, p| {
                    [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]
                });
                self.cast_toward(centre, toward).is_some_and(|hit| {
                    hit.face == **face || dot(sub(hit.point, centre), toward) < 1e-6
                })
            })
            .copied()
            .collect()
    }

    /// Lasso select: the faces whose centre, seen from `camera`, lies inside
    /// `outline` (in the view's `[right, up]`) and which the viewer sees
    /// first along the view, so walls behind an opening stay out.
    #[must_use]
    pub fn lasso_faces(&self, camera: &Camera, outline: &[[f64; 2]]) -> BTreeSet<u64> {
        let (right, up, toward) = camera.axes();
        let mut picked = BTreeSet::new();
        if outline.len() < 3 {
            return picked;
        }
        for (face, corners) in &self.model.faces {
            let pts: Vec<V3> = corners
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            if pts.len() < 3 || dot(cross(sub(pts[1], pts[0]), sub(pts[2], pts[0])), toward) <= 0.0
            {
                continue;
            }
            let n = f64::from(u32::try_from(pts.len()).unwrap_or(1));
            let centre = pts.iter().fold([0.0; 3], |a, p| {
                [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]
            });
            let d = sub(centre, camera.center);
            if !inside([dot(d, right), dot(d, up)], outline) {
                continue;
            }
            if self
                .cast_toward(centre, toward)
                .is_some_and(|hit| hit.face == *face || dot(sub(hit.point, centre), toward) < 1e-6)
            {
                picked.insert(*face);
            }
        }
        picked
    }
}
