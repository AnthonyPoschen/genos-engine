//! Collapse vertices that share a lattice point, link unit-step neighbours,
//! and read the faces off that graph.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::vec3::{add, centroid, cross, dot, length, newell, scale, sub, V3};

use super::field::Solved;
use super::geom::seed_tangent;
use super::surf::{Projector, Surface};

type FaceWalk = (Vec<usize>, Vec<(usize, usize)>);

pub(super) struct Extracted {
    pub positions: Vec<V3>,
    pub faces: Vec<Vec<usize>>,
    /// Output ids of each kept ring, in ring order (duplicates if two source
    /// vertices fell on one lattice point).
    pub ring_ids: Vec<Vec<usize>>,
}

pub(super) fn extract(surf: &Surface, solved: &Solved, scale: f64) -> Result<Extracted, String> {
    let mut graph = direction_graph(surf, solved, scale);
    let mut faces = if graph.source.is_empty() {
        sort_links(&mut graph.adj, &graph.positions, &graph.normals);
        walk_faces(&graph.adj)
    } else {
        graph.source
    };
    drop_nonmanifold(&mut faces, &graph.positions);
    fill_small_holes(&mut faces, surf.boundary.iter().any(|b| *b));
    align_global(&mut faces, &graph.positions, &graph.normals);
    make_consistent(&mut faces);
    repair_winding(&mut faces);
    drop_conflicts(&mut faces);
    relax_and_project(surf, &mut graph.positions, &mut graph.normals, &faces, &mut graph.pins, scale);
    drop_degenerate(&mut faces, &graph.positions);
    if boundary_loops(&faces).is_empty() && volume(&graph.positions, &faces) < 0.0 {
        flip_all(&mut faces);
    }
    if faces.is_empty() {
        return Err("retopo produced no faces".into());
    }
    let map = compact(&mut graph.positions, &mut graph.normals, &mut faces);
    for ring in &mut graph.ring_ids {
        for id in ring.iter_mut() {
            *id = map.get(*id).copied().unwrap_or(usize::MAX);
        }
        ring.retain(|&id| id != usize::MAX && id < graph.positions.len());
    }
    Ok(Extracted { positions: graph.positions, faces, ring_ids: graph.ring_ids })
}

struct Direction {
    positions: Vec<V3>,
    normals: Vec<V3>,
    adj: Vec<Vec<usize>>,
    pins: Vec<Option<V3>>,
    ring_ids: Vec<Vec<usize>>,
    source: Vec<Vec<usize>>,
}

