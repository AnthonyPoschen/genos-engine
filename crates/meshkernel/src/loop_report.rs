//! How smooth an edge loop and the band beside it are: the rim gate that
//! `junk_report` and the ripple check miss.
//!
//! A rim can be free of folds and slivers and still render jagged: one
//! vertex turns left, the next right, and the lid margin beside it rolls in
//! lumps. Along the loop this reports each vertex's signed turn (about the
//! surface normal) and its jag, how far that turn is from the mean of its
//! two neighbours' turns: an even curve, however tight, has jag near zero; a
//! zigzag has jag of about twice its turn. Across the loop it walks `rings`
//! edge rings out (leaving out `exclude_parts`, such as an eyeball) and gives
//! each ring's bend: for each ring vertex, the mean angle between the two
//! faces of each edge it holds (an even curve gives the small angle between
//! neighbouring faces; a lump, a sawtooth or a crumpled roll much more, even
//! where averaged vertex normals cancel out). A loop passes when its jag p95 is
//! within `jag_limit` and every ring's p95 within `band_limit`.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{cross, dot, length, newell, sub, unit, V3};
use crate::Mesh;

/// What [`Mesh::loop_report`] found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoopReport {
    pub vertices: usize,
    pub closed: bool,
    /// Mean of the absolute turns, degrees.
    pub turn_mean: f64,
    pub turn_max: f64,
    pub jag_p95: f64,
    pub jag_max: f64,
    /// Per ring out from the loop: (vertices, p95, max) of the normal
    /// variation in degrees.
    pub rings: Vec<(usize, f64, f64)>,
    /// The most jagged loop vertices: (vertex, position, jag degrees).
    pub worst: Vec<(u64, V3, f64)>,
    pub smooth: bool,
}

/// Options for [`Mesh::loop_report`].
#[derive(Clone, Debug, PartialEq)]
pub struct LoopAsk {
    pub rings: usize,
    pub exclude: BTreeSet<u64>,
    pub jag_limit: f64,
    pub band_limit: f64,
    pub top: usize,
}

fn p95(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    // The value 95% of the way up the sorted list (nearest rank).
    let at = (v.len() * 95)
        .div_ceil(100)
        .saturating_sub(1)
        .min(v.len() - 1);
    v[at]
}

fn angle(a: V3, b: V3) -> f64 {
    match (unit(a), unit(b)) {
        (Some(a), Some(b)) => dot(a, b).clamp(-1.0, 1.0).acos().to_degrees(),
        _ => 0.0,
    }
}

