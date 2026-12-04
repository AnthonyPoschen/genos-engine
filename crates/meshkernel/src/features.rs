//! Parametric starter parts for facial features: low-poly blocks with clean
//! edge loops, added as named parts for the agent to shape with mesh ops and
//! then sculpt. They are starting points, not finished assets.
//!
//! - `eyeball`: a sphere with its poles on the view axis, so the loops ring
//!   the cornea and the iris can be cut on a loop.
//! - `lid_shell`: the front half of a slightly larger sphere with an almond
//!   opening, its loops running around the opening as lid margins; it sits
//!   over the eyeball as its own part.
//! - `nostril`: a squashed sphere for the alar wing, to tuck into the nose.
//! - `ear`: a flattened sphere standing on the side of the head, rim loops
//!   round its edge, to be shaped into helix and lobe.
//!
//! `facing` turns the feature about the vertical axis (degrees; 0 looks down
//! +z, 90 down +x), so the right ear faces 90 and the left −90.

use std::collections::BTreeSet;

use crate::primitives;
use crate::vec3::{add, V3};
use crate::{Change, Mesh};

/// One starter kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Eyeball,
    LidShell,
    Nostril,
    Ear,
}

impl Feature {
    /// # Errors
    /// An unknown name.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "eyeball" => Ok(Self::Eyeball),
            "lid_shell" => Ok(Self::LidShell),
            "nostril" => Ok(Self::Nostril),
            "ear" => Ok(Self::Ear),
            other => Err(format!(
                "feature is eyeball, lid_shell, nostril or ear, not {other}"
            )),
        }
    }
}

/// Turn a point made around +y into one around +z, scale it by `stretch`
/// (across, up, along the view), then turn it by `facing` about y.
fn place(p: V3, stretch: V3, facing: f64) -> V3 {
    // Poles from y onto z: (x, y, z) -> (x, -z, y).
    let q = [p[0] * stretch[0], -p[2] * stretch[1], p[1] * stretch[2]];
    let (s, c) = facing.to_radians().sin_cos();
    [q[0] * c + q[2] * s, q[1], -q[0] * s + q[2] * c]
}

impl Mesh {
    /// Add a starter part `kind` of `size` (its radius) at `centre`, named
    /// `name`, turned by `facing` degrees. Its faces are selected.
    ///
    /// # Errors
    /// A size that is not positive, or a name already used.
    pub fn add_feature(
        &mut self,
        kind: Feature,
        name: &str,
        centre: V3,
        size: f64,
        facing: f64,
    ) -> Result<Change, String> {
        if !(size.is_finite() && size > 0.0) {
            return Err("the feature size is above zero".into());
        }
        if self.parts.contains_key(name) {
            return Err(format!("{name} is already a part"));
        }
        let (mut block, stretch) = match kind {
            Feature::Eyeball => (primitives::uv_sphere(size, 16, 12)?, [1.0; 3]),
            Feature::LidShell => (primitives::uv_sphere(size * 1.12, 20, 14)?, [1.0; 3]),
            Feature::Nostril => (primitives::uv_sphere(size, 12, 8)?, [1.0, 0.7, 0.8]),
            Feature::Ear => (primitives::uv_sphere(size, 16, 10)?, [0.62, 1.0, 0.22]),
        };
        if kind == Feature::LidShell {
            // Keep the front half, less an almond opening around the view
            // axis (wider than tall): the lid margins.
            let r = size * 1.12;
            let drop: Vec<u64> = block
                .model
                .faces
                .iter()
                .filter(|(_, corners)| {
                    let n = crate::reference::count(corners.len());
                    let mid = corners.iter().fold([0.0; 3], |a, v| {
                        add(a, block.model.vertices.get(v).copied().unwrap_or([0.0; 3]))
                    });
                    let m = [mid[0] / n / r, mid[1] / n / r, mid[2] / n / r];
                    // Made around +y: y is the view axis here.
                    let behind = m[1] < 0.05;
                    let open = (m[0] / 0.62).powi(2) + (m[2] / 0.3).powi(2) < 1.0;
                    behind || open
                })
                .map(|(f, _)| *f)
                .collect();
            block.delete_faces(&drop)?;
        }
        for p in block.model.vertices.values_mut() {
            *p = add(place(*p, stretch, facing), centre);
        }
        let change = self.append(&block);
        let faces: Vec<u64> = change.added_faces.clone();
        self.add_part(name, None, &change.added_vertices, &faces)?;
        self.selection.mode = crate::select::Mode::Face;
        self.apply_selection(
            crate::select::SetOp::Set,
            BTreeSet::new(),
            BTreeSet::new(),
            faces.into_iter().collect(),
        );
        Ok(change)
    }
}
