//! A paint mask over the vertices, as Blender's sculpt mask.
//!
//! Each vertex holds a mask value from 0 (free) to 1 (protected); a vertex
//! with no value is free. Every brush dab and every `select_smooth` step is
//! scaled by `1 − mask`, so painting the mask with a soft brush and blurring
//! it lets an edit feather into a region instead of stopping at a hard line.
//! Each multires level keeps its own mask.

use std::collections::BTreeMap;

use crate::tip::Tip;
use crate::vec3::{length, sub, V3};
use crate::Mesh;

impl Mesh {
    /// How free a vertex is: `1 − mask`.
    #[must_use]
    pub fn freedom(&self, vertex: u64) -> f64 {
        1.0 - self.mask.get(&vertex).copied().unwrap_or(0.0)
    }

    /// Paint the mask toward `value` around `centre`: each vertex within
    /// `radius` moves `strength × weight` of the way there.
    ///
    /// # Errors
    /// A radius that is not positive, or a value or strength outside 0 to 1.
    pub fn mask_paint(
        &mut self,
        centre: V3,
        radius: f64,
        value: f64,
        strength: f64,
        tip: &Tip,
    ) -> Result<usize, String> {
        if !(radius.is_finite() && radius > 0.0) {
            return Err("the mask radius is above zero".into());
        }
        if !(0.0..=1.0).contains(&value) || !(0.0..=1.0).contains(&strength) {
            return Err("value and strength are 0 to 1".into());
        }
        let hits: Vec<(u64, f64)> = self
            .model
            .vertices
            .iter()
            .filter_map(|(v, p)| tip.weight(length(sub(*p, centre)), radius).map(|w| (*v, w)))
            .collect();
        for (v, w) in &hits {
            let old = self.mask.get(v).copied().unwrap_or(0.0);
            self.set_mask(*v, old + (value - old) * strength * w);
        }
        Ok(hits.len())
    }

    /// Set the mask of the selected vertices to `value`.
    ///
    /// # Errors
    /// Nothing selected, or a value outside 0 to 1.
    pub fn mask_selection(&mut self, value: f64) -> Result<usize, String> {
        if !(0.0..=1.0).contains(&value) {
            return Err("the mask value is 0 to 1".into());
        }
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let chosen: Vec<u64> = self.selection.vertices.iter().copied().collect();
        for v in &chosen {
            self.set_mask(*v, value);
        }
        Ok(chosen.len())
    }

    /// Protected becomes free and free becomes protected.
    pub fn mask_invert(&mut self) {
        let ids: Vec<u64> = self.model.vertices.keys().copied().collect();
        for v in ids {
            let m = self.freedom(v);
            self.set_mask(v, m);
        }
    }

    /// Soften the mask's edges: each pass sets every vertex to the mean of
    /// itself and its edge neighbours.
    ///
    /// # Errors
    /// More than 100 passes or none.
    pub fn mask_blur(&mut self, repeat: u32) -> Result<(), String> {
        if repeat == 0 || repeat > 100 {
            return Err("repeat is 1 to 100".into());
        }
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for e in self.all_edges() {
            around.entry(e[0]).or_default().push(e[1]);
            around.entry(e[1]).or_default().push(e[0]);
        }
        for _ in 0..repeat {
            let next: Vec<(u64, f64)> = self
                .model
                .vertices
                .keys()
                .map(|v| {
                    let near = around.get(v).map_or(&[][..], Vec::as_slice);
                    let own = self.mask.get(v).copied().unwrap_or(0.0);
                    let sum = near
                        .iter()
                        .map(|n| self.mask.get(n).copied().unwrap_or(0.0))
                        .sum::<f64>()
                        + own;
                    (*v, sum / crate::reference::count(near.len() + 1))
                })
                .collect();
            for (v, m) in next {
                self.set_mask(v, m);
            }
        }
        Ok(())
    }

    /// How many vertices carry some mask, and the mean over every vertex.
    #[must_use]
    pub fn mask_info(&self) -> (usize, f64) {
        let n = self.model.vertices.len().max(1);
        (
            self.mask.len(),
            self.mask.values().sum::<f64>() / crate::reference::count(n),
        )
    }

    pub(crate) fn set_mask(&mut self, vertex: u64, value: f64) {
        self.note_mask(vertex);
        let value = value.clamp(0.0, 1.0);
        if value <= 1e-12 {
            self.mask.remove(&vertex);
        } else {
            self.mask.insert(vertex, value);
        }
    }
}
