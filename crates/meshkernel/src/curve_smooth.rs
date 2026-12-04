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
        let mut edges: BTreeSet<[u64; 2]> = BTreeSet::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                if chosen.contains(&a) && chosen.contains(&b) {
                    edges.insert(if a < b { [a, b] } else { [b, a] });
                }
            }
        }
        self.smooth_chain(&edges, factor, repeat)
    }

    /// Smooth the outline of the selected faces (the edges used by exactly
    /// one of them) as a curve, `repeat` steps, so an inset or extrude cut
    /// from a coarse or mixed triangle and quad patch gets a round edge, not
    /// a staircase. The face selection stays. Returns the outline's size.
    ///
    /// # Errors
    /// No faces selected, or a repeat outside 1 to 1000.
    pub fn round_outline(&mut self, repeat: u32) -> Result<usize, String> {
        if self.selection.faces.is_empty() {
            return Err("round_outline needs selected faces".into());
        }
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for f in &self.selection.faces {
            if let Some(c) = self.model.faces.get(f) {
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
                }
            }
        }
        let outline: BTreeSet<[u64; 2]> = uses
            .into_iter()
            .filter(|(_, n)| *n == 1)
            .map(|(e, _)| e)
            .collect();
        self.smooth_chain(&outline, 0.5, repeat)
    }

    /// Smooth the chains made of `edges` as curves: a vertex with exactly
    /// two of the edges moves toward their other ends' midpoint.
    fn smooth_chain(
        &mut self,
        edges: &BTreeSet<[u64; 2]>,
        factor: f64,
        repeat: u32,
    ) -> Result<usize, String> {
        if !(factor > 0.0 && factor <= 1.0) {
            return Err("the factor is above 0, up to 1".into());
        }
        if repeat == 0 || repeat > 1000 {
            return Err("repeat is 1 to 1000".into());
        }
        let mut next: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for [a, b] in edges {
            next.entry(*a).or_default().insert(*b);
            next.entry(*b).or_default().insert(*a);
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
