//! Shaping a rim by a profile that varies around it: an ear's helix, a
//! wheel arch lip, a leaf's edge, a cup's pouring lip. The rim is one edge
//! chain (the selected edges, or the outline of the selected faces). Each
//! rim vertex gets a parameter `t` from 0 to 1 by arc length, starting at the
//! vertex nearest `start`, and moves by `height(t)` along the surface normal
//! plus `width(t)` outward from the rim's centre, in the rim's plane. The
//! surface within `falloff` (measured along edges) follows smoothly, so the
//! change blends in. Profiles are keyed `[[t, value], ...]`, interpolated
//! smoothly, and wrap around on a closed rim.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use crate::vec3::{add, centroid, cross, dot, length, newell, scale, sub, unit};
use crate::Mesh;

/// A value that varies around a rim.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    keys: Vec<(f64, f64)>,
}

impl Profile {
    /// Keys as `(t, value)`, `t` in 0..=1.
    ///
    /// # Errors
    /// No keys, or a `t` outside 0..=1 or not finite.
    pub fn new(mut keys: Vec<(f64, f64)>) -> Result<Self, String> {
        if keys.is_empty() {
            return Err("a profile needs at least one [t, value] key".into());
        }
        if keys
            .iter()
            .any(|(t, v)| !(0.0..=1.0).contains(t) || !v.is_finite())
        {
            return Err("each key is [t from 0 to 1, a finite value]".into());
        }
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Self { keys })
    }

    /// The value at `t`, eased between keys; past the last key it eases back
    /// to the first when `closed`, else it holds.
    #[must_use]
    pub fn at(&self, t: f64, closed: bool) -> f64 {
        let ease = |a: f64, b: f64, u: f64| a + (b - a) * (u * u * (3.0 - 2.0 * u));
        let first = self.keys[0];
        let last = self.keys[self.keys.len() - 1];
        if let Some(i) = self
            .keys
            .windows(2)
            .position(|w| t >= w[0].0 && t <= w[1].0)
        {
            let (a, b) = (self.keys[i], self.keys[i + 1]);
            let span = b.0 - a.0;
            return if span > 0.0 {
                ease(a.1, b.1, (t - a.0) / span)
            } else {
                a.1
            };
        }
        if !closed {
            return if t < first.0 { first.1 } else { last.1 };
        }
        let span = first.0 + 1.0 - last.0;
        if span <= 0.0 {
            return first.1;
        }
        let u = if t > last.0 {
            t - last.0
        } else {
            t + 1.0 - last.0
        };
        ease(last.1, first.1, u / span)
    }
}

/// What `loop_profile` moves.
pub struct LoopProfile {
    pub height: Option<Profile>,
    pub width: Option<Profile>,
    pub start: [f64; 3],
    /// A point the rim heads toward from `start`, setting which way round
    /// `t` runs; mirrored rims given mirrored points run mirrored.
    pub toward: Option<[f64; 3]>,
    pub reverse: bool,
    pub falloff: f64,
    /// Heights, widths and falloff are fractions of the rim's span (its mean
    /// diameter), not world units, so they fit the feature at any size.
    pub relative: bool,
}

impl Mesh {
    /// The selected edges, or the outline of the selected faces.
    fn rim_edges(&self) -> BTreeSet<[u64; 2]> {
        if self.selection.faces.is_empty() {
            self.selection.edges.clone()
        } else {
            let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
            for f in &self.selection.faces {
                if let Some(c) = self.model.faces.get(f) {
                    for i in 0..c.len() {
                        let (a, b) = (c[i], c[(i + 1) % c.len()]);
                        *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
                    }
                }
            }
            uses.into_iter()
                .filter(|(_, n)| *n == 1)
                .map(|(e, _)| e)
                .collect()
        }
    }

    /// The rim: selected edges, else the outline of selected faces, ordered
    /// from the vertex nearest `start`. Returns the order and whether it closes.
    fn rim(
        &self,
        start: [f64; 3],
        toward: Option<[f64; 3]>,
        reverse: bool,
    ) -> Result<(Vec<u64>, bool), String> {
        let edges = self.rim_edges();
        let mut next: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for [a, b] in &edges {
            next.entry(*a).or_default().push(*b);
            next.entry(*b).or_default().push(*a);
        }
        if next.is_empty() {
            return Err("loop_profile needs a selected edge chain or face patch".into());
        }
        // Several loops (an annulus has two): keep the one nearest `start`.
        let near = |v: &u64| {
            self.model
                .vertices
                .get(v)
                .map_or(f64::MAX, |p| length(sub(*p, start)))
        };
        let seed = next
            .keys()
            .copied()
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .ok_or("empty rim")?;
        let mut piece = BTreeSet::from([seed]);
        let mut queue = vec![seed];
        while let Some(v) = queue.pop() {
            for n in next.get(&v).into_iter().flatten() {
                if piece.insert(*n) {
                    queue.push(*n);
                }
            }
        }
        next.retain(|v, _| piece.contains(v));
        if next.values().any(|n| n.len() > 2) {
            return Err(
                "the rim branches: select one edge chain (no vertex with three rim edges)".into(),
            );
        }
        let ends: Vec<u64> = next
            .iter()
            .filter(|(_, n)| n.len() == 1)
            .map(|(v, _)| *v)
            .collect();
        let closed = ends.is_empty();
        if !closed && ends.len() != 2 {
            return Err("select one edge chain: it has more than two ends".into());
        }
        let first = if closed {
            next.keys()
                .copied()
                .min_by(|a, b| near(a).total_cmp(&near(b)))
        } else {
            ends.iter()
                .copied()
                .min_by(|a, b| near(a).total_cmp(&near(b)))
        }
        .ok_or("empty rim")?;
        let mut order = vec![first];
        let mut prev = None;
        let mut at = first;
        loop {
            let options = &next[&at];
            let toward_pick = toward.filter(|_| prev.is_none() && closed).and_then(|aim| {
                let gap = |v: &u64| {
                    self.model
                        .vertices
                        .get(v)
                        .map_or(f64::MAX, |p| length(sub(*p, aim)))
                };
                options.iter().min_by(|a, b| gap(a).total_cmp(&gap(b)))
            });
            let pick = if let Some(n) = toward_pick {
                Some(n)
            } else if prev.is_none() && closed && reverse {
                options.last()
            } else {
                options.iter().find(|n| Some(**n) != prev)
            };
            let Some(&n) = pick else { break };
            if n == first {
                break;
            }
            order.push(n);
            prev = Some(at);
            at = n;
            if order.len() > next.len() {
                break;
            }
        }
        if order.len() != next.len() {
            return Err("select one edge chain: the rim is in more than one piece".into());
        }
        if !closed && reverse {
            order.reverse();
        }
        Ok((order, closed))
    }

