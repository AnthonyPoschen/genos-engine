//! Automatic cuts: split an island that unwraps with more distortion than
//! the limits allow, and unwrap the halves again.
//!
//! An island is split by the plane through its middle, across its longest
//! direction; the edges between the two sides become seams. A sphere unwraps
//! with stretch and density limits that one seam cannot meet, and two
//! hemispheres meet them. The split is crude on purpose: it is bounded, it
//! says what it did, and an island it cannot bring inside the limits in
//! [`ROUNDS`] rounds is reported, not hidden.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::uv::check;
use genos_meshcheck::Model;

use crate::vec3::{dot, scale, sub, V3};
use crate::Mesh;

/// The most times an island is split again.
const ROUNDS: usize = 4;

/// What an unwrap must stay inside, per island.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// UV stretch, 95th percentile of the faces.
    pub stretch: f64,
    /// Texel density, largest over smallest.
    pub density_ratio: f64,
}

impl Default for Limits {
    /// The plan's limits.
    fn default() -> Self {
        Self {
            stretch: 2.0,
            density_ratio: 3.0,
        }
    }
}

/// What a bounded unwrap did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unwrap {
    pub islands: usize,
    /// The edges that were made seams.
    pub cuts: Vec<[u64; 2]>,
    /// Islands still outside the limits after the last round.
    pub unmet: usize,
}

impl Mesh {
    /// Unwrap `faces` (empty means every face) as [`Mesh::unwrap_uvs`] does,
    /// then split each island that is outside `limits` and unwrap again,
    /// up to four times.
    ///
    /// # Errors
    /// As [`Mesh::unwrap_uvs`].
    pub fn unwrap_uvs_within(&mut self, faces: &[u64], limits: Limits) -> Result<Unwrap, String> {
        let selected: Vec<u64> = if faces.is_empty() {
            self.model.faces.keys().copied().collect()
        } else {
            faces.to_vec()
        };
        let mut cuts: Vec<[u64; 2]> = Vec::new();
        for round in 0..=ROUNDS {
            self.unwrap_uvs(&selected)?;
            let failing: Vec<Vec<u64>> = self
                .islands(&selected)?
                .into_iter()
                .filter(|island| !self.within(island, limits))
                .collect();
            if failing.is_empty() || round == ROUNDS {
                return Ok(Unwrap {
                    islands: self.islands(&selected)?.len(),
                    cuts,
                    unmet: failing.len(),
                });
            }
            let mut split_any = false;
            for island in &failing {
                let made = self.split(island);
                split_any |= !made.is_empty();
                cuts.extend(made);
            }
            if !split_any {
                return Ok(Unwrap {
                    islands: self.islands(&selected)?.len(),
                    cuts,
                    unmet: failing.len(),
                });
            }
        }
        Err("unreachable".into())
    }

    /// Whether the island's mapped faces are inside the limits.
    fn within(&self, island: &[u64], limits: Limits) -> bool {
        let model = Model {
            vertices: self.model.vertices.clone(),
            faces: island
                .iter()
                .filter_map(|f| self.model.faces.get(f).map(|c| (*f, c.clone())))
                .collect(),
            uvs: island
                .iter()
                .filter_map(|f| self.model.uvs.get(f).map(|u| (*f, u.clone())))
                .collect(),
            ..Model::default()
        };
        let uv = check(&model, Some(1.0));
        let ratio = uv.density.as_ref().map_or(1.0, |d| d.ratio);
        uv.stretch_p95 <= limits.stretch && ratio <= limits.density_ratio
    }

    /// Cut the island across its longest direction; the edges made seams.
    fn split(&mut self, island: &[u64]) -> Vec<[u64; 2]> {
        let middle = |id: &u64| -> Option<V3> {
            let corners = self.model.faces.get(id)?;
            let sum = corners
                .iter()
                .filter_map(|v| self.model.vertices.get(v))
                .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
            Some(scale(
                sum,
                1.0 / f64::from(u32::try_from(corners.len()).unwrap_or(u32::MAX)),
            ))
        };
        let points: Vec<(u64, V3)> = island
            .iter()
            .filter_map(|id| middle(id).map(|p| (*id, p)))
            .collect();
        let mean = scale(
            points.iter().fold([0.0; 3], |s, (_, p)| {
                [s[0] + p[0], s[1] + p[1], s[2] + p[2]]
            }),
            1.0 / f64::from(u32::try_from(points.len()).unwrap_or(u32::MAX)).max(1.0),
        );
        // The longest direction: power iteration on the covariance of the face middles.
        let mut axis = [1.0, 0.7, 0.3];
        for _ in 0..40 {
            let mut next = [0.0; 3];
            for (_, p) in &points {
                let d = sub(*p, mean);
                let along = dot(d, axis);
                next = [
                    next[0] + d[0] * along,
                    next[1] + d[1] * along,
                    next[2] + d[2] * along,
                ];
            }
            let size = dot(next, next).sqrt();
            if size < 1e-300 {
                return Vec::new();
            }
            axis = scale(next, 1.0 / size);
        }
        let side: BTreeMap<u64, bool> = points
            .iter()
            .map(|(id, p)| (*id, dot(sub(*p, mean), axis) >= 0.0))
            .collect();
        if side.values().all(|s| *s) || side.values().all(|s| !*s) {
            return Vec::new();
        }
        let mut meeting: BTreeMap<[u64; 2], BTreeSet<bool>> = BTreeMap::new();
        for id in island {
            let (Some(corners), Some(&which)) = (self.model.faces.get(id), side.get(id)) else {
                continue;
            };
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                meeting
                    .entry([a.min(b), a.max(b)])
                    .or_default()
                    .insert(which);
            }
        }
        let cut: Vec<[u64; 2]> = meeting
            .into_iter()
            .filter(|(e, sides)| sides.len() == 2 && !self.seams.contains(e))
            .map(|(e, _)| e)
            .collect();
        self.seams.extend(cut.iter().copied());
        cut
    }
}
