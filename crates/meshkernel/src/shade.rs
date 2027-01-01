//! Shaded renders on the CPU: an orthographic camera at any yaw and pitch,
//! framed on the whole mesh, the selection, or a box you give, so an agent
//! can look closely at a face, a hand or a boot.
//!
//! Shading is grey clay with smooth vertex normals: a key light from the
//! camera's upper left, a fill from the right and some ambient light, so
//! sockets, creases and bulges read the way they would in a modelling app.
//! The same raster gives per-pixel normals and depth for comparing against a
//! reference.

use std::collections::{BTreeMap, BTreeSet};

use crate::reference::{cell, count};
use crate::vec3::{add, cross, dot, scale, sub, unit, V3};
use crate::Mesh;

/// Faces that turn by more than this many degrees meet at a hard edge: the
/// bake, the mesh viewer and the game draw split normals there and smooth
/// them across gentler edges ([`Mesh::corner_normals`]).
pub const HARD_EDGE_DEGREES: f64 = 55.0;

/// Where the camera stands and what it frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Degrees about +Y: 0 looks at the front (camera on +Z), 90 from +X.
    pub yaw: f64,
    /// Degrees up from level.
    pub pitch: f64,
    /// The world point at the image centre.
    pub center: V3,
    /// Half the image height in world units.
    pub extent: f64,
}

impl Camera {
    /// Screen right, screen up, and toward the camera.
    #[must_use]
    pub fn axes(&self) -> (V3, V3, V3) {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        let toward = [y.sin() * p.cos(), p.sin(), y.cos() * p.cos()];
        let right = unit(cross([0.0, 1.0, 0.0], toward)).unwrap_or([1.0, 0.0, 0.0]);
        let up = cross(toward, right);
        (right, up, toward)
    }
}

/// One rendered image: per pixel, whether the mesh covers it, its shade
/// (0 to 1), its normal (world space) and how near it is to the camera.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shaded {
    pub width: usize,
    pub height: usize,
    pub covered: Vec<bool>,
    pub shade: Vec<f64>,
    pub normal: Vec<V3>,
    pub depth: Vec<f64>,
    /// Pixels that hit a face turned away from the camera.
    pub backfacing: usize,
}

impl Mesh {
    /// A copy to draw with hard edges: a vertex whose faces turn more than
    /// `degrees` from each other is split, one copy per group of faces that
    /// face the same way, so a hard-surface corner shades crisp and a curve
    /// stays smooth. Only the geometry is copied; the copy is for a render.
    #[must_use]
    pub fn split_hard_edges(&self, degrees: f64) -> Mesh {
        let limit = degrees.to_radians().cos();
        let face_normal: BTreeMap<u64, V3> = self
            .model
            .faces
            .iter()
            .map(|(f, corners)| {
                let pts: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
                (*f, unit(crate::vec3::newell(&pts)).unwrap_or([0.0; 3]))
            })
            .collect();
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (f, corners) in &self.model.faces {
            for v in corners {
                around.entry(*v).or_default().push(*f);
            }
        }
        let mut out = Mesh::new();
        // (vertex, face) -> the copy that face uses.
        let mut copy_of: BTreeMap<(u64, u64), u64> = BTreeMap::new();
        for (v, faces) in &around {
            let Some(p) = self.model.vertices.get(v).copied() else { continue };
            let mut groups: Vec<(V3, u64)> = Vec::new();
            for f in faces {
                let n = face_normal.get(f).copied().unwrap_or([0.0; 3]);
                let id = if let Some((_, id)) = groups.iter().find(|(seed, _)| dot(*seed, n) >= limit) {
                    *id
                } else {
                    let id = out.add_vertex(p);
                    groups.push((n, id));
                    id
                };
                copy_of.insert((*v, *f), id);
            }
        }
        for (f, corners) in &self.model.faces {
            out.push_face(corners.iter().filter_map(|v| copy_of.get(&(*v, *f)).copied()).collect());
        }
        out
    }

