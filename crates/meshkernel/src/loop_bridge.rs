//! Bridge two boundary chains whose vertex counts differ.
//!
//! `select_bridge` joins two closed loops of the same count. Here the
//! selection holds two boundary chains (open runs of boundary edges, or
//! closed loops): a part's opening and an arc of a skin opening's rim, a
//! sleeve and a cuff, a neck ring and a collar. The chain with fewer edges
//! is resampled first: its edges are split, longest share first, until both
//! have the same count, so the strip is all quads. Each vertex pairs with
//! the one at the same place along the other chain (open chains pair end to
//! end the way their boundaries run; closed loops at the turn that keeps
//! the pairs shortest). `segments` rows of quads span each gap, the inner
//! rows on the straight line between the pairs. Where the open chains run
//! the same way the strip would cross itself, so it is refused. Open chain
//! ends left over become part of the joined opening's boundary. The
//! selection becomes the strip, ready for `select_smooth`.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{length, lerp, sub, V3};
use crate::Mesh;

/// What a bridge built.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BridgeDone {
    /// Vertices in each chain as selected.
    pub counts: [usize; 2],
    /// Whether the chains were closed loops.
    pub closed: bool,
    /// Vertices added on the shorter chain's edges to match the counts.
    pub resampled: usize,
    /// Vertices added in the inner rows.
    pub inner: usize,
    pub faces: usize,
    /// Mean and longest gap between paired vertices.
    pub mean_gap: f64,
    pub max_gap: f64,
}

struct Chain {
    vertices: Vec<u64>,
    closed: bool,
}

impl Chain {
    fn edges(&self) -> usize {
        if self.closed {
            self.vertices.len()
        } else {
            self.vertices.len().saturating_sub(1)
        }
    }
}

