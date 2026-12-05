//! Fading an edit out toward the selection's edge: a vertex on the edge of
//! the selection keeps its old place, one `fade` or more inside (measured
//! along edges) takes the edit in full, and those between blend smoothly, so
//! a smoothed or moved patch leaves no seam or sawtooth where it stops.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use crate::vec3::{add, length, scale, sub};
use crate::Mesh;

impl Mesh {
    /// Blend each selected vertex between `before` and where it is now, by
    /// its distance inside the selection over `fade`.
    pub(crate) fn fade_to_selection_edge(&mut self, before: &BTreeMap<u64, [f64; 3]>, fade: f64) {
        let inside = &self.selection.vertices;
        let mut links: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                links.entry(a).or_default().insert(b);
                links.entry(b).or_default().insert(a);
            }
        }
        let mut depth: BTreeMap<u64, f64> = inside
            .iter()
            .filter(|v| {
                links
                    .get(v)
                    .is_some_and(|n| n.iter().any(|m| !inside.contains(m)))
            })
            .map(|v| (*v, 0.0))
            .collect();
        // Distances are never negative, so their bits sort like the numbers.
        let mut heap: BinaryHeap<(std::cmp::Reverse<u64>, u64)> = depth
            .keys()
            .map(|v| (std::cmp::Reverse(0.0_f64.to_bits()), *v))
            .collect();
        while let Some((_, v)) = heap.pop() {
            let (Some(&d), Some(p)) = (depth.get(&v), before.get(&v)) else {
                continue;
            };
            for n in links
                .get(&v)
                .into_iter()
                .flatten()
                .filter(|n| inside.contains(n))
            {
                let Some(q) = before.get(n) else { continue };
                let nd = d + length(sub(*q, *p));
                if nd < fade && depth.get(n).is_none_or(|old| nd < *old) {
                    depth.insert(*n, nd);
                    heap.push((std::cmp::Reverse(nd.to_bits()), *n));
                }
            }
        }
        for (v, d) in depth {
            let (Some(old), Some(now)) = (before.get(&v), self.model.vertices.get(&v).copied())
            else {
                continue;
            };
            let u = (d / fade).clamp(0.0, 1.0);
            let w = u * u * (3.0 - 2.0 * u);
            self.model
                .vertices
                .insert(v, add(*old, scale(sub(now, *old), w)));
        }
    }
}
