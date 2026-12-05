//! 4-RoSy orientation and 4-PoSy position, smoothed coarse to fine.
//!
//! Jakob, Tarini, Panozzo and Sorkine-Hornung, "Instant Field-Aligned
//! Meshes" (2015): the orientation update is the dominant eigenvector of
//! the summed outer products of neighbour directions after the closest
//! quarter turn, and the position update snaps each edge to the nearest
//! lattice offset. Guides, boundaries and seam rings are hard constraints.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::vec3::{add, cross, dot, length, scale, sub, V3};

use super::geom::{
    add_outer, closest_on_polyline, dominant_tangent, iround, map_k, map_kf, normalize_tangent, project_tangent, rosy_k, seed_tangent, transport, wrap,
};
use super::surf::{index_of_id, Projector, Surface};

#[derive(Clone, Copy)]
pub(super) struct Step {
    pub du: i32,
    pub dv: i32,
    pub k: i32,
    frozen: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lock {
    Free,
    /// Transverse phase stays 0 (a boundary or seam lies on a grid line).
    Transverse,
    Full,
}

pub(super) struct Solved {
    pub orient: Vec<V3>,
    #[allow(dead_code, reason = "rounded edge steps are the position solve's record; extraction integrates the unrounded offsets")]
    pub steps: BTreeMap<(usize, usize), Step>,
    /// Fractional lattice coordinate in each vertex frame, in (-0.5, 0.5].
    #[allow(dead_code, reason = "the position solve records the phase; extraction traces the orientation and the pins")]
    pub phase: Vec<[f64; 2]>,
    /// Source vertex pinned to a point on the guide, ring or boundary.
    pub pins: Vec<(usize, V3)>,
    /// Original vertices of each kept ring, in order.
    pub rings: Vec<Vec<usize>>,
}

struct Level {
    leaders: Vec<usize>,
    cluster: Vec<usize>,
}

pub(super) struct GuideLine {
    pub points: Vec<V3>,
    pub closed: bool,
}

/// One seam or boundary ring. `keep` forces one output vertex per original vertex.
pub(super) struct RingLine {
    pub name: String,
    pub verts: Vec<usize>,
    pub keep: bool,
    /// Vertex chain from each kept vertex to the next, including both ends,
    /// updated as the surface is subdivided.
    pub chains: Vec<Vec<usize>>,
}

pub(super) fn split_chains(chains: &mut [Vec<usize>], mids: &BTreeMap<(usize, usize), usize>) {
    for chain in chains.iter_mut() {
        if chain.len() < 2 {
            continue;
        }
        let mut next = vec![chain[0]];
        for w in chain.windows(2) {
            let key = (w[0].min(w[1]), w[0].max(w[1]));
            if let Some(&m) = mids.get(&key) {
                next.push(m);
            }
            next.push(w[1]);
        }
        *chain = next;
    }
}

pub(super) fn solve(surf: &Surface, guides: &[GuideLine], rings: &[RingLine], scale: f64, lock_boundary: bool) -> Solved {
    let n = surf.pos.len();
    let (curv_dir, curv_w) = curvature(surf);
    let mut orient = vec![[0.0; 3]; n];
    for i in 0..n {
        orient[i] = curv_dir[i].filter(|_| curv_w[i] > 0.35).unwrap_or_else(|| seed_tangent(surf.nrm[i]));
    }
    let mut locked: Vec<Option<V3>> = vec![None; n];
    apply_orientation_locks(surf, guides, rings, lock_boundary, &mut orient, &mut locked);
    let levels = hierarchy(surf, &locked);
    if let Some(coarse) = levels.last() {
        smooth_orient(surf, &mut orient, &locked, &curv_dir, &curv_w, coarse, 20);
    }
    for li in (0..levels.len().saturating_sub(1)).rev() {
        prolong_orient(surf, &mut orient, &locked, &levels[li + 1]);
        let iters = if li == 0 { 8 } else { 6 };
        smooth_orient(surf, &mut orient, &locked, &curv_dir, &curv_w, &levels[li], iters);
    }
    for (i, lock) in locked.iter().enumerate() {
        if let Some(dir) = lock {
            orient[i] = *dir;
        }
    }
    let mut phase = init_phase(surf, &orient, scale);
    let (phase_lock, pins) = position_locks(surf, guides, rings, &orient, scale, lock_boundary);
    for &(v, sample) in &pins {
        phase[v] = phase_of_pin(surf, &orient, scale, v, sample);
    }
    for (i, kind) in phase_lock.iter().enumerate() {
        if *kind == Lock::Transverse {
            phase[i][1] = 0.0;
        }
    }
    smooth_phase(surf, &orient, &mut phase, &phase_lock, &levels, scale);
    let mut steps = round_steps(surf, &orient, &phase, scale);
    close_faces(surf, &orient, &mut steps, 3);
    force_rings(surf, &orient, rings, scale, &mut steps);
    Solved { orient, steps, phase, pins, rings: rings.iter().filter(|r| r.keep).map(|r| r.verts.clone()).collect() }
}

#[allow(clippy::many_single_char_names, reason = "the shape operator is a 2x2 matrix")]
fn curvature(surf: &Surface) -> (Vec<Option<V3>>, Vec<f64>) {
    let n = surf.pos.len();
    let mut dir = vec![None; n];
    let mut weight = vec![0.0; n];
    let mean = surf.mean_edge().max(1e-8);
    for i in 0..n {
        let t = seed_tangent(surf.nrm[i]);
        let b = cross(surf.nrm[i], t);
        let mut m00 = 0.0;
        let mut m01 = 0.0;
        let mut m11 = 0.0;
        let mut ru0 = 0.0;
        let mut ru1 = 0.0;
        let mut rv0 = 0.0;
        let mut rv1 = 0.0;
        for &j in &surf.nbr[i] {
            let e = sub(surf.pos[j], surf.pos[i]);
            let dn = project_tangent(sub(surf.nrm[j], surf.nrm[i]), surf.nrm[i]);
            let eu = dot(e, t);
            let ev = dot(e, b);
            if eu * eu + ev * ev < 1e-16 {
                continue;
            }
            let du = dot(dn, t);
            let dv = dot(dn, b);
            m00 += eu * eu;
            m01 += eu * ev;
            m11 += ev * ev;
            ru0 += eu * du;
            ru1 += ev * du;
            rv0 += eu * dv;
            rv1 += ev * dv;
        }
        let det = m00 * m11 - m01 * m01;
        if det.abs() < 1e-14 {
            continue;
        }
        let su0 = (m11 * ru0 - m01 * ru1) / det;
        let su1 = (m00 * ru1 - m01 * ru0) / det;
        let sv0 = (m11 * rv0 - m01 * rv1) / det;
        let sv1 = (m00 * rv1 - m01 * rv0) / det;
        let a = su0;
        let c = sv1;
        let bb = f64::midpoint(su1, sv0);
        let disc = (f64::midpoint(a, -c)).powi(2) + bb * bb;
        let root = disc.max(0.0).sqrt();
        let mid = f64::midpoint(a, c);
        let l1 = mid + root;
        let l2 = mid - root;
        let (k_abs_min, k_other) = if l1.abs() <= l2.abs() { (l1, l2) } else { (l2, l1) };
        let denom = k_abs_min.abs() + k_other.abs();
        let aniso = if denom < 1e-8 { 0.0 } else { (k_abs_min.abs() - k_other.abs()).abs() / denom };
        if aniso < 0.35 || k_other.abs() * mean < 0.15 {
            continue;
        }
        let (vx, vy) = if bb.abs() + (a - k_abs_min).abs() < 1e-10 { (1.0, 0.0) } else { (bb, -(a - k_abs_min)) };
        if let Some(d) = normalize_tangent(add(scale(t, vx), scale(b, vy)), surf.nrm[i]) {
            dir[i] = Some(d);
            weight[i] = aniso * aniso * 3.0;
        }
    }
    (dir, weight)
}

fn apply_orientation_locks(surf: &Surface, guides: &[GuideLine], rings: &[RingLine], lock_boundary: bool, orient: &mut [V3], locked: &mut [Option<V3>]) {
    if lock_boundary {
        for i in 0..surf.pos.len() {
            if !surf.boundary[i] {
                continue;
            }
            if let Some(dir) = edge_tangent(surf, i, |a, b| surf.boundary_edges.contains(&(a.min(b), a.max(b)))) {
                orient[i] = dir;
                locked[i] = Some(dir);
            }
        }
    }
    for ring in rings {
        if ring.verts.len() < 3 {
            continue;
        }
        for (s, &i) in ring.verts.iter().enumerate() {
            let j = ring.verts[(s + 1) % ring.verts.len()];
            if let Some(dir) = normalize_tangent(sub(surf.pos[j], surf.pos[i]), surf.nrm[i]) {
                orient[i] = dir;
                locked[i] = Some(dir);
            }
        }
    }
    let reach = surf.mean_edge() * 1.25;
    for guide in guides {
        for i in 0..surf.pos.len() {
            if locked[i].is_some() {
                continue;
            }
            let Some((q, tang)) = closest_on_polyline(&guide.points, guide.closed, surf.pos[i]) else { continue };
            if length(sub(q, surf.pos[i])) > reach {
                continue;
            }
            if let Some(dir) = normalize_tangent(tang, surf.nrm[i]) {
                orient[i] = dir;
                locked[i] = Some(dir);
            }
        }
    }
}

fn edge_tangent(surf: &Surface, i: usize, pred: impl Fn(usize, usize) -> bool) -> Option<V3> {
    let j = surf.nbr[i].iter().copied().filter(|&j| pred(i, j)).min()?;
    normalize_tangent(sub(surf.pos[j], surf.pos[i]), surf.nrm[i])
}

fn hierarchy(surf: &Surface, locked: &[Option<V3>]) -> Vec<Level> {
    let n = surf.pos.len();
    let mut cluster: Vec<usize> = (0..n).collect();
    let mut leaders: Vec<usize> = (0..n).collect();
    let mut levels = vec![Level { leaders: leaders.clone(), cluster: cluster.clone() }];
    while leaders.len() > 40 && levels.len() < 14 {
        let leader_set: BTreeSet<usize> = leaders.iter().copied().collect();
        let mut coarse: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for (i, nbrs) in surf.nbr.iter().enumerate() {
            for &j in nbrs {
                if cluster[i] != cluster[j] {
                    coarse.entry(cluster[i]).or_default().insert(cluster[j]);
                }
            }
        }
        let mut used: BTreeSet<usize> = BTreeSet::new();
        let mut next = Vec::new();
        let mut remap: BTreeMap<usize, usize> = BTreeMap::new();
        for &i in &leaders {
            if used.contains(&i) {
                continue;
            }
            let mate = coarse.get(&i).into_iter().flatten().copied().filter(|j| leader_set.contains(j) && !used.contains(j)).min_by(|&a, &b| {
                length(sub(surf.pos[a], surf.pos[i])).total_cmp(&length(sub(surf.pos[b], surf.pos[i])))
            });
            used.insert(i);
            if let Some(j) = mate {
                used.insert(j);
                let (keep, drop) = if locked[j].is_some() && locked[i].is_none() { (j, i) } else { (i, j) };
                remap.insert(drop, keep);
                next.push(keep);
            } else {
                next.push(i);
            }
        }
        if next.len() >= leaders.len() {
            break;
        }
        for c in &mut cluster {
            if let Some(&to) = remap.get(c) {
                *c = to;
            }
        }
        leaders = next;
        levels.push(Level { leaders: leaders.clone(), cluster: cluster.clone() });
    }
    levels
}

fn coarse_nbr(surf: &Surface, level: &Level) -> BTreeMap<usize, Vec<usize>> {
    let mut set: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (i, nbrs) in surf.nbr.iter().enumerate() {
        for &j in nbrs {
            let (a, b) = (level.cluster[i], level.cluster[j]);
            if a != b {
                set.entry(a).or_default().insert(b);
                set.entry(b).or_default().insert(a);
            }
        }
    }
    set.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect()
}

fn smooth_orient(surf: &Surface, orient: &mut [V3], locked: &[Option<V3>], curv_dir: &[Option<V3>], curv_w: &[f64], level: &Level, iters: usize) {
    let nbrs = coarse_nbr(surf, level);
    for _ in 0..iters {
        let prev = orient.to_vec();
        for &i in &level.leaders {
            if let Some(dir) = locked[i] {
                orient[i] = dir;
                continue;
            }
            let mut m = [[0.0; 3]; 3];
            let mut count = 0.0;
            for &j in nbrs.get(&i).into_iter().flatten() {
                let moved = transport(prev[j], surf.nrm[j], surf.nrm[i]);
                let Some(q) = normalize_tangent(moved, surf.nrm[i]) else { continue };
                let matched = match_rosy(prev[i], q, surf.nrm[i]);
                add_outer(&mut m, matched, 1.0);
                count += 1.0;
            }
            if let Some(dir) = curv_dir[i] {
                if curv_w[i] > 0.0 {
                    let matched = match_rosy(prev[i], dir, surf.nrm[i]);
                    add_outer(&mut m, matched, curv_w[i]);
                }
            }
            if count == 0.0 {
                continue;
            }
            if let Some(v) = dominant_tangent(&m, prev[i], surf.nrm[i]) {
                orient[i] = v;
            }
        }
    }
}

fn match_rosy(current: V3, q: V3, n: V3) -> V3 {
    let mut best = q;
    let mut best_d = dot(current, q);
    let mut v = q;
    for _ in 0..3 {
        v = cross(n, v);
        let d = dot(current, v);
        if d > best_d {
            best_d = d;
            best = v;
        }
    }
    best
}

fn prolong_orient(surf: &Surface, orient: &mut [V3], locked: &[Option<V3>], coarse: &Level) {
    for v in 0..surf.pos.len() {
        if locked[v].is_some() {
            continue;
        }
        let leader = coarse.cluster[v];
        if leader == v {
            continue;
        }
        let moved = transport(orient[leader], surf.nrm[leader], surf.nrm[v]);
        if let Some(t) = normalize_tangent(moved, surf.nrm[v]) {
            orient[v] = t;
        }
    }
}

#[allow(clippy::many_single_char_names, reason = "u and v are the tangent-frame axes")]
pub(super) fn raw_geo(surf: &Surface, orient: &[V3], i: usize, j: usize, scale: f64) -> (f64, f64) {
    let d = sub(surf.pos[j], surf.pos[i]);
    let b = cross(surf.nrm[i], orient[i]);
    let s = scale.max(1e-8);
    (dot(d, orient[i]) / s, dot(d, b) / s)
}

fn init_phase(surf: &Surface, orient: &[V3], scale: f64) -> Vec<[f64; 2]> {
    let n = surf.pos.len();
    let mut real_u = vec![0.0; n];
    let mut real_v = vec![0.0; n];
    let mut rot = vec![0i32; n];
    let mut seen = vec![false; n];
    let mut q = VecDeque::new();
    for start in 0..n {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        q.push_back(start);
        while let Some(i) = q.pop_front() {
            for &j in &surf.nbr[i] {
                if seen[j] {
                    continue;
                }
                let k = rosy_k(orient[i], surf.nrm[i], orient[j], surf.nrm[j]);
                let (ru, rv) = raw_geo(surf, orient, i, j, scale);
                let (su, sv) = map_kf(ru, rv, rot[i]);
                real_u[j] = real_u[i] + su;
                real_v[j] = real_v[i] + sv;
                rot[j] = (rot[i] + k).rem_euclid(4);
                seen[j] = true;
                q.push_back(j);
            }
        }
    }
    let mut phase = vec![[0.0, 0.0]; n];
    for i in 0..n {
        let (lu, lv) = map_kf(real_u[i], real_v[i], -rot[i]);
        phase[i] = [wrap(lu), wrap(lv)];
    }
    phase
}

fn position_locks(surf: &Surface, guides: &[GuideLine], rings: &[RingLine], orient: &[V3], scale: f64, lock_boundary: bool) -> (Vec<Lock>, Vec<(usize, V3)>) {
    let mut kind = vec![Lock::Free; surf.pos.len()];
    let mut pins = Vec::new();
    if lock_boundary {
        for (i, is_b) in surf.boundary.iter().enumerate() {
            if *is_b {
                kind[i] = Lock::Transverse;
            }
        }
    }
    let mut used = BTreeSet::new();
    for ring in rings {
        for &v in &ring.verts {
            if v >= surf.pos.len() {
                continue;
            }
            kind[v] = Lock::Full;
            // Phase is applied by the caller through Full + the pin position.
            pins.push((v, surf.pos[v]));
            used.insert(v);
        }
    }
    let reach = surf.mean_edge() * 2.0;
    let proj = Projector::new(surf);
    for guide in guides {
        if guide.closed {
            let chained = track_closed_guide(surf, &guide.points, &used, reach);
            if !chained.is_empty() {
                for (v, sample) in chained {
                    used.insert(v);
                    kind[v] = Lock::Full;
                    pins.push((v, sample));
                }
                continue;
            }
        }
        let len = super::geom::polyline_len(&guide.points, guide.closed);
        let count = iround(len / scale.max(1e-8)).clamp(3, 10_000);
        let count_u = usize::try_from(count).unwrap_or(3).max(3);
        let samples = super::geom::resample(&guide.points, count_u, guide.closed);
        for sample in samples {
            let Some(v) = proj.nearest_vertex(surf, sample, &used) else { continue };
            if length(sub(surf.pos[v], sample)) > reach {
                continue;
            }
            used.insert(v);
            kind[v] = Lock::Full;
            pins.push((v, sample));
        }
    }
    // Full locks store the phase that puts `pin` on a lattice point. The
    // smooth step reads it back from `pins` via `phase_of_pin`.
    let _ = orient;
    (kind, pins)
}

/// Walk one ring of neighbouring vertices along a closed guide and seat
/// each of them on an even sample of that guide, so the ring's edges become
/// the guide loop.
fn track_closed_guide(surf: &Surface, points: &[V3], used: &BTreeSet<usize>, reach: f64) -> Vec<(usize, V3)> {
    if points.len() < 3 {
        return Vec::new();
    }
    let Some(start) = nearest_free(surf, points[0], used, reach) else {
        return Vec::new();
    };
    let mut chain = vec![start];
    let step = surf.mean_edge().max(1e-6);
    let limit = surf.pos.len();
    while chain.len() < limit {
        let cur = chain[chain.len() - 1];
        let neighbours = surf.nbr.get(cur).map_or(&[][..], Vec::as_slice);
        if chain.len() >= 3 && neighbours.contains(&start) && length(sub(surf.pos[cur], surf.pos[start])) <= step * 1.75 {
            break;
        }
        let (at, tangent) = closest_on_polyline(points, true, surf.pos[cur]).unwrap_or((surf.pos[cur], [1.0, 0.0, 0.0]));
        let target = add(at, scale(tangent, step));
        let mut best: Option<(usize, f64)> = None;
        for &n in neighbours {
            if n == start || chain.contains(&n) || used.contains(&n) {
                continue;
            }
            let off = guide_offset(points, surf.pos[n]);
            if off > reach {
                continue;
            }
            let score = length(sub(surf.pos[n], target)) + off;
            if best.is_none_or(|(_, was)| score < was) {
                best = Some((n, score));
            }
        }
        let Some((n, _)) = best else { break };
        chain.push(n);
    }
    let closed = chain.len() >= 3 && surf.nbr.get(chain[chain.len() - 1]).is_some_and(|n| n.contains(&start));
    if !closed {
        return Vec::new();
    }
    let placed = super::geom::resample(points, chain.len(), true);
    let origin = surf.pos[start];
    let mut shift = 0usize;
    let mut best_d = f64::MAX;
    for (i, p) in placed.iter().enumerate() {
        let d = length(sub(*p, origin));
        if d < best_d {
            best_d = d;
            shift = i;
        }
    }
    let count = placed.len().max(1);
    chain.into_iter().enumerate().map(|(i, v)| (v, placed[(i + shift) % count])).collect()
}

fn guide_offset(points: &[V3], p: V3) -> f64 {
    closest_on_polyline(points, true, p).map_or(f64::MAX, |(q, _)| length(sub(p, q)))
}

fn nearest_free(surf: &Surface, sample: V3, used: &BTreeSet<usize>, reach: f64) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (i, p) in surf.pos.iter().enumerate() {
        if used.contains(&i) {
            continue;
        }
        let d = length(sub(*p, sample));
        if d > reach {
            continue;
        }
        if best.is_none_or(|(_, was)| d < was) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

fn phase_of_pin(surf: &Surface, orient: &[V3], scale: f64, v: usize, sample: V3) -> [f64; 2] {
    let d = sub(surf.pos[v], sample);
    let b = cross(surf.nrm[v], orient[v]);
    let s = scale.max(1e-8);
    [wrap(dot(d, orient[v]) / s), wrap(dot(d, b) / s)]
}

fn smooth_phase(surf: &Surface, orient: &[V3], phase: &mut [[f64; 2]], locks: &[Lock], levels: &[Level], scale: f64) {
    for idx in (0..levels.len()).rev() {
        let before = phase.to_vec();
        let iters = if idx + 1 == levels.len() { 10 } else if idx == 0 { 6 } else { 5 };
        smooth_phase_level(surf, orient, phase, locks, &levels[idx], scale, iters);
        prolong_phase(surf, orient, phase, locks, &levels[idx], &before);
    }
}

fn prolong_phase(surf: &Surface, orient: &[V3], phase: &mut [[f64; 2]], locks: &[Lock], coarse: &Level, before: &[[f64; 2]]) {
    for v in 0..surf.pos.len() {
        if locks[v] == Lock::Full {
            continue;
        }
        let leader = coarse.cluster[v];
        let du = wrap(phase[leader][0] - before[leader][0]);
        let dv = wrap(phase[leader][1] - before[leader][1]);
        if v == leader {
            continue;
        }
        let k = rosy_k(orient[v], surf.nrm[v], orient[leader], surf.nrm[leader]);
        let (mu, mv) = map_kf(du, dv, k);
        phase[v][0] = wrap(phase[v][0] + mu);
        if locks[v] == Lock::Transverse {
            phase[v][1] = 0.0;
        } else {
            phase[v][1] = wrap(phase[v][1] + mv);
        }
    }
}

fn smooth_phase_level(surf: &Surface, orient: &[V3], phase: &mut [[f64; 2]], locks: &[Lock], level: &Level, scale: f64, iters: usize) {
    let nbrs = coarse_nbr(surf, level);
    for _ in 0..iters {
        let prev = phase.to_vec();
        for &i in &level.leaders {
            if locks[i] == Lock::Full {
                continue;
            }
            let mut su = 0.0;
            let mut sv = 0.0;
            let mut w = 0.0;
            let use_nbr = nbrs.get(&i).cloned().unwrap_or_default();
            for j in use_nbr {
                let k = rosy_k(orient[i], surf.nrm[i], orient[j], surf.nrm[j]);
                let (ru, rv) = raw_geo(surf, orient, i, j, scale);
                let (pju, pjv) = map_kf(prev[j][0], prev[j][1], k);
                let iu = (ru - prev[i][0] + pju).round();
                let iv = (rv - prev[i][1] + pjv).round();
                su += iu - ru + pju;
                sv += iv - rv + pjv;
                w += 1.0;
            }
            if w > 0.0 {
                phase[i][0] = wrap(su / w);
                if locks[i] == Lock::Transverse {
                    phase[i][1] = 0.0;
                } else {
                    phase[i][1] = wrap(sv / w);
                }
            }
        }
    }
}

fn round_steps(surf: &Surface, orient: &[V3], phase: &[[f64; 2]], scale: f64) -> BTreeMap<(usize, usize), Step> {
    let mut steps = BTreeMap::new();
    for (i, nbrs) in surf.nbr.iter().enumerate() {
        for &j in nbrs {
            if j < i {
                continue;
            }
            let k = rosy_k(orient[i], surf.nrm[i], orient[j], surf.nrm[j]);
            let (ru, rv) = raw_geo(surf, orient, i, j, scale);
            let (pju, pjv) = map_kf(phase[j][0], phase[j][1], k);
            let corr_u = ru - phase[i][0] + pju;
            let corr_v = rv - phase[i][1] + pjv;
            steps.insert((i, j), Step { du: iround(corr_u), dv: iround(corr_v), k, frozen: false });
        }
    }
    steps
}

#[allow(clippy::many_single_char_names, reason = "u and v are the tangent-frame axes")]
pub(super) fn step_in_frame(steps: &BTreeMap<(usize, usize), Step>, orient: &[V3], nrm: &[V3], i: usize, j: usize) -> (i32, i32) {
    let key = (i.min(j), i.max(j));
    let Some(s) = steps.get(&key) else { return (0, 0) };
    if i < j {
        (s.du, s.dv)
    } else {
        let inv = (4 - s.k).rem_euclid(4);
        let (u, v) = map_k(-s.du, -s.dv, inv);
        // `orient` and `nrm` keep the signature ready for a fallback recompute.
        let _ = (orient, nrm);
        (u, v)
    }
}

fn add_delta(steps: &mut BTreeMap<(usize, usize), Step>, orient: &[V3], nrm: &[V3], i: usize, j: usize, du: i32, dv: i32) {
    let key = (i.min(j), i.max(j));
    let Some(s) = steps.get_mut(&key) else { return };
    if s.frozen {
        return;
    }
    if i < j {
        s.du += du;
        s.dv += dv;
    } else {
        let k = rosy_k(orient[j], nrm[j], orient[i], nrm[i]);
        let (su, sv) = map_k(-du, -dv, k);
        s.du += su;
        s.dv += sv;
    }
}

fn close_faces(surf: &Surface, orient: &[V3], steps: &mut BTreeMap<(usize, usize), Step>, passes: usize) {
    for _ in 0..passes {
        let mut changed = false;
        for t in &surf.tris {
            let (a, b, c) = (t[0], t[1], t[2]);
            let ab = step_in_frame(steps, orient, &surf.nrm, a, b);
            let bc = step_in_frame(steps, orient, &surf.nrm, b, c);
            let ca = step_in_frame(steps, orient, &surf.nrm, c, a);
            let bc_a = map_k(bc.0, bc.1, rosy_k(orient[a], surf.nrm[a], orient[b], surf.nrm[b]));
            let ca_a = map_k(ca.0, ca.1, rosy_k(orient[a], surf.nrm[a], orient[c], surf.nrm[c]));
            let sum = (ab.0 + bc_a.0 + ca_a.0, ab.1 + bc_a.1 + ca_a.1);
            if sum == (0, 0) || sum.0.abs() > 2 || sum.1.abs() > 2 {
                continue;
            }
            let key = (a.min(b), a.max(b));
            if steps.get(&key).is_some_and(|s| !s.frozen) {
                add_delta(steps, orient, &surf.nrm, a, b, -sum.0, -sum.1);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

fn force_rings(surf: &Surface, orient: &[V3], rings: &[RingLine], scale: f64, steps: &mut BTreeMap<(usize, usize), Step>) {
    for ring in rings {
        if !ring.keep {
            continue;
        }
        for chain in &ring.chains {
            if chain.len() < 2 {
                continue;
            }
            let start = chain[0];
            let mut acc = (0i32, 0i32);
            for w in chain.windows(2) {
                let step = step_in_frame(steps, orient, &surf.nrm, w[0], w[1]);
                let k = rosy_k(orient[start], surf.nrm[start], orient[w[0]], surf.nrm[w[0]]);
                let mapped = map_k(step.0, step.1, k);
                acc.0 += mapped.0;
                acc.1 += mapped.1;
            }
            let (ru, rv) = raw_geo(surf, orient, chain[0], chain[chain.len() - 1], scale);
            let desired = if ru.abs() >= rv.abs() { (if ru < 0.0 { -1 } else { 1 }, 0) } else { (0, if rv < 0.0 { -1 } else { 1 }) };
            let err = (desired.0 - acc.0, desired.1 - acc.1);
            if chain.len() >= 2 {
                add_delta(steps, orient, &surf.nrm, chain[0], chain[1], err.0, err.1);
            }
            for w in chain.windows(2) {
                let key = (w[0].min(w[1]), w[0].max(w[1]));
                if let Some(s) = steps.get_mut(&key) {
                    s.frozen = true;
                }
            }
        }
    }
}

/// Resolve seam vertex ids to surface indices. Missing ids are skipped by the caller.
pub(super) fn ring_from_ids(surf: &Surface, name: &str, ids: &[u64], keep: bool) -> Option<RingLine> {
    let verts: Vec<usize> = ids.iter().filter_map(|id| index_of_id(surf, *id)).collect();
    if verts.len() < 3 || verts.len() != ids.len() {
        return None;
    }
    let mut chains = Vec::new();
    for s in 0..verts.len() {
        let a = verts[s];
        let b = verts[(s + 1) % verts.len()];
        let direct = (a.min(b), a.max(b));
        let chain = if surf.nbr[a].contains(&b) {
            vec![a, b]
        } else {
            super::surf::path_on_edges(surf, &surf.boundary_edges, a, b)
        };
        let _ = direct;
        chains.push(chain);
    }
    Some(RingLine { name: name.to_owned(), verts, keep, chains })
}