    /// Move the rim by the profiles; the surface within `falloff` follows.
    /// Returns how many vertices moved and the rim's span (mean diameter).
    ///
    /// # Errors
    /// No rim, a branching or broken rim, or neither profile given.
    pub fn loop_profile(&mut self, spec: &LoopProfile) -> Result<(usize, f64), String> {
        if spec.height.is_none() && spec.width.is_none() {
            return Err("give height or width (or both) as [[t, value], ...]".into());
        }
        if !(spec.falloff >= 0.0 && spec.falloff.is_finite()) {
            return Err("falloff is 0 or more, in world units".into());
        }
        let (order, closed) = self.rim(spec.start, spec.toward, spec.reverse)?;
        let points: Vec<[f64; 3]> = order
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        let centre = centroid(&points);
        let plane = unit(newell(&points)).unwrap_or([0.0, 0.0, 1.0]);
        let span = 2.0 * points.iter().map(|p| length(sub(*p, centre))).sum::<f64>()
            / f64::from(u32::try_from(points.len().max(1)).unwrap_or(u32::MAX));
        let unit_size = if spec.relative { span } else { 1.0 };
        let falloff = spec.falloff * unit_size;
        let mut along = vec![0.0];
        for i in 1..points.len() {
            along.push(along[i - 1] + length(sub(points[i], points[i - 1])));
        }
        let total = along[along.len() - 1]
            + if closed {
                length(sub(points[0], points[points.len() - 1]))
            } else {
                0.0
            };
        let mut moves: BTreeMap<u64, [f64; 3]> = BTreeMap::new();
        for (i, v) in order.iter().enumerate() {
            let t = if total > 0.0 { along[i] / total } else { 0.0 };
            let mut d = [0.0; 3];
            if let Some(h) = &spec.height {
                d = add(
                    d,
                    scale(self.vertex_normal(*v), h.at(t, closed) * unit_size),
                );
            }
            if let Some(w) = &spec.width {
                let radial = sub(points[i], centre);
                let flat = sub(radial, scale(plane, dot(radial, plane)));
                let out = unit(flat)
                    .unwrap_or_else(|| unit(cross(plane, [1.0, 0.0, 0.0])).unwrap_or([0.0; 3]));
                d = add(d, scale(out, w.at(t, closed) * unit_size));
            }
            moves.insert(*v, d);
        }
        // Dijkstra along edges from the rim: each vertex within falloff takes
        // its nearest rim vertex's move, faded smoothly with distance.
        let mut weight: BTreeMap<u64, (f64, u64)> = order.iter().map(|v| (*v, (0.0, *v))).collect();
        if falloff > 0.0 {
            let mut links: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
            for c in self.model.faces.values() {
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    links.entry(a).or_default().insert(b);
                    links.entry(b).or_default().insert(a);
                }
            }
            // Distances are never negative, so their bits sort like the numbers.
            let key = |d: f64| std::cmp::Reverse(d.to_bits());
            let mut heap: BinaryHeap<(std::cmp::Reverse<u64>, u64)> =
                order.iter().map(|v| (key(0.0), *v)).collect();
            while let Some((_, v)) = heap.pop() {
                let Some(&(dist, from)) = weight.get(&v) else {
                    continue;
                };
                let Some(p) = self.model.vertices.get(&v).copied() else {
                    continue;
                };
                for n in links.get(&v).into_iter().flatten() {
                    let Some(q) = self.model.vertices.get(n) else {
                        continue;
                    };
                    let nd = dist + length(sub(*q, p));
                    if nd <= falloff && weight.get(n).is_none_or(|(old, _)| nd < *old) {
                        weight.insert(*n, (nd, from));
                        heap.push((key(nd), *n));
                    }
                }
            }
        }
        let mut shifted = 0;
        for (v, (dist, from)) in weight {
            let fade = if falloff > 0.0 {
                let u = (1.0 - dist / falloff).clamp(0.0, 1.0);
                u * u * (3.0 - 2.0 * u)
            } else {
                1.0
            };
            let d = scale(moves[&from], fade * self.freedom(v));
            if let Some(p) = self.model.vertices.get(&v).copied() {
                if length(d) > 0.0 {
                    self.model.vertices.insert(v, add(p, d));
                    shifted += 1;
                }
            }
        }
        Ok((shifted, span))
    }
}