/// Seeds spaced about `scale` apart, always keeping pins and seam rings, with
/// an edge to the nearest well-aligned seed in each tangent-axis direction.
fn direction_graph(surf: &Surface, solved: &Solved, scale: f64) -> Direction {
    let mut required = Vec::new();
    for ring in &solved.rings {
        required.extend(ring.iter().copied());
    }
    for &(v, _) in &solved.pins {
        required.push(v);
    }
    let seeds = place_seeds(surf, &required, scale);
    let mut at = vec![usize::MAX; surf.pos.len()];
    for (i, &v) in seeds.iter().enumerate() {
        at[v] = i;
    }
    let pin_at: BTreeMap<usize, V3> = solved.pins.iter().copied().collect();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut pins = Vec::new();
    for &v in &seeds {
        normals.push(surf.nrm[v]);
        if let Some(p) = pin_at.get(&v).copied() {
            positions.push(p);
            pins.push(Some(p));
        } else {
            positions.push(surf.pos[v]);
            pins.push(None);
        }
    }
    let lo = scale * 0.35;
    let hi = scale * 1.45;
    let mut picks = vec![Vec::new(); seeds.len()];
    for (si, &v) in seeds.iter().enumerate() {
        let mut bins: [Option<(usize, f64)>; 4] = [None; 4];
        for (sj, &u) in seeds.iter().enumerate() {
            if si == sj {
                continue;
            }
            let delta = sub(surf.pos[u], surf.pos[v]);
            let dist = length(delta);
            if dist < lo || dist > hi {
                continue;
            }
            let bitangent = cross(surf.nrm[v], solved.orient[v]);
            let along = dot(delta, solved.orient[v]);
            let across = dot(delta, bitangent);
            let major = along.abs().max(across.abs());
            let minor = along.abs().min(across.abs());
            if major < minor * 1.8 {
                continue;
            }
            let axis = if along.abs() >= across.abs() {
                usize::from(along < 0.0)
            } else {
                2 + usize::from(across < 0.0)
            };
            let replace = bins[axis].is_none_or(|(_, was)| dist < was);
            if replace {
                bins[axis] = Some((sj, dist));
            }
        }
        for (sj, _) in bins.into_iter().flatten() {
            picks[si].push(sj);
        }
    }
    let mut adj = vec![Vec::new(); seeds.len()];
    // Keep the source edges between seeds. When the target length matches the
    // source, this is the mesh; a denser source leaves those edges behind and
    // the direction links below bridge the gap.
    for (si, &v) in seeds.iter().enumerate() {
        for &n in &surf.nbr[v] {
            if let Some(sj) = at.get(n).copied().filter(|id| *id != usize::MAX) {
                let dist = length(sub(surf.pos[v], surf.pos[n]));
                if dist <= hi {
                    force_edge(&mut adj, si, sj);
                }
            }
        }
    }
    for (si, row) in picks.iter().enumerate() {
        for &sj in row {
            if adj[si].len() < 4 && adj.get(sj).is_some_and(|n| n.len() < 4) {
                force_edge(&mut adj, si, sj);
            }
        }
    }
    let mut ring_ids = Vec::new();
    for ring in &solved.rings {
        let ids: Vec<usize> = ring.iter().filter_map(|&v| at.get(v).copied()).filter(|id| *id != usize::MAX).collect();
        for pair in ids.windows(2) {
            force_edge(&mut adj, pair[0], pair[1]);
        }
        if let (Some(&first), Some(&last)) = (ids.first(), ids.last()) {
            if first != last {
                force_edge(&mut adj, last, first);
            }
        }
        ring_ids.push(ids);
    }
    Direction { positions, normals, adj, pins, ring_ids, source: source_faces(surf, &at) }
}

/// The source polygons, when every corner is still a seed. Subdivision or a
/// coarser spacing drops corners, and the caller traces faces from the graph.
fn source_faces(surf: &Surface, at: &[usize]) -> Vec<Vec<usize>> {
    if surf.polys.is_empty() {
        return Vec::new();
    }
    let mut faces = Vec::new();
    for poly in &surf.polys {
        let mut ids = Vec::new();
        for &v in poly {
            let Some(id) = at.get(v).copied() else { return Vec::new() };
            if id == usize::MAX {
                return Vec::new();
            }
            ids.push(id);
        }
        let distinct = ids.iter().collect::<BTreeSet<_>>().len();
        if distinct != ids.len() {
            return Vec::new();
        }
        faces.push(ids);
    }
    faces
}

fn force_edge(adj: &mut [Vec<usize>], a: usize, b: usize) {
    if a != b && !adj[a].contains(&b) {
        adj[a].push(b);
        adj[b].push(a);
    }
}

fn place_seeds(surf: &Surface, required: &[usize], scale: f64) -> Vec<usize> {
    // Within about 2.5 of the target spacing the source quads are already the
    // mesh we want. Collapsing the short edges around a pole only adds
    // irregular vertices. A much finer sculpt falls through and is resampled.
    if surf.mean_edge() * 2.5 >= scale {
        return (0..surf.pos.len()).collect();
    }
    let mut seeds = Vec::new();
    for &v in required {
        if v < surf.pos.len() && !seeds.contains(&v) {
            seeds.push(v);
        }
    }
    let min_gap = scale * 0.55;
    loop {
        let mut best: Option<usize> = None;
        let mut best_d = 0.0f64;
        for v in 0..surf.pos.len() {
            if seeds.contains(&v) {
                continue;
            }
            let gap = if seeds.is_empty() {
                f64::MAX
            } else {
                seeds.iter().map(|&s| length(sub(surf.pos[s], surf.pos[v]))).fold(f64::MAX, f64::min)
            };
            if gap > best_d {
                best_d = gap;
                best = Some(v);
            }
        }
        if best_d < min_gap {
            break;
        }
        let Some(v) = best else { break };
        seeds.push(v);
    }
    seeds
}