impl Mesh {
    /// The selected vertices as one chain in order, and whether it closes:
    /// the open-boundary edges among them when those make one loop (an
    /// opening's rim), otherwise any edges among them (an edge loop).
    fn selected_chain(&self) -> Result<(Vec<u64>, bool), String> {
        if let Ok(rim) = self.selected_rim() {
            return Ok((rim, true));
        }
        let chosen = &self.selection.vertices;
        let mut links: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                if chosen.contains(&a) && chosen.contains(&b) {
                    links.entry(a).or_default().insert(b);
                    links.entry(b).or_default().insert(a);
                }
            }
        }
        if links.len() < 3 || links.len() != chosen.len() || links.values().any(|l| l.len() > 2) {
            return Err("select one edge loop or one opening's rim: each selected vertex joined to one or two others".into());
        }
        let ends: Vec<u64> = links
            .iter()
            .filter(|(_, l)| l.len() == 1)
            .map(|(v, _)| *v)
            .collect();
        let closed = ends.is_empty();
        if !closed && ends.len() != 2 {
            return Err("the selection is not one chain".into());
        }
        let first = if closed {
            *links.keys().next().unwrap_or(&0)
        } else {
            ends[0]
        };
        let mut order = vec![first];
        let mut seen = BTreeSet::from([first]);
        let mut at = first;
        while let Some(&next) = links
            .get(&at)
            .and_then(|l| l.iter().find(|v| !seen.contains(v)))
        {
            order.push(next);
            seen.insert(next);
            at = next;
        }
        if order.len() != links.len() {
            return Err("the selection holds more than one chain".into());
        }
        Ok((order, closed))
    }

    /// Smoothness of the selected loop and the rings beside it; see the
    /// module notes.
    ///
    /// # Errors
    /// The selection is not one loop or chain of at least 3 vertices.
    pub fn loop_report(&self, ask: &LoopAsk) -> Result<LoopReport, String> {
        let (chain, closed) = self.selected_chain()?;
        let n = chain.len();
        let on_chain: BTreeSet<u64> = chain.iter().copied().collect();
        let normals = self.normals_at(&on_chain);
        let pos = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        // Signed turn at each vertex with two neighbours on the chain.
        let mut turns: Vec<Option<f64>> = vec![None; n];
        for (i, turn) in turns.iter_mut().enumerate() {
            if !closed && (i == 0 || i + 1 == n) {
                continue;
            }
            let (a, b, c) = (
                pos(chain[(i + n - 1) % n]),
                pos(chain[i]),
                pos(chain[(i + 1) % n]),
            );
            let (e1, e2) = (sub(b, a), sub(c, b));
            if length(e1) < 1e-15 || length(e2) < 1e-15 {
                continue;
            }
            let normal = normals.get(&chain[i]).copied().unwrap_or([0.0, 0.0, 1.0]);
            let sign = if dot(cross(e1, e2), normal) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            *turn = Some(sign * angle(e1, e2));
        }
        let abs: Vec<f64> = turns.iter().flatten().map(|t| t.abs()).collect();
        let mut jags: Vec<(u64, V3, f64)> = Vec::new();
        for i in 0..n {
            let (Some(t), Some(l), Some(r)) =
                (turns[i], turns[(i + n - 1) % n], turns[(i + 1) % n])
            else {
                continue;
            };
            if !closed && (i <= 1 || i + 2 >= n) {
                continue;
            }
            jags.push((chain[i], pos(chain[i]), (t - f64::midpoint(l, r)).abs()));
        }
        let jag_values: Vec<f64> = jags.iter().map(|j| j.2).collect();
        // Rings out from the loop, leaving out the excluded vertices.
        let mut links: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                links.entry(a).or_default().insert(b);
                links.entry(b).or_default().insert(a);
            }
        }
        let mut seen = on_chain.clone();
        let mut front = on_chain.clone();
        let mut ring_sets: Vec<BTreeSet<u64>> = Vec::new();
        for _ in 0..ask.rings {
            let next: BTreeSet<u64> = front
                .iter()
                .flat_map(|v| links.get(v).into_iter().flatten().copied())
                .filter(|w| !seen.contains(w) && !ask.exclude.contains(w))
                .collect();
            seen.extend(next.iter().copied());
            front.clone_from(&next);
            ring_sets.push(next);
        }
        // Face normals, and the faces either side of each edge.
        let mut face_normal: BTreeMap<u64, V3> = BTreeMap::new();
        let mut edge_faces: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for (f, corners) in &self.model.faces {
            if !corners.iter().any(|c| seen.contains(c))
                || corners.iter().any(|c| ask.exclude.contains(c))
            {
                continue;
            }
            let points: Vec<V3> = corners
                .iter()
                .filter_map(|c| self.model.vertices.get(c).copied())
                .collect();
            face_normal.insert(*f, newell(&points));
            for (i, &x) in corners.iter().enumerate() {
                let y = corners[(i + 1) % corners.len()];
                edge_faces
                    .entry(if x < y { [x, y] } else { [y, x] })
                    .or_default()
                    .push(*f);
            }
        }
        let mut rings = Vec::new();
        for ring in &ring_sets {
            // Each ring vertex: the mean bend between the two faces of each
            // edge it holds, so a sawtooth or a lump shows even where the
            // averaged vertex normals cancel.
            let values: Vec<f64> = ring
                .iter()
                .filter_map(|v| {
                    let bends: Vec<f64> = links
                        .get(v)?
                        .iter()
                        .filter_map(|w| {
                            let fs = edge_faces.get(&if v < w { [*v, *w] } else { [*w, *v] })?;
                            let [f, g] = fs[..] else { return None };
                            Some(angle(*face_normal.get(&f)?, *face_normal.get(&g)?))
                        })
                        .collect();
                    (!bends.is_empty()).then(|| {
                        bends.iter().sum::<f64>()
                            / f64::from(u32::try_from(bends.len()).unwrap_or(1))
                    })
                })
                .collect();
            rings.push((
                values.len(),
                p95(&values),
                values.iter().copied().fold(0.0, f64::max),
            ));
        }
        jags.sort_by(|a, b| b.2.total_cmp(&a.2));
        let jag_p95 = p95(&jag_values);
        let smooth = jag_p95 <= ask.jag_limit && rings.iter().all(|r| r.1 <= ask.band_limit);
        let count = f64::from(u32::try_from(abs.len().max(1)).unwrap_or(1));
        Ok(LoopReport {
            vertices: n,
            closed,
            turn_mean: abs.iter().sum::<f64>() / count,
            turn_max: abs.iter().copied().fold(0.0, f64::max),
            jag_p95,
            jag_max: jag_values.iter().copied().fold(0.0, f64::max),
            rings,
            worst: jags.into_iter().take(ask.top).collect(),
            smooth,
        })
    }
}
