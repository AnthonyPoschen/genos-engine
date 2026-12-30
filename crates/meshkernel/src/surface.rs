//! UV projections: texture coordinates from the shape, one set per face corner.

use std::collections::BTreeMap;

use crate::vec3::{newell, V3};
use crate::Mesh;

/// How faces are flattened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    /// Every face along one axis (0 x, 1 y, 2 z). Faces on the far side come out mirrored.
    Planar(usize),
    /// Each face along the axis its normal points along most, turned so no
    /// face is mirrored.
    Box,
}

/// The two axes a projection along `axis` keeps, as (u, v).
fn axes(axis: usize) -> (usize, usize) {
    match axis {
        0 => (2, 1),
        1 => (0, 2),
        _ => (0, 1),
    }
}

fn area(uv: &[[f64; 2]]) -> f64 {
    let mut twice = 0.0;
    for (i, a) in uv.iter().enumerate() {
        let b = uv[(i + 1) % uv.len()];
        twice += a[0] * b[1] - b[0] * a[1];
    }
    twice * 0.5
}

fn dominant(normal: V3) -> usize {
    let a = normal.map(f64::abs);
    if a[0] >= a[1] && a[0] >= a[2] {
        0
    } else if a[1] >= a[2] {
        1
    } else {
        2
    }
}

impl Mesh {
    /// Give faces UVs by projecting their corners, `size` mesh units to one
    /// UV unit. Replaces any UVs the faces had. `faces` empty means every face.
    ///
    /// # Errors
    /// A face does not exist, `size` is not above zero, or the axis is not 0 to 2.
    pub fn project_uvs(&mut self, faces: &[u64], projection: Projection, size: f64) -> Result<(), String> {
        self.project_uvs_with_flip(faces, projection, size, false)
    }

    pub(crate) fn project_uvs_with_flip(
        &mut self,
        faces: &[u64],
        projection: Projection,
        size: f64,
        flip_v: bool,
    ) -> Result<(), String> {
        if size.is_nan() || size <= 0.0 {
            return Err("the UV size is above zero".into());
        }
        if matches!(projection, Projection::Planar(axis) if axis > 2) {
            return Err("the axis is 0 (x), 1 (y) or 2 (z)".into());
        }
        let ids: Vec<u64> = if faces.is_empty() { self.model.faces.keys().copied().collect() } else { faces.to_vec() };
        let mut made: BTreeMap<u64, BTreeMap<u64, [f64; 2]>> = BTreeMap::new();
        // The side of the box each face takes: its axis, and whether its UVs were mirrored.
        let mut facing: BTreeMap<u64, (usize, bool)> = BTreeMap::new();
        for &id in &ids {
            let corners = self.face(id)?.clone();
            let points = self.corner_points(&corners)?;
            let axis = match projection {
                Projection::Planar(axis) => axis,
                Projection::Box => dominant(newell(&points)),
            };
            let (u, v) = axes(axis);
            let mut uv: Vec<[f64; 2]> = points.iter().map(|p| [p[u] / size, p[v] / size]).collect();
            let flipped = matches!(projection, Projection::Box) && area(&uv) < 0.0;
            if flipped {
                for pair in &mut uv {
                    pair[0] = -pair[0];
                }
            }
            if flip_v {
                for pair in &mut uv {
                    pair[1] = 1.0 - pair[1];
                }
            }
            facing.insert(id, (axis, flipped));
            made.insert(id, corners.into_iter().zip(uv).collect());
        }
        if matches!(projection, Projection::Box) {
            // A box projection cuts the surface where two faces take different
            // sides: without a seam there the pack sees one island whose sides
            // overlap in UV.
            let mut across: BTreeMap<(u64, u64), Vec<u64>> = BTreeMap::new();
            for &id in &ids {
                let corners = self.face(id)?;
                for (i, &a) in corners.iter().enumerate() {
                    let b = corners[(i + 1) % corners.len()];
                    across.entry((a.min(b), a.max(b))).or_default().push(id);
                }
            }
            for (edge, sharing) in across {
                if let [f, g] = sharing[..] {
                    if facing.get(&f) != facing.get(&g) {
                        self.seams.insert([edge.0, edge.1]);
                    }
                }
            }
        }
        self.model.uvs.extend(made);
        Ok(())
    }
}