fn sort_links(adj: &mut [Vec<usize>], pos: &[V3], nrm: &[V3]) {
    for i in 0..adj.len() {
        let t = seed_tangent(nrm[i]);
        let b = cross(nrm[i], t);
        let origin = pos[i];
        adj[i].sort_by(|&a, &c| {
            let ang = |j: usize| {
                let d = sub(pos[j], origin);
                dot(d, b).atan2(dot(d, t))
            };
            ang(a).total_cmp(&ang(c)).then(a.cmp(&c))
        });
        adj[i].dedup();
    }
}

fn walk_faces(adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut faces = Vec::new();
    let mut have: BTreeSet<Vec<usize>> = BTreeSet::new();
    for a in 0..adj.len() {
        for &b in &adj[a] {
            if seen.contains(&(a, b)) {
                continue;
            }
            let Some((face, used)) = trace(adj, a, b, &seen) else { continue };
            let mut key = face.clone();
            key.sort_unstable();
            if !have.insert(key) {
                continue;
            }
            seen.extend(used);
            faces.push(face);
        }
    }
    faces
}

fn trace(adj: &[Vec<usize>], start: usize, next: usize, seen: &BTreeSet<(usize, usize)>) -> Option<FaceWalk> {
    let mut face = vec![start];
    let mut used = Vec::new();
    let mut prev = start;
    let mut cur = next;
    for _ in 0..12 {
        if seen.contains(&(prev, cur)) && face.len() > 1 {
            return None;
        }
        used.push((prev, cur));
        face.push(cur);
        let nbrs = adj.get(cur)?;
        let idx = nbrs.iter().position(|&v| v == prev)?;
        if nbrs.len() < 2 {
            return None;
        }
        let turn = nbrs[(idx + 1) % nbrs.len()];
        if turn == start {
            used.push((cur, start));
            if face.len() >= 3 && face.len() <= 6 && distinct(&face) {
                return Some((face, used));
            }
            return None;
        }
        if face.contains(&turn) {
            return None;
        }
        prev = cur;
        cur = turn;
    }
    None
}

fn distinct(face: &[usize]) -> bool {
    let mut s = BTreeSet::new();
    face.iter().all(|v| s.insert(*v))
}

fn face_area(pos: &[V3], face: &[usize]) -> f64 {
    let pts: Vec<V3> = face.iter().map(|&i| pos[i]).collect();
    0.5 * length(newell(&pts))
}

fn drop_nonmanifold(faces: &mut Vec<Vec<usize>>, pos: &[V3]) {
    for _ in 0..faces.len().saturating_add(1) {
        let mut uses: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (fi, face) in faces.iter().enumerate() {
            for i in 0..face.len() {
                let a = face[i];
                let b = face[(i + 1) % face.len()];
                uses.entry((a.min(b), a.max(b))).or_default().push(fi);
            }
        }
        let Some((_, list)) = uses.iter().find(|(_, v)| v.len() > 2) else { break };
        let drop = list.iter().copied().min_by(|&a, &b| face_area(pos, &faces[a]).total_cmp(&face_area(pos, &faces[b]))).unwrap_or(0);
        faces.remove(drop);
    }
}

fn fill_small_holes(faces: &mut Vec<Vec<usize>>, source_open: bool) {
    let mut loops = boundary_loops(faces);
    if loops.is_empty() {
        return;
    }
    if source_open {
        if let Some((keep, _)) = loops.iter().enumerate().max_by_key(|(_, l)| l.len()) {
            loops.remove(keep);
        }
    }
    for lp in loops {
        if (3..=5).contains(&lp.len()) {
            faces.push(lp);
        }
    }
}