    /// The normal of each face corner, `(face, vertex)`: the area-weighted
    /// mean of the vertex's faces that turn by at most `degrees` from this
    /// face. A curve shades smooth; a corner sharper than `degrees` shades hard.
    /// With [`HARD_EDGE_DEGREES`] this is the one rule the bake, the mesh viewer
    /// and the game draw use, so a baked normal map lights the way it was baked.
    #[must_use]
    pub fn corner_normals(&self, degrees: f64) -> BTreeMap<(u64, u64), V3> {
        let limit = degrees.to_radians().cos();
        let mut face_n: BTreeMap<u64, V3> = BTreeMap::new();
        let mut faces_at: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (&f, corners) in &self.model.faces {
            let pts: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
            if pts.len() < 3 {
                continue;
            }
            face_n.insert(f, crate::vec3::newell(&pts));
            for &v in corners {
                faces_at.entry(v).or_default().push(f);
            }
        }
        let mut out = BTreeMap::new();
        for (&f, corners) in &self.model.faces {
            let Some(own) = face_n.get(&f).and_then(|n| unit(*n)) else { continue };
            for &v in corners {
                let mut sum = [0.0; 3];
                for g in faces_at.get(&v).into_iter().flatten() {
                    let Some(n) = face_n.get(g) else { continue };
                    if unit(*n).is_some_and(|u| dot(u, own) >= limit) {
                        sum = add(sum, *n);
                    }
                }
                out.insert((f, v), unit(sum).unwrap_or(own));
            }
        }
        out
    }

    /// Every vertex's smooth normal.
    pub(crate) fn smooth_normals(&self) -> BTreeMap<u64, V3> {
        let all: BTreeSet<u64> = self.model.vertices.keys().copied().collect();
        self.normals_at(&all)
    }

    /// A camera that frames the given vertices (every vertex when empty) with a
    /// small margin.
    #[must_use]
    pub fn frame(&self, vertices: &BTreeSet<u64>, yaw: f64, pitch: f64) -> Camera {
        let mut camera = Camera {
            yaw,
            pitch,
            center: [0.0; 3],
            extent: 1.0,
        };
        let points: Vec<V3> = if vertices.is_empty() {
            self.model.vertices.values().copied().collect()
        } else {
            vertices
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect()
        };
        if points.is_empty() {
            return camera;
        }
        let (right, up, _) = camera.axes();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        camera.center = scale(add(lo, hi), 0.5);
        let half = points
            .iter()
            .map(|p| {
                let d = sub(*p, camera.center);
                dot(d, right).abs().max(dot(d, up).abs())
            })
            .fold(0.0, f64::max);
        camera.extent = (half * 1.08).max(1e-6);
        camera
    }

    /// Render the mesh at `size` by `size` pixels, under the studio lights, or
    /// with `headlight` under one light at the camera.
    #[must_use]
    pub fn shade(&self, camera: &Camera, size: usize, headlight: bool) -> Shaded {
        let axes = camera.axes();
        let (right, up, toward) = axes;
        let half = count(size) / 2.0;
        self.shade_with(
            size,
            size,
            |p| {
                let d = sub(p, camera.center);
                [
                    half + dot(d, right) / camera.extent * half,
                    half - dot(d, up) / camera.extent * half,
                    dot(d, toward),
                ]
            },
            axes,
            headlight,
        )
    }

    /// Render with any projection to pixel x, pixel y and nearness.
    pub(crate) fn shade_with(
        &self,
        width: usize,
        height: usize,
        project: impl Fn(V3) -> [f64; 3],
        axes: (V3, V3, V3),
        headlight: bool,
    ) -> Shaded {
        let (right, up, toward) = axes;
        let n = width * height;
        let mut out = Shaded {
            width,
            height,
            covered: vec![false; n],
            shade: vec![0.0; n],
            normal: vec![[0.0; 3]; n],
            depth: vec![f64::NEG_INFINITY; n],
            backfacing: 0,
        };
        let normals = self.smooth_normals();
        let key = unit(add(
            add(scale(right, -0.45), scale(up, 0.6)),
            scale(toward, 0.75),
        ))
        .unwrap_or(toward);
        let fill = unit(add(
            add(scale(right, 0.6), scale(up, 0.1)),
            scale(toward, 0.5),
        ))
        .unwrap_or(toward);
        let half_vector = unit(add(key, toward)).unwrap_or(toward);
        let screen: BTreeMap<u64, [f64; 3]> = self
            .model
            .vertices
            .iter()
            .map(|(id, p)| (*id, project(*p)))
            .collect();
        let mut facing = vec![true; n];
        for corners in self.model.faces.values() {
            let s: Vec<([f64; 3], V3)> = corners
                .iter()
                .filter_map(|v| Some((*screen.get(v)?, normals.get(v).copied().unwrap_or(toward))))
                .collect();
            for k in 1..s.len().saturating_sub(1) {
                let tri = [s[0], s[k], s[k + 1]];
                raster(&mut out, &mut facing, tri);
            }
        }
        for i in 0..n {
            if !out.covered[i] {
                continue;
            }
            let mut nrm = out.normal[i];
            if !facing[i] {
                out.backfacing += 1;
            }
            if dot(nrm, toward) < 0.0 {
                nrm = scale(nrm, -1.0);
            }
            let lambert = dot(nrm, key).max(0.0);
            let fill_light = dot(nrm, fill).max(0.0);
            let spec = dot(nrm, half_vector).max(0.0).powi(24);
            out.shade[i] = if headlight {
                0.15 + 0.85 * dot(nrm, toward).max(0.0)
            } else {
                (0.16 + 0.68 * lambert + 0.22 * fill_light + 0.12 * spec).min(1.0)
            };
        }
        out
    }
}

