//! Smoothing a chain of edges as a curve: a hole's rim, a crease, a panel
//! line or a silhouette loop. Each selected vertex with exactly two selected
//! neighbours along edges moves toward their midpoint; ends and branch
//! points stay. Taubin steps (shrink, then grow back) keep a closed loop's
//! size. Unlike `select_smooth`, open borders are not pinned.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, dot, hermite_offset, length, lerp, newell, scale, sub, unit, V3};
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
    pub fn smooth_curve_along(&mut self, factor: f64, repeat: u32, boundary: bool, carry: f64) -> Result<usize, String> {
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
            .filter(|(k, n)| chosen.contains(&k[0]) && chosen.contains(&k[1]) && (!boundary || **n == 1))
            .map(|(k, _)| *k)
            .collect();
        let before: BTreeMap<u64, [f64; 3]> = chosen.iter().filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p))).collect();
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
                let Some(p) = self.model.vertices.get(v).copied() else { continue };
                let near = moves.iter().map(|(at, d)| (crate::vec3::length(sub(p, *at)), *d)).min_by(|a, b| a.0.total_cmp(&b.0));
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


pub(crate) struct Spacing {
    pub chains: usize,
    pub moved: usize,
    pub max_move: f64,
    pub ratio_before: f64,
    pub ratio_after: f64,
}

impl Mesh {
    pub(crate) fn space_edges(&mut self, factor: f64, axis: Option<usize>) -> Result<Spacing, String> {
        if !(factor > 0.0 && factor <= 1.0) {
            return Err("factor must be above 0 and at most 1".into());
        }
        let mut links = BTreeMap::<u64, Vec<u64>>::new();
        for &[a, b] in &self.selection.edges {
            if let Some(k) = axis {
                if (self.position(a)?[k] - self.position(b)?[k]).abs() <= 1e-12 {
                    continue;
                }
            }
            links.entry(a).or_default().push(b);
            links.entry(b).or_default().push(a);
        }
        if links.is_empty() {
            return Err("select edge chains to space".into());
        }
        if let Some((id, _)) = links.iter().find(|(_, row)| row.len() > 2) {
            return Err(format!("the selection branches at {id}, select rows in one direction only"));
        }
        let starts = links.iter().filter(|(_, row)| row.len() == 1).map(|(&id, _)| id);
        let mut done = Spacing { chains: 0, moved: 0, max_move: 0.0, ratio_before: 1.0, ratio_after: 1.0 };
        let mut seen = BTreeSet::new();
        let mut paths = Vec::new();
        for first in starts.chain(links.keys().copied()) {
            if !seen.insert(first) {
                continue;
            }
            let mut ids = vec![first];
            let mut at = first;
            while let Some(&next) = links[&at].iter().find(|v| !seen.contains(*v)) {
                seen.insert(next);
                ids.push(next);
                at = next;
            }
            if ids.len() < 3 {
                return Err("each chain needs at least two edges".into());
            }
            let closed = links[&first].len() == 2;
            if closed {
                ids.push(first);
            }
            if let Some(k) = axis {
                if self.position(first)?[k] > self.position(at)?[k] {
                    ids.reverse();
                }
            }
            let points: Vec<_> = ids.iter().map(|id| self.position(*id)).collect::<Result<_, _>>()?;
            done.chains += 1;
            done.ratio_before = done.ratio_before.max(edge_ratio(&points)?);
            let targets = spaced_points(&points, closed)?;
            paths.push((ids, points, targets));
        }
        if let Some(k) = axis {
            align_stations(&mut paths, k)?;
        }
        let mut moves = BTreeMap::new();
        for (ids, mut points, targets) in paths {
            for ((id, point), target) in ids.iter().zip(&mut points).zip(targets) {
                let next = lerp(*point, target, factor);
                let distance = length(sub(next, *point));
                if distance > 1e-12 {
                    done.max_move = done.max_move.max(distance);
                    moves.insert(*id, next);
                    *point = next;
                }
            }
            done.ratio_after = done.ratio_after.max(edge_ratio(&points)?);
        }
        for (id, face) in &self.model.faces {
            if !face.iter().any(|v| moves.contains_key(v)) {
                continue;
            }
            let before: Vec<_> = face.iter().map(|v| self.model.vertices[v]).collect();
            let after: Vec<_> = face.iter().map(|v| *moves.get(v).unwrap_or(&self.model.vertices[v])).collect();
            if dot(newell(&before), newell(&after)) <= 0.0 {
                return Err(format!("spacing would collapse or reverse face {id}, reduce factor or select adjacent rows"));
            }
        }
        done.moved = moves.len();
        self.model.vertices.extend(moves);
        Ok(done)
    }
}