fn boundary_loops(faces: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut used: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for face in faces {
        for i in 0..face.len() {
            let a = face[i];
            let b = face[(i + 1) % face.len()];
            *used.entry((a, b)).or_default() += 1;
        }
    }
    let mut next: BTreeMap<usize, usize> = BTreeMap::new();
    for (&(a, b), &c) in &used {
        if c == 1 && used.get(&(b, a)).copied().unwrap_or(0) == 0 {
            next.insert(b, a);
        }
    }
    let mut loops = Vec::new();
    let mut seen = BTreeSet::new();
    for &start in next.keys() {
        if !seen.insert(start) {
            continue;
        }
        let mut lp = vec![start];
        let mut at = start;
        while let Some(&n) = next.get(&at) {
            if n == start {
                break;
            }
            if !seen.insert(n) {
                lp.clear();
                break;
            }
            lp.push(n);
            at = n;
            if lp.len() > faces.len().saturating_add(2) {
                lp.clear();
                break;
            }
        }
        if lp.len() >= 3 && next.get(&lp.last().copied().unwrap_or(start)) == Some(&start) {
            loops.push(lp);
        }
    }
    loops
}

fn align_global(faces: &mut [Vec<usize>], pos: &[V3], nrm: &[V3]) {
    let mut agree = 0i32;
    for face in faces.iter() {
        let pts: Vec<V3> = face.iter().map(|&i| pos[i]).collect();
        let hint = centroid(&face.iter().map(|&i| nrm[i]).collect::<Vec<_>>());
        if dot(newell(&pts), hint) >= 0.0 {
            agree += 1;
        } else {
            agree -= 1;
        }
    }
    if agree < 0 {
        flip_all(faces);
    }
}

fn drop_conflicts(faces: &mut Vec<Vec<usize>>) {
    for _ in 0..faces.len() {
        let Some((_, right)) = conflicting_pair(faces) else { return };
        if right < faces.len() {
            faces.remove(right);
        }
    }
}

fn repair_winding(faces: &mut [Vec<usize>]) {
    for _ in 0..faces.len() {
        let Some((left, right)) = conflicting_pair(faces) else { return };
        let before = conflict_count(faces);
        faces[right].reverse();
        if conflict_count(faces) >= before {
            faces[right].reverse();
            faces[left].reverse();
            if conflict_count(faces) >= before {
                faces[left].reverse();
                return;
            }
        }
    }
}

fn conflicting_pair(faces: &[Vec<usize>]) -> Option<(usize, usize)> {
    let mut wind: BTreeMap<(usize, usize), Vec<(usize, bool)>> = BTreeMap::new();
    for (fi, face) in faces.iter().enumerate() {
        for i in 0..face.len() {
            let a = face[i];
            let b = face[(i + 1) % face.len()];
            wind.entry((a.min(b), a.max(b))).or_default().push((fi, a < b));
        }
    }
    for dirs in wind.values() {
        if dirs.len() == 2 && dirs[0].1 == dirs[1].1 {
            return Some((dirs[0].0, dirs[1].0));
        }
    }
    None
}

fn conflict_count(faces: &[Vec<usize>]) -> usize {
    let mut wind: BTreeMap<(usize, usize), Vec<bool>> = BTreeMap::new();
    for face in faces {
        for i in 0..face.len() {
            let a = face[i];
            let b = face[(i + 1) % face.len()];
            wind.entry((a.min(b), a.max(b))).or_default().push(a < b);
        }
    }
    wind.values().filter(|d| d.len() == 2 && d[0] == d[1]).count()
}

