//! Knife project: an outline drawn in a view (or traced on a region's
//! reference) is cast onto the surface along the view and cut in, as
//! Blender's Knife Project. Used for a panel seam, a decal edge, or the
//! border of an opening drawn from a reference.

use crate::shade::Camera;
use crate::vec3::{add, length, scale, sub, V3};
use crate::Mesh;

impl Mesh {
    /// The points where `outline` (`[right, up]` offsets in `camera`'s
    /// view) meets the surface first along the view, one about every
    /// `spacing` of view distance so a cut through them follows the curve.
    /// `closed` joins the last point back to the first. Points that miss
    /// the surface are left out.
    ///
    /// # Errors
    /// Fewer than two outline points, a spacing that is not above zero, or
    /// fewer than two of the points reach the surface.
    pub fn project_outline(
        &self,
        camera: &Camera,
        outline: &[[f64; 2]],
        closed: bool,
        spacing: f64,
    ) -> Result<Vec<V3>, String> {
        if outline.len() < 2 {
            return Err("the outline needs at least two points".into());
        }
        if spacing.is_nan() || spacing <= 0.0 {
            return Err("the spacing is above zero".into());
        }
        let (right, up, toward) = camera.axes();
        let mut path: Vec<[f64; 2]> = outline.to_vec();
        if closed {
            path.push(outline[0]);
        }
        let mut dense: Vec<[f64; 2]> = Vec::new();
        for pair in path.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = (length([b[0] - a[0], b[1] - a[1], 0.0]) / spacing)
                .ceil()
                .clamp(1.0, 2000.0);
            let mut k = 0.0;
            while k < steps {
                let t = k / steps;
                dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                k += 1.0;
            }
        }
        dense.push(path[path.len() - 1]);
        let hits: Vec<V3> = dense
            .iter()
            .filter_map(|p| {
                let at = add(camera.center, add(scale(right, p[0]), scale(up, p[1])));
                self.cast_toward(at, toward).map(|h| h.point)
            })
            .collect();
        let mut unique: Vec<V3> = Vec::new();
        for p in hits {
            if unique.last().is_none_or(|q| length(sub(p, *q)) > 1e-9) {
                unique.push(p);
            }
        }
        if unique.len() < 2 {
            return Err("the outline misses the surface from this view".into());
        }
        Ok(unique)
    }
}
