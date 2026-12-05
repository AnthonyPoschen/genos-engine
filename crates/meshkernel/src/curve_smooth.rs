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
        self.smooth_curve_along(factor, repeat, false, 0.0)
    }

    /// [`Mesh::smooth_curve`], with two choices. `boundary` keeps the chain
    /// to open edges, so a rim vertex that also has edges to other selected
    /// rim vertices across a face (where a strip or bridge meets the rim)
    /// still counts as on the curve and moves. `carry` (world units, 0 for
    /// none) moves the unselected surface within that reach of a moved
    /// chain vertex by a smooth share of its move, on the same connected
    /// piece only, so the faces beside the rim follow it rather than fold.
    ///
    /// # Errors
    /// As [`Mesh::smooth_curve`], or a carry under zero.
    pub fn smooth_curve_along(
        &mut self,
        factor: f64,
        repeat: u32,
        boundary: bool,
        carry: f64,
    ) -> Result<usize, String> {
        if !(factor > 0.0 && factor <= 1.0) {
            return Err("the factor is above 0, up to 1".into());
        }
        if repeat == 0 || repeat > 1000 {
            return Err("repeat is 1 to 1000".into());
        }
        if !(carry >= 0.0 && carry.is_finite()) {
            return Err("carry is 0 or more, in world units".into());
        }
        let chosen = self.selection.vertices.clone();
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
            }
        }
        let edges: BTreeSet<[u64; 2]> = uses
            .iter()
            .filter(|(k, n)| {
                chosen.contains(&k[0]) && chosen.contains(&k[1]) && (!boundary || **n == 1)
            })
            .map(|(k, _)| *k)
            .collect();
        let before: BTreeMap<u64, [f64; 3]> = chosen
            .iter()
            .filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p)))
            .collect();
        let on = self.smooth_chain(&edges, factor, repeat, true)?;
        if carry > 0.0 {
            let moves: Vec<([f64; 3], [f64; 3])> = before
                .iter()
                .filter_map(|(v, p)| self.model.vertices.get(v).map(|q| (*p, sub(*q, *p))))
                .filter(|(_, d)| d.iter().any(|c| c.abs() > 0.0))
                .collect();
            // The connected piece the chain is on.
            let mut nbrs: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
            for c in self.model.faces.values() {
                for (i, &a) in c.iter().enumerate() {
                    let b = c[(i + 1) % c.len()];
                    nbrs.entry(a).or_default().push(b);
                    nbrs.entry(b).or_default().push(a);
                }
            }
            let mut piece: BTreeSet<u64> = before.keys().copied().collect();
            let mut stack: Vec<u64> = piece.iter().copied().collect();
            while let Some(v) = stack.pop() {
                for n in nbrs.get(&v).into_iter().flatten() {
                    if piece.insert(*n) {
                        stack.push(*n);
                    }
                }
            }
            let mut planned = Vec::new();
            for v in piece.iter().filter(|v| !chosen.contains(v)) {
                let Some(p) = self.model.vertices.get(v).copied() else {
                    continue;
                };
                let near = moves
                    .iter()
                    .map(|(at, d)| (crate::vec3::length(sub(p, *at)), *d))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((gap, d)) = near {
                    if gap < carry {
                        let t = 1.0 - gap / carry;
                        planned.push((*v, add(p, scale(d, t * t * (3.0 - 2.0 * t)))));
                    }
                }
            }
            for (v, q) in planned {
                self.model.vertices.insert(v, q);
            }
        }
        Ok(on)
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
        self.round_loops(&outline, repeat)
    }

    /// Round each closed loop of `edges`: Laplacian steps (which remove
    /// stairs of any length, unlike Taubin's long-wave passband), then each
    /// loop is scaled about its centroid back to its old mean radius, so the
    /// patch keeps its size.
    fn round_loops(&mut self, edges: &BTreeSet<[u64; 2]>, repeat: u32) -> Result<usize, String> {
        let mut next: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for [a, b] in edges {
            next.entry(*a).or_default().push(*b);
            next.entry(*b).or_default().push(*a);
        }
        let mut seen = BTreeSet::new();
        let mut loops: Vec<Vec<u64>> = Vec::new();
        for start in next.keys() {
            if !seen.insert(*start) {
                continue;
            }
            let mut group = vec![*start];
            let mut at = 0;
            while at < group.len() {
                for n in next.get(&group[at]).into_iter().flatten() {
                    if seen.insert(*n) {
                        group.push(*n);
                    }
                }
                at += 1;
            }
            loops.push(group);
        }
        let spread = |mesh: &Self, group: &[u64]| -> ([f64; 3], f64) {
            let points: Vec<[f64; 3]> = group
                .iter()
                .filter_map(|v| mesh.model.vertices.get(v).copied())
                .collect();
            let n = f64::from(u32::try_from(points.len().max(1)).unwrap_or(u32::MAX));
            let centre = scale(points.iter().fold([0.0; 3], |acc, p| add(acc, *p)), 1.0 / n);
            let radius = points
                .iter()
                .map(|p| crate::vec3::length(sub(*p, centre)))
                .sum::<f64>()
                / n;
            (centre, radius)
        };
        let before: Vec<f64> = loops.iter().map(|g| spread(self, g).1).collect();
        let moved = self.smooth_chain(edges, 0.5, repeat, false)?;
        for (group, old) in loops.iter().zip(before) {
            let (centre, now) = spread(self, group);
            if now <= f64::EPSILON {
                continue;
            }
            let grow = old / now;
            for v in group {
                if next.get(v).is_some_and(|n| n.len() == 2) {
                    if let Some(p) = self.model.vertices.get(v).copied() {
                        let back = add(
                            centre,
                            scale(sub(p, centre), 1.0 + (grow - 1.0) * self.freedom(*v)),
                        );
                        self.model.vertices.insert(*v, back);
                    }
                }
            }
        }
        Ok(moved)
    }

    /// Smooth the chains made of `edges` as curves: a vertex with exactly
    /// two of the edges moves toward their other ends' midpoint. `taubin`
    /// adds the inflating step that keeps volume; without it, plain Laplacian.
    fn smooth_chain(
        &mut self,
        edges: &BTreeSet<[u64; 2]>,
        factor: f64,
        repeat: u32,
        taubin: bool,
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
            let steps: &[f64] = if taubin { &[factor, mu] } else { &[factor] };
            for &step in steps {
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
