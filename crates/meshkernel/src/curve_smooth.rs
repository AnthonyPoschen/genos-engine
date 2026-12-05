//! Smoothing a chain of edges as a curve: a hole's rim, a crease, a panel
//! line or a silhouette loop. Each selected vertex with exactly two selected
//! neighbours along edges moves toward their midpoint; ends and branch
//! points stay. Taubin steps (shrink, then grow back) keep a closed loop's
//! size. Unlike `select_smooth`, open borders are not pinned.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, lerp, scale, sub};
use crate::Mesh;

impl Mesh {
    /// Smooth the selected edge chains as curves, `repeat` Taubin steps of
    /// `factor`. Returns how many vertices were on a chain.
    ///
    /// # Errors
    /// A factor outside 0 to 1, a repeat outside 1 to 1000, or no selected
    /// vertex with two selected neighbours.
    pub fn smooth_curve(&mut self, factor: f64, repeat: u32) -> Result<usize, String> {
        if !(factor > 0.0 && factor <= 1.0) {
            return Err("the factor is above 0, up to 1".into());
        }
        if repeat == 0 || repeat > 1000 {
            return Err("repeat is 1 to 1000".into());
        }
        let chosen = &self.selection.vertices;
        let mut next: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                if chosen.contains(&a) && chosen.contains(&b) {
                    next.entry(a).or_default().insert(b);
                    next.entry(b).or_default().insert(a);
                }
            }
        }
        let chain: Vec<(u64, [u64; 2])> = next
            .iter()
            .filter_map(|(v, n)| {
                let mut it = n.iter();
                match (it.next(), it.next(), it.next()) {
                    (Some(&a), Some(&b), None) => Some((*v, [a, b])),
                    _ => None,
                }
            })
            .collect();
        if chain.is_empty() {
            return Err(
                "no selected vertex has two selected neighbours: select an edge chain".into(),
            );
        }
        let mu = -1.0 / (1.0 / factor - 0.1);
        for _ in 0..repeat {
            for step in [factor, mu] {
                let moves: Vec<(u64, [f64; 3])> = chain
                    .iter()
                    .filter_map(|(v, [a, b])| {
                        let p = *self.model.vertices.get(v)?;
                        let mid = lerp(
                            *self.model.vertices.get(a)?,
                            *self.model.vertices.get(b)?,
                            0.5,
                        );
                        Some((*v, add(p, scale(sub(mid, p), step * self.freedom(*v)))))
                    })
                    .collect();
                for (v, p) in moves {
                    self.model.vertices.insert(v, p);
                }
            }
        }
        Ok(chain.len())
    }
}