fn make_consistent(faces: &mut [Vec<usize>]) {
    let mut adj: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (fi, face) in faces.iter().enumerate() {
        for i in 0..face.len() {
            let a = face[i];
            let b = face[(i + 1) % face.len()];
            adj.entry((a.min(b), a.max(b))).or_default().push(fi);
        }
    }
    let mut seen = vec![false; faces.len()];
    let mut q = VecDeque::new();
    for seed in 0..faces.len() {
        if seen[seed] {
            continue;
        }
        seen[seed] = true;
        q.push_back(seed);
        while let Some(f) = q.pop_front() {
            let face = faces[f].clone();
            for i in 0..face.len() {
                let a = face[i];
                let b = face[(i + 1) % face.len()];
                let key = (a.min(b), a.max(b));
                let Some(neis) = adj.get(&key) else { continue };
                for &g in neis {
                    if g == f || seen[g] {
                        continue;
                    }
                    if walks(faces[g].as_slice(), a, b) {
                        faces[g].reverse();
                    }
                    seen[g] = true;
                    q.push_back(g);
                }
            }
        }
    }
}

fn walks(face: &[usize], a: usize, b: usize) -> bool {
    face.iter().enumerate().any(|(i, &v)| v == a && face[(i + 1) % face.len()] == b)
}

fn relax_and_project(surf: &Surface, pos: &mut [V3], nrm: &mut [V3], faces: &[Vec<usize>], pins: &mut [Option<V3>], _scale: f64) {
    let proj = Projector::new(surf);
    let adj = face_adj(pos.len(), faces);
    for _ in 0..6 {
        let prev = pos.to_vec();
        for i in 0..pos.len() {
            if pins.get(i).and_then(|p| *p).is_some() {
                continue;
            }
            let nbrs = &adj[i];
            if nbrs.is_empty() {
                continue;
            }
            let mut acc = [0.0; 3];
            for &j in nbrs {
                acc = add(acc, prev[j]);
            }
            let avg = scale(acc, 1.0 / f64::from(u32::try_from(nbrs.len()).unwrap_or(1)));
            let mut delta = sub(avg, prev[i]);
            delta = sub(delta, scale(nrm[i], dot(delta, nrm[i])));
            pos[i] = add(prev[i], scale(delta, 0.45));
        }
        for (i, p) in pos.iter_mut().enumerate() {
            if let Some(pin) = pins.get(i).and_then(|v| *v) {
                *p = pin;
                continue;
            }
            let (q, n) = proj.project(surf, *p);
            *p = q;
            nrm[i] = n;
        }
    }
}

fn face_adj(n: usize, faces: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut set: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for face in faces {
        for i in 0..face.len() {
            let a = face[i];
            let b = face[(i + 1) % face.len()];
            if a < n && b < n {
                set[a].insert(b);
                set[b].insert(a);
            }
        }
    }
    set.into_iter().map(|s| s.into_iter().collect()).collect()
}

fn drop_degenerate(faces: &mut Vec<Vec<usize>>, pos: &[V3]) {
    faces.retain(|f| f.len() >= 3 && distinct(f) && face_area(pos, f) > 1e-12);
}

fn compact(pos: &mut Vec<V3>, nrm: &mut Vec<V3>, faces: &mut [Vec<usize>]) -> Vec<usize> {
    let mut used = vec![false; pos.len()];
    for f in faces.iter() {
        for &v in f {
            if v < used.len() {
                used[v] = true;
            }
        }
    }
    let mut map = vec![usize::MAX; pos.len()];
    let mut np = Vec::new();
    let mut nn = Vec::new();
    for (i, keep) in used.iter().enumerate() {
        if *keep {
            map[i] = np.len();
            np.push(pos[i]);
            nn.push(nrm[i]);
        }
    }
    for f in faces.iter_mut() {
        for v in f.iter_mut() {
            *v = map[*v];
        }
    }
    *pos = np;
    *nrm = nn;
    map
}

/// Signed volume. Negative means the closed mesh faces inward.
pub(super) fn volume(pos: &[V3], faces: &[Vec<usize>]) -> f64 {
    let mut v = 0.0;
    for face in faces {
        if face.len() < 3 {
            continue;
        }
        for k in 1..face.len() - 1 {
            let a = pos[face[0]];
            let b = pos[face[k]];
            let c = pos[face[k + 1]];
            v += dot(a, cross(b, c));
        }
    }
    v / 6.0
}

pub(super) fn flip_all(faces: &mut [Vec<usize>]) {
    for f in faces {
        f.reverse();
    }
}