type SpacedPath = (Vec<u64>, Vec<V3>, Vec<V3>);

fn align_stations(paths: &mut [SpacedPath], axis: usize) -> Result<(), String> {
    let source = &paths[0].1;
    for (_, points, _) in paths.iter() {
        if points.len() != source.len()
            || points.windows(2).any(|w| w[0][axis] >= w[1][axis])
            || points.iter().zip(source).any(|(a, b)| (a[axis] - b[axis]).abs() > 1e-12)
        {
            return Err("axis needs parallel rows through the same ordered planes".into());
        }
    }
    let count = f64::from(u32::try_from(paths.len()).map_err(|_| "too many chains")?);
    for i in 1..source.len() - 1 {
        let height = paths.iter().map(|(_, _, target)| target[i][axis]).sum::<f64>() / count;
        for (_, _, target) in paths.iter_mut() {
            target[i][axis] = height;
        }
    }
    Ok(())
}

fn edge_ratio(points: &[V3]) -> Result<f64, String> {
    let mut shortest = f64::INFINITY;
    let mut longest = 0.0_f64;
    for pair in points.windows(2) {
        let d = length(sub(pair[1], pair[0]));
        if !d.is_finite() || d <= 1e-12 {
            return Err("the chain has a collapsed or invalid edge".into());
        }
        shortest = shortest.min(d);
        longest = longest.max(d);
    }
    Ok(longest / shortest)
}

fn spaced_points(points: &[V3], closed: bool) -> Result<Vec<V3>, String> {
    let n = points.len() - 1;
    let directions: Vec<_> = points.windows(2).map(|p| unit(sub(p[1], p[0])).ok_or("collapsed edge")).collect::<Result<_, _>>()?;
    let tangent = |i: usize| {
        if !closed && i == 0 {
            return Ok(directions[0]);
        }
        if !closed && i == n {
            return Ok(directions[n - 1]);
        }
        unit(add(directions[(i + n - 1) % n], directions[i % n])).ok_or("split the chain at a reversal")
    };
    let mut samples = vec![(0.0, points[0])];
    let mut distance = 0.0;
    let mut previous = points[0];
    for (i, pair) in points.windows(2).enumerate() {
        let chord = sub(pair[1], pair[0]);
        let start = scale(tangent(i)?, length(chord));
        let end = scale(tangent(i + 1)?, length(chord));
        for step in 1..=16 {
            let t = f64::from(step) / 16.0;
            let point = add(pair[0], hermite_offset(chord, start, end, t));
            distance += length(sub(point, previous));
            samples.push((distance, point));
            previous = point;
        }
    }
    let mut out = vec![points[0]];
    let mut j = 1;
    let count = u32::try_from(n).map_err(|_| "too many edges")?;
    for i in 1..count {
        let goal = distance * f64::from(i) / f64::from(count);
        while samples[j].0 < goal {
            j += 1;
        }
        let (lo, start) = samples[j - 1];
        let (hi, end) = samples[j];
        out.push(lerp(start, end, (goal - lo) / (hi - lo)));
    }
    out.push(points[n]);
    Ok(out)
}