fn f(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

impl Mesh {
    /// Boundary chains in the selection: runs of boundary edges with both
    /// ends selected, each in the direction its face winds it.
    fn selected_boundary_chains(&self) -> Result<Vec<Chain>, String> {
        let selected = &self.selection.vertices;
        let mut edge_uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for c in self.model.faces.values() {
            for (i, &a) in c.iter().enumerate() {
                let b = c[(i + 1) % c.len()];
                *edge_uses.entry([a.min(b), a.max(b)]).or_default() += 1;
            }
        }
        let mut next: BTreeMap<u64, u64> = BTreeMap::new();
        let mut has_prev: BTreeSet<u64> = BTreeSet::new();
        for c in self.model.faces.values() {
            for (i, &a) in c.iter().enumerate() {
                let b = c[(i + 1) % c.len()];
                if selected.contains(&a)
                    && selected.contains(&b)
                    && edge_uses.get(&[a.min(b), a.max(b)]) == Some(&1)
                    && (next.insert(a, b).is_some() || !has_prev.insert(b))
                {
                    return Err(format!("vertex {a} or {b} has two boundary edges running the same way; the boundary pinches there"));
                }
            }
        }
        let mut chains = Vec::new();
        let mut walked = BTreeSet::new();
        let starts: Vec<u64> = next
            .keys()
            .copied()
            .filter(|v| !has_prev.contains(v))
            .collect();
        for start in starts {
            let mut vertices = vec![start];
            walked.insert(start);
            let mut at = start;
            while let Some(&n) = next.get(&at) {
                vertices.push(n);
                walked.insert(n);
                at = n;
            }
            chains.push(Chain {
                vertices,
                closed: false,
            });
        }
        for &start in next.keys() {
            if walked.contains(&start) {
                continue;
            }
            let mut vertices = vec![start];
            walked.insert(start);
            let mut at = start;
            while let Some(&n) = next.get(&at) {
                if n == start {
                    break;
                }
                vertices.push(n);
                walked.insert(n);
                at = n;
            }
            chains.push(Chain {
                vertices,
                closed: true,
            });
        }
        Ok(chains)
    }

    /// Split the boundary edge `a`→`b` at the given fractions, in its face
    /// (and its UVs). Returns the new vertices in order from `a`.
    fn split_boundary_edge(&mut self, a: u64, b: u64, at: &[f64]) -> Result<Vec<u64>, String> {
        let face = self
            .model
            .faces
            .iter()
            .find(|(_, c)| {
                c.iter()
                    .enumerate()
                    .any(|(i, v)| *v == a && c[(i + 1) % c.len()] == b)
            })
            .map(|(id, _)| *id)
            .ok_or_else(|| format!("{a}→{b} is not a boundary edge"))?;
        let (pa, pb) = (self.position(a)?, self.position(b)?);
        let parts: Vec<String> = self
            .parts
            .iter()
            .filter(|(_, p)| p.vertices.contains(&a) && p.vertices.contains(&b))
            .map(|(n, _)| n.clone())
            .collect();
        let mut added = Vec::new();
        for t in at {
            let v = self.add_vertex(lerp(pa, pb, *t));
            if let Some(w) = self.model.weights.get(&a).cloned() {
                self.model.weights.insert(v, w);
            }
            added.push(v);
        }
        for name in parts {
            self.part_add_vertices(&name, &added)?;
        }
        if let Some(uvs) = self.model.uvs.get_mut(&face) {
            if let (Some(ua), Some(ub)) = (uvs.get(&a).copied(), uvs.get(&b).copied()) {
                for (v, t) in added.iter().zip(at) {
                    uvs.insert(
                        *v,
                        [ua[0] + (ub[0] - ua[0]) * t, ua[1] + (ub[1] - ua[1]) * t],
                    );
                }
            }
        }
        if let Some(c) = self.model.faces.get_mut(&face) {
            if let Some(i) = c.iter().position(|v| *v == a) {
                for (k, v) in added.iter().enumerate() {
                    c.insert(i + 1 + k, *v);
                }
            }
        }
        Ok(added)
    }

    /// Arc-length fraction of each vertex along `chain` (0 to 1; a closed
    /// loop's last entry is the way back to its start).
    fn chain_fractions(&self, chain: &Chain) -> Result<Vec<f64>, String> {
        let n = chain.vertices.len();
        let mut at = vec![0.0];
        for i in 0..chain.edges() {
            let step = length(sub(
                self.position(chain.vertices[(i + 1) % n])?,
                self.position(chain.vertices[i])?,
            ));
            at.push(at[i] + step);
        }
        let total = at.last().copied().unwrap_or(0.0).max(1e-15);
        Ok(at.iter().map(|x| x / total).collect())
    }

    /// Resample `chain` up to as many edges as `other` by splitting its
    /// edges. An open chain takes the split points where `other`'s vertices
    /// fall along it by arc length, so pairs sit at the same place along
    /// both; a closed loop (whose start is not yet paired) splits its
    /// edges evenly, the longest share first.
    fn resample_chain(&mut self, chain: &mut Chain, other: &Chain) -> Result<usize, String> {
        let (have, edges) = (chain.edges(), other.edges());
        if have >= edges {
            return Ok(0);
        }
        let n = chain.vertices.len();
        let u = self.chain_fractions(chain)?;
        // Split fractions within each edge of `chain`.
        let mut splits: Vec<Vec<f64>> = vec![Vec::new(); have];
        if chain.closed {
            let mut pieces = vec![1_usize; have];
            for _ in have..edges {
                let k = (0..have)
                    .max_by(|x, y| {
                        ((u[*x + 1] - u[*x]) / f(pieces[*x]))
                            .total_cmp(&((u[*y + 1] - u[*y]) / f(pieces[*y])))
                    })
                    .unwrap_or(0);
                pieces[k] += 1;
            }
            for (k, p) in pieces.iter().enumerate() {
                splits[k] = (1..*p).map(|j| f(j) / f(*p)).collect();
            }
        } else {
            // `other` runs the opposite way along the strip, so its
            // fractions are read from its far end.
            let s: Vec<f64> = self
                .chain_fractions(other)?
                .iter()
                .rev()
                .map(|x| 1.0 - x)
                .collect();
            // The long chain's index for each of our vertices: nearest by
            // fraction, strictly rising, leaving room for those after.
            let mut idx = vec![0_usize; n];
            idx[n - 1] = edges;
            for k in 1..n - 1 {
                let near = (0..=edges)
                    .min_by(|a, b| (s[*a] - u[k]).abs().total_cmp(&(s[*b] - u[k]).abs()))
                    .unwrap_or(k);
                idx[k] = near.max(idx[k - 1] + 1).min(edges - (n - 1 - k));
            }
            for k in 0..have {
                let span = (u[k + 1] - u[k]).max(1e-15);
                let mut last = 0.0;
                for (j, sj) in s.iter().enumerate().take(idx[k + 1]).skip(idx[k] + 1) {
                    let left = f(idx[k + 1] - j);
                    let t = ((sj - u[k]) / span).clamp(last + 1e-3, 1.0 - 1e-3 * left);
                    splits[k].push(t);
                    last = t;
                }
            }
        }
        let pairs: Vec<(u64, u64)> = (0..have)
            .map(|i| (chain.vertices[i], chain.vertices[(i + 1) % n]))
            .collect();
        let mut vertices = Vec::with_capacity(edges + 1);
        let mut added = 0;
        for (k, (a, b)) in pairs.iter().enumerate() {
            vertices.push(*a);
            let new = self.split_boundary_edge(*a, *b, &splits[k])?;
            added += new.len();
            vertices.extend(new);
        }
        if !chain.closed {
            vertices.push(chain.vertices[n - 1]);
        }
        chain.vertices = vertices;
        Ok(added)
    }

    /// Bridge the two boundary chains in the selection with `segments` rows
    /// of quads, resampling the shorter so the counts match.
    ///
    /// # Errors
    /// The selection does not hold exactly two boundary chains, one is open
    /// and the other closed, they share a vertex, a chain is a single
    /// vertex, `segments` is 0, or open chains run the same way so the strip
    /// would cross itself.
    #[expect(
        clippy::many_single_char_names,
        reason = "a and b are the two chains, n their count, i, j and k indices"
    )]
    pub fn loop_bridge(&mut self, segments: usize) -> Result<BridgeDone, String> {
        if segments == 0 {
            return Err("segments is 1 or more".into());
        }
        let mut chains = self.selected_boundary_chains()?;
        if chains.len() != 2 {
            return Err(format!("loop_bridge needs two selected boundary chains, not {}: select boundary vertices on both sides", chains.len()));
        }
        let (mut b, mut a) = (
            chains.pop().unwrap_or(Chain {
                vertices: Vec::new(),
                closed: false,
            }),
            chains.pop().unwrap_or(Chain {
                vertices: Vec::new(),
                closed: false,
            }),
        );
        if a.closed != b.closed {
            return Err("one chain is a closed loop and the other is open; select an open run on both or two whole loops".into());
        }
        if a.edges() == 0 || b.edges() == 0 {
            return Err("each chain needs at least one boundary edge".into());
        }
        if a.vertices.iter().any(|v| b.vertices.contains(v)) {
            return Err(
                "the chains share a vertex; leave the shared corner out of the selection".into(),
            );
        }
        let counts = [a.vertices.len(), b.vertices.len()];
        let closed = a.closed;
        let pos = |m: &Mesh, v: u64| m.position(v);
        if !closed {
            let (a0, an) = (
                pos(self, a.vertices[0])?,
                pos(self, a.vertices[a.vertices.len() - 1])?,
            );
            let (b0, bn) = (
                pos(self, b.vertices[0])?,
                pos(self, b.vertices[b.vertices.len() - 1])?,
            );
            let along = length(sub(a0, bn)) + length(sub(an, b0));
            let crossed = length(sub(a0, b0)) + length(sub(an, bn));
            if crossed < along * 0.8 {
                return Err(format!(
                    "the chains run the same way round (ends {:.1} apart paired, {:.1} crossed): the strip would twist; flip one side's faces or bridge the other arc",
                    along * 1000.0,
                    crossed * 1000.0
                ));
            }
        }
        let mut resampled = 0;
        if a.edges() < b.edges() {
            resampled += self.resample_chain(&mut a, &b)?;
        } else {
            resampled += self.resample_chain(&mut b, &a)?;
        }
        let n = a.vertices.len();
        let pair: Vec<u64> = if closed {
            let mut best = (0, f64::INFINITY);
            for off in 0..n {
                let mut sum = 0.0;
                for i in 0..n {
                    sum += length(sub(
                        pos(self, a.vertices[i])?,
                        pos(self, b.vertices[(off + n - i) % n])?,
                    ));
                }
                if sum < best.1 {
                    best = (off, sum);
                }
            }
            (0..n).map(|i| b.vertices[(best.0 + n - i) % n]).collect()
        } else {
            (0..n).map(|i| b.vertices[n - 1 - i]).collect()
        };
        let mut gaps = Vec::with_capacity(n);
        let mut rows: Vec<Vec<u64>> = vec![a.vertices.clone()];
        let mut inner = 0;
        let ends: Vec<(V3, V3)> = (0..n)
            .map(|i| Ok((pos(self, a.vertices[i])?, pos(self, pair[i])?)))
            .collect::<Result<_, String>>()?;
        for (p, q) in &ends {
            gaps.push(length(sub(*q, *p)));
        }
        for k in 1..segments {
            let t = f(k) / f(segments);
            let row: Vec<u64> = (0..n)
                .map(|i| {
                    let v = self.add_vertex(lerp(ends[i].0, ends[i].1, t));
                    if let Some(w) = self.model.weights.get(&a.vertices[i]).cloned() {
                        self.model.weights.insert(v, w);
                    }
                    v
                })
                .collect();
            inner += n;
            rows.push(row);
        }
        rows.push(pair);
        let mut faces = Vec::new();
        let quads = if closed { n } else { n - 1 };
        for k in 0..segments {
            let (r, s) = (&rows[k], &rows[k + 1]);
            for i in 0..quads {
                let j = (i + 1) % n;
                faces.push(self.add_face(vec![r[j], r[i], s[i], s[j]])?);
            }
        }
        self.flush_vertices(rows.iter().flatten().copied().collect());
        let mean_gap = gaps.iter().sum::<f64>() / f(gaps.len().max(1));
        let max_gap = gaps.iter().copied().fold(0.0, f64::max);
        Ok(BridgeDone {
            counts,
            closed,
            resampled,
            inner,
            faces: faces.len(),
            mean_gap,
            max_gap,
        })
    }
}
