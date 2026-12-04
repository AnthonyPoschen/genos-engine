//! A nostril (or any small blind opening) cut into an underside: pick the
//! faces round a point that face the opening's way, inset them as one
//! region so a rim ring circles the hole, and push the inner faces in.

use std::collections::BTreeSet;

use crate::select::{Mode, SetOp};
use crate::vec3::{add, cross, dot, scale, sub, unit, V3};
use crate::{Change, Mesh};

/// The cut: `centre` on the surface, `facing` the way the opening points
/// (the surface normal there when `None`), `across` and `along` the
/// opening's half-widths, `depth` how far in, all in world units.
#[derive(Clone, Copy, Debug)]
pub struct Nostril {
    pub centre: V3,
    pub facing: Option<V3>,
    pub across: f64,
    pub along: f64,
    pub depth: f64,
}

impl Mesh {
    /// Cut a nostril; the inner (floor) faces are selected after.
    ///
    /// # Errors
    /// Sizes that are not positive, or no faces round the point face the
    /// opening's way (build the underside first: an opening cut into a
    /// slope faces the wrong way).
    pub fn nostril_cut(&mut self, cut: Nostril) -> Result<Change, String> {
        if !(cut.across > 0.0 && cut.along > 0.0 && cut.depth > 0.0) {
            return Err("across, along and depth are above zero".into());
        }
        let facing = if let Some(given) = cut.facing {
            unit(given).ok_or("facing has no length")?
        } else {
            let nearest = self.vertex_nearest(cut.centre).ok_or("the mesh is empty")?;
            unit(self.vertex_normal(nearest)).ok_or("no surface normal at the point")?
        };
        let side = unit(cross(facing, [0.0, 0.0, 1.0])).or_else(|| unit(cross(facing, [1.0, 0.0, 0.0]))).ok_or("facing has no length")?;
        let ahead = unit(cross(side, facing)).ok_or("facing has no length")?;
        let chosen: BTreeSet<u64> = self
            .model
            .faces
            .iter()
            .filter_map(|(f, corners)| {
                let pts: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
                let count = f64::from(u32::try_from(pts.len().max(1)).unwrap_or(1));
                let mid = scale(pts.iter().fold([0.0; 3], |sum, p| add(sum, *p)), 1.0 / count);
                let offset = sub(mid, cut.centre);
                let across = dot(offset, side) / cut.across;
                let along = dot(offset, ahead) / cut.along;
                let height = dot(offset, facing);
                let normal = self.face_normal(*f)?;
                (across * across + along * along <= 1.0 && height.abs() <= cut.across.max(cut.along) && dot(normal, facing) > 0.5).then_some(*f)
            })
            .collect();
        if chosen.is_empty() {
            return Err("no faces round the point face the opening's way: build the underside first, or subdivide there".into());
        }
        self.selection.mode = Mode::Face;
        self.apply_selection(SetOp::Set, BTreeSet::new(), BTreeSet::new(), chosen);
        let rim = 0.3 * cut.across.min(cut.along);
        let mut change = self.inset_region(rim)?;
        let pushed = self.extrude_selection(cut.depth, Some(scale(facing, -cut.depth)))?;
        change.added_vertices.extend(pushed.added_vertices);
        change.added_faces.extend(pushed.added_faces);
        change.removed_faces.extend(pushed.removed_faces);
        change.removed_vertices.extend(pushed.removed_vertices);
        Ok(change)
    }
}