// Both triangles include a shared edge. Evaluate its depth from the same
// endpoint in either winding so the third vertex cannot perturb a tie.
fn edge_depth(a: V3, b: V3, at: [f64; 2]) -> f64 {
    let axis = usize::from((a[1] - b[1]).abs() > (a[0] - b[0]).abs());
    let (lo, hi) = if a[axis] < b[axis] { (a, b) } else { (b, a) };
    let t = (at[axis] - lo[axis]) / (hi[axis] - lo[axis]);
    (1.0 - t) * lo[2] + t * hi[2]
}

pub(crate) fn raster(out: &mut Shaded, facing: &mut [bool], tri: [([f64; 3], V3); 3]) {
    let p = tri.map(|t| t.0);
    let area =
        (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
    if area.abs() < 1e-12 {
        return;
    }
    // Screen y grows downward, so a counter-clockwise face seen from the front
    // has a negative signed area here.
    let front = area < 0.0;
    let (cols, rows) = (out.width, out.height);
    let lo_x = p
        .iter()
        .map(|at| at[0])
        .fold(f64::INFINITY, f64::min)
        .max(0.0);
    let hi_x = p.iter().map(|at| at[0]).fold(f64::NEG_INFINITY, f64::max);
    let lo_y = p
        .iter()
        .map(|at| at[1])
        .fold(f64::INFINITY, f64::min)
        .max(0.0);
    let hi_y = p.iter().map(|at| at[1]).fold(f64::NEG_INFINITY, f64::max);
    let (Some(c0), Some(r0)) = (cell(lo_x, cols), cell(lo_y, rows)) else {
        return;
    };
    let c1 = cell(hi_x, cols).unwrap_or(cols.saturating_sub(1));
    let r1 = cell(hi_y, rows).unwrap_or(rows.saturating_sub(1));
    for row in r0..=r1 {
        for col in c0..=c1 {
            let at = [count(col) + 0.5, count(row) + 0.5];
            let edge = |a: [f64; 3], b: [f64; 3]| {
                (b[0] - a[0]) * (at[1] - a[1]) - (b[1] - a[1]) * (at[0] - a[0])
            };
            let e = [edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1])];
            if !(e.iter().all(|x| *x >= 0.0) || e.iter().all(|x| *x <= 0.0)) {
                continue;
            }
            let b = [e[0] / area, e[1] / area, e[2] / area];
            let depth = if let Some(k) = e.iter().position(|&v| v == 0.0) {
                edge_depth(p[(k + 1) % 3], p[(k + 2) % 3], at)
            } else {
                b[0] * p[0][2] + b[1] * p[1][2] + b[2] * p[2][2]
            };
            let i = row * cols + col;
            // At equal depth a visible front owns the silhouette.
            let visible = if front && !facing[i] {
                depth >= out.depth[i]
            } else {
                depth > out.depth[i]
            };
            if !visible {
                continue;
            }
            out.depth[i] = depth;
            out.covered[i] = true;
            facing[i] = front;
            let nrm = add(
                add(scale(tri[0].1, b[0]), scale(tri[1].1, b[1])),
                scale(tri[2].1, b[2]),
            );
            out.normal[i] = unit(nrm).unwrap_or(nrm);
        }
    }
}

impl Shaded {
    /// The image as a PNG: grey clay on a dark background, or world-space
    /// normals as colour.
    #[must_use]
    pub fn png(&self, normals: bool) -> Vec<u8> {
        crate::raster::png(&self.rgb(normals), self.width, self.height)
    }

    /// The image's RGB8 pixels, row-major, as `png` draws them.
    #[must_use]
    pub fn rgb(&self, normals: bool) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(self.width * self.height * 3);
        for i in 0..self.width * self.height {
            if !self.covered[i] {
                rgb.extend_from_slice(&[30, 32, 38]);
                continue;
            }
            let colour = if normals {
                self.normal[i].map(|c| byte((c * 0.5 + 0.5) * 255.0))
            } else {
                let v = self.shade[i] * 255.0;
                [byte(v), byte(v * 0.98), byte(v * 0.95)]
            };
            rgb.extend_from_slice(&colour);
        }
        rgb
    }
}

/// 0 to 255 without a lossy cast.
pub(crate) fn byte(value: f64) -> u8 {
    let v = value.clamp(0.0, 255.0);
    (0..=255u8).rev().find(|b| f64::from(*b) <= v).unwrap_or(0)
}
