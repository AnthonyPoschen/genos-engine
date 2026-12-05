//! Isotropic remesh of a selected region, with its edge and protected
//! loops held.
//!
//! Folds, spikes and slivers left by many local edits (a zipper of notches
//! along a seam, a fan of thin faces) are a topology problem, so moving
//! vertices round them does not clear them. Here the selected faces are
//! triangulated and rebuilt toward one edge length: long edges are split,
//! short ones collapsed, edges flipped toward valence six, and the free
//! vertices relaxed. The region's border (every vertex on a face outside
//! the region or on an open edge) never moves and its edges are never
//! split, so the new faces meet the old ones exactly. Faces touching a
//! `protect`ed vertex (a saved selection such as the concentric eye or
//! mouth loops) are left out of the region. With `project` (the default)
//! relaxed vertices go back onto the original surface, keeping its form;
//! without it the relaxation is a plain average, which also smooths spikes
//! out of the surface. The result is triangles; `select_tris_to_quads`
//! pairs them after.

use std::collections::{BTreeMap, BTreeSet};

use crate::deform_ops::closest_on_triangle;
use crate::vec3::{add, cross, dot, length, lerp, scale, sub, unit, V3};
use crate::Mesh;

/// What to ask of a remesh.
#[derive(Clone, Debug, PartialEq)]
pub struct RemeshAsk {
    /// Target edge length; 0 takes the region's mean.
    pub length: f64,
    pub iterations: usize,
    /// Relaxed vertices go back onto the original surface.
    pub project: bool,
    /// Vertices whose faces stay out of the region.
    pub protect: BTreeSet<u64>,
}

/// What a remesh did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemeshDone {
    pub faces_before: usize,
    pub faces_after: usize,
    /// Faces left out because they touch a protected vertex.
    pub protected_faces: usize,
    pub held_vertices: usize,
    pub length: f64,
    pub splits: usize,
    pub collapses: usize,
    pub flips: usize,
}

fn f(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn ek(a: u64, b: u64) -> [u64; 2] {
    [a.min(b), a.max(b)]
}

fn normal(at: &BTreeMap<u64, V3>, tri: [u64; 3]) -> V3 {
    let (first, second, third) = (at[&tri[0]], at[&tri[1]], at[&tri[2]]);
    cross(sub(second, first), sub(third, first))
}

/// Shape of a triangle: twice its area over its longest edge squared
/// (0.87 equilateral, 0 for three points on a line).
fn shape(at: &BTreeMap<u64, V3>, tri: [u64; 3]) -> f64 {
    let longest = (0..3)
        .map(|k| length(sub(at[&tri[k]], at[&tri[(k + 1) % 3]])))
        .fold(0.0, f64::max);
    if longest <= 0.0 {
        return 0.0;
    }
    length(normal(at, tri)) / (longest * longest)
}

/// The least shape a collapse or flip may leave in a new triangle.
const SHAPE: f64 = 0.08;
/// Under this the triangle is flat (corners on a line) and the remesh is refused.
const FLAT: f64 = 1e-4;

/// Edge → the triangles (indices) using it.
fn edge_map(tris: &[[u64; 3]]) -> BTreeMap<[u64; 2], Vec<usize>> {
    let mut out: BTreeMap<[u64; 2], Vec<usize>> = BTreeMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            out.entry(ek(t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    out
}

fn opposite(t: [u64; 3], a: u64, b: u64) -> u64 {
    t.iter().copied().find(|v| *v != a && *v != b).unwrap_or(0)
}

impl Mesh {
    /// Remesh the selected faces (or the faces whose corners are all
    /// selected) toward one edge length, holding the region's border.
    ///
    /// # Errors
    /// No faces selected, nothing left after protection, a bad length or
    /// zero iterations.
    #[expect(
        clippy::too_many_lines,
        reason = "one remesh loop: split, collapse, flip, relax, then write back"
    )]
    #[expect(
        clippy::many_single_char_names,
        reason = "a, b, c, d name the corners round a flipped edge, as in the papers"
    )]
    pub fn region_remesh(&mut self, ask: &RemeshAsk) -> Result<RemeshDone, String> {
        if !(ask.length >= 0.0 && ask.length.is_finite()) || ask.iterations == 0 {
            return Err(
                "length is 0 (the region's mean) or more, and iterations at least 1".into(),
            );
        }
        let picked: BTreeSet<u64> = if self.selection.faces.is_empty() {
            self.model
                .faces
                .iter()
                .filter(|(_, c)| c.iter().all(|v| self.selection.vertices.contains(v)))
                .map(|(id, _)| *id)
                .collect()
        } else {
            self.selection.faces.clone()
        };
        if picked.is_empty() {
            return Err("select the faces to remesh".into());
        }
        let region: BTreeSet<u64> = picked
            .iter()
            .copied()
            .filter(|id| {
                self.model
                    .faces
                    .get(id)
                    .is_some_and(|c| !c.iter().any(|v| ask.protect.contains(v)))
            })
            .collect();
        let protected_faces = picked.len() - region.len();
        if region.is_empty() {
            return Err("every selected face touches a protected vertex".into());
        }
        // Held: on a face outside the region, or on an open edge.
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for c in self.model.faces.values() {
            for k in 0..c.len() {
                *uses.entry(ek(c[k], c[(k + 1) % c.len()])).or_default() += 1;
            }
        }
        let mut held: BTreeSet<u64> = BTreeSet::new();
        for (id, c) in &self.model.faces {
            if !region.contains(id) {
                held.extend(c.iter().copied());
            }
        }
        for id in &region {
            let c = &self.model.faces[id];
            for k in 0..c.len() {
                if uses.get(&ek(c[k], c[(k + 1) % c.len()])) == Some(&1) {
                    held.insert(c[k]);
                    held.insert(c[(k + 1) % c.len()]);
                }
            }
        }
        let mut pos: BTreeMap<u64, V3> = BTreeMap::new();
        let mut tris: Vec<[u64; 3]> = Vec::new();
        for id in &region {
            let c = &self.model.faces[id];
            for v in c {
                pos.insert(*v, self.position(*v)?);
            }
            // Fan from the corner whose worst triangle is best, so a face
            // with corners in a straight run (left by an edge split) fans
            // from a corner off the run and gives no flat triangle.
            let n = c.len();
            let fan = |start: usize| -> Vec<[u64; 3]> {
                (1..n - 1)
                    .map(|k| [c[start], c[(start + k) % n], c[(start + k + 1) % n]])
                    .collect()
            };
            let best = (0..n)
                .max_by(|x, y| {
                    let worst = |i: usize| {
                        fan(i)
                            .iter()
                            .map(|t| shape(&pos, *t))
                            .fold(f64::INFINITY, f64::min)
                    };
                    worst(*x).total_cmp(&worst(*y))
                })
                .unwrap_or(0);
            tris.extend(fan(best));
        }
        let held_vertices = pos.keys().filter(|v| held.contains(v)).count();
        let reference: Vec<[V3; 3]> = tris
            .iter()
            .map(|t| [pos[&t[0]], pos[&t[1]], pos[&t[2]]])
            .collect();
        let edges0 = edge_map(&tris);
        let target = if ask.length > 0.0 {
            ask.length
        } else {
            edges0
                .keys()
                .map(|e| length(sub(pos[&e[0]], pos[&e[1]])))
                .sum::<f64>()
                / f(edges0.len().max(1))
        };
        let (high, low) = (target * 4.0 / 3.0, target * 0.8);
        let mut source: BTreeMap<u64, u64> = BTreeMap::new();
        let (mut splits, mut collapses, mut flips) = (0, 0, 0);
        // Working ids for new vertices, far above any real id.
        let mut next_id = u64::MAX / 2;
        for _ in 0..ask.iterations {
            // Split long interior edges, a pass at a time; a triangle split
            // in a pass waits for the next.
            for _ in 0..32 {
                let em = edge_map(&tris);
                let mut long: Vec<([u64; 2], f64)> = em
                    .iter()
                    .filter(|(_, ts)| ts.len() == 2)
                    .map(|(e, _)| (*e, length(sub(pos[&e[0]], pos[&e[1]]))))
                    .filter(|(_, d)| *d > high)
                    .collect();
                if long.is_empty() {
                    break;
                }
                long.sort_by(|x, y| y.1.total_cmp(&x.1));
                let mut dirty: BTreeSet<usize> = BTreeSet::new();
                for (e, _) in long {
                    let ts = &em[&e];
                    // Splitting beside a thin triangle only makes two more.
                    if ts
                        .iter()
                        .any(|t| dirty.contains(t) || shape(&pos, tris[*t]) < SHAPE)
                    {
                        continue;
                    }
                    let (a, b) = (e[0], e[1]);
                    let m = next_id;
                    next_id += 1;
                    pos.insert(m, lerp(pos[&a], pos[&b], 0.5));
                    source.insert(m, if held.contains(&a) { b } else { a });
                    for &ti in ts {
                        let t = tris[ti];
                        let k = (0..3)
                            .find(|k| ek(t[*k], t[(*k + 1) % 3]) == e)
                            .unwrap_or(0);
                        let (p, q, r) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                        tris[ti] = [p, m, r];
                        dirty.insert(ti);
                        dirty.insert(tris.len());
                        tris.push([m, q, r]);
                    }
                    splits += 1;
                }
            }
            // Collapse short edges that have a free end, a pass at a time;
            // vertices round a collapse wait for the next pass.
            for _ in 0..32 {
                let em = edge_map(&tris);
                let mut around: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
                for (i, t) in tris.iter().enumerate() {
                    for v in t {
                        around.entry(*v).or_default().push(i);
                    }
                }
                let mut short: Vec<([u64; 2], f64)> = em
                    .iter()
                    .filter(|(_, ts)| ts.len() == 2)
                    .map(|(e, _)| (*e, length(sub(pos[&e[0]], pos[&e[1]]))))
                    .filter(|(e, d)| *d < low && !(held.contains(&e[0]) && held.contains(&e[1])))
                    .collect();
                short.sort_by(|x, y| x.1.total_cmp(&y.1));
                let mut dirty: BTreeSet<u64> = BTreeSet::new();
                let mut dead: BTreeSet<usize> = BTreeSet::new();
                let mut done_any = false;
                for (e, _) in short {
                    if dirty.contains(&e[0]) || dirty.contains(&e[1]) {
                        continue;
                    }
                    // Keep the held end; else the lower id, at the midpoint.
                    let (keep, gone) = if held.contains(&e[1]) {
                        (e[1], e[0])
                    } else {
                        (e[0], e[1])
                    };
                    let at = if held.contains(&keep) {
                        pos[&keep]
                    } else {
                        lerp(pos[&keep], pos[&gone], 0.5)
                    };
                    let ring = |v: u64| -> BTreeSet<u64> {
                        around
                            .get(&v)
                            .into_iter()
                            .flatten()
                            .filter(|i| !dead.contains(i))
                            .flat_map(|i| tris[*i])
                            .filter(|x| *x != v)
                            .collect()
                    };
                    let (rk, rg) = (ring(keep), ring(gone));
                    if rk.intersection(&rg).count() != 2 {
                        continue;
                    }
                    let mut trial = pos.clone();
                    trial.insert(keep, at);
                    let mut ok = true;
                    for i in around
                        .get(&keep)
                        .into_iter()
                        .flatten()
                        .chain(around.get(&gone).into_iter().flatten())
                    {
                        let t = tris[*i];
                        if dead.contains(i) || (t.contains(&gone) && t.contains(&keep)) {
                            continue;
                        }
                        let new: [u64; 3] = t.map(|v| if v == gone { keep } else { v });
                        let (n0, n1) = (normal(&pos, t), normal(&trial, new));
                        let long = new
                            .iter()
                            .any(|v| *v != keep && length(sub(trial[v], at)) > high);
                        let thin = shape(&trial, new) < SHAPE;
                        if dot(n0, n1) <= 0.3 * length(n0) * length(n1) || long || thin {
                            ok = false;
                            break;
                        }
                    }
                    if !ok {
                        continue;
                    }
                    pos.insert(keep, at);
                    let gone_tris = around.get(&gone).cloned().unwrap_or_default();
                    for i in &gone_tris {
                        if dead.contains(i) {
                            continue;
                        }
                        if tris[*i].contains(&keep) {
                            dead.insert(*i);
                        } else {
                            for v in &mut tris[*i] {
                                if *v == gone {
                                    *v = keep;
                                }
                            }
                            around.entry(keep).or_default().push(*i);
                        }
                    }
                    dirty.extend(rk);
                    dirty.extend(rg);
                    dirty.insert(keep);
                    dirty.insert(gone);
                    collapses += 1;
                    done_any = true;
                }
                let mut index = 0;
                tris.retain(|_| {
                    index += 1;
                    !dead.contains(&(index - 1))
                });
                if !done_any {
                    break;
                }
            }
            // Flip interior edges toward valence six at free vertices.
            let mut valence: BTreeMap<u64, i64> = BTreeMap::new();
            for e in edge_map(&tris).keys() {
                *valence.entry(e[0]).or_default() += 1;
                *valence.entry(e[1]).or_default() += 1;
            }
            let dev = |v: u64, val: &BTreeMap<u64, i64>, d: i64| {
                if held.contains(&v) {
                    0
                } else {
                    (val.get(&v).copied().unwrap_or(0) + d - 6).abs()
                }
            };
            let em = edge_map(&tris);
            let mut touched: BTreeSet<usize> = BTreeSet::new();
            for (e, ts) in &em {
                if ts.len() != 2 || touched.contains(&ts[0]) || touched.contains(&ts[1]) {
                    continue;
                }
                let (t1, t2) = (tris[ts[0]], tris[ts[1]]);
                let (a, b) = (e[0], e[1]);
                let (c, d) = (opposite(t1, a, b), opposite(t2, a, b));
                if em.contains_key(&ek(c, d)) || c == d {
                    continue;
                }
                let before = dev(a, &valence, 0)
                    + dev(b, &valence, 0)
                    + dev(c, &valence, 0)
                    + dev(d, &valence, 0);
                let after = dev(a, &valence, -1)
                    + dev(b, &valence, -1)
                    + dev(c, &valence, 1)
                    + dev(d, &valence, 1);
                let thin_now = shape(&pos, t1).min(shape(&pos, t2)) < SHAPE;
                if after >= before && !thin_now {
                    continue;
                }
                // Orient: t1 runs p→q with c opposite.
                let k = (0..3)
                    .find(|k| ek(t1[*k], t1[(*k + 1) % 3]) == *e)
                    .unwrap_or(0);
                let (p, q) = (t1[k], t1[(k + 1) % 3]);
                let (n1, n2) = ([p, d, c], [d, q, c]);
                let old = add(normal(&pos, t1), normal(&pos, t2));
                let (m1, m2) = (normal(&pos, n1), normal(&pos, n2));
                let worst_old = shape(&pos, t1).min(shape(&pos, t2));
                let worst_new = shape(&pos, n1).min(shape(&pos, n2));
                if dot(m1, old) <= 0.0
                    || dot(m2, old) <= 0.0
                    || dot(m1, m2) <= 0.3 * length(m1) * length(m2)
                    || (worst_new < SHAPE && worst_new <= worst_old)
                {
                    continue;
                }
                tris[ts[0]] = n1;
                tris[ts[1]] = n2;
                touched.insert(ts[0]);
                touched.insert(ts[1]);
                for (v, dv) in [(a, -1), (b, -1), (c, 1), (d, 1)] {
                    *valence.entry(v).or_default() += dv;
                }
                flips += 1;
            }
            // Relax free vertices.
            let mut ring: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
            let mut vnormal: BTreeMap<u64, V3> = BTreeMap::new();
            for t in &tris {
                let n = normal(&pos, *t);
                for k in 0..3 {
                    ring.entry(t[k])
                        .or_default()
                        .extend([t[(k + 1) % 3], t[(k + 2) % 3]]);
                    let e = vnormal.entry(t[k]).or_insert([0.0; 3]);
                    *e = add(*e, n);
                }
            }
            let mut moved = pos.clone();
            for (v, nb) in &ring {
                if held.contains(v) || nb.is_empty() {
                    continue;
                }
                let c = scale(
                    nb.iter().fold([0.0; 3], |s, u| add(s, pos[u])),
                    1.0 / f(nb.len()),
                );
                let delta = sub(c, pos[v]);
                let step = if ask.project {
                    let n = unit(vnormal[v]).unwrap_or([0.0; 3]);
                    sub(delta, scale(n, dot(delta, n)))
                } else {
                    delta
                };
                let mut q = add(pos[v], scale(step, 0.5));
                if ask.project {
                    q = reference
                        .iter()
                        .map(|tri| closest_on_triangle(q, *tri))
                        .min_by(|x, y| length(sub(*x, q)).total_cmp(&length(sub(*y, q))))
                        .unwrap_or(q);
                }
                // Keep the move only if no triangle round it turns over or
                // goes thin.
                let mut trial = moved.clone();
                trial.insert(*v, q);
                let fine = tris.iter().filter(|t| t.contains(v)).all(|t| {
                    let (n0, n1) = (normal(&moved, *t), normal(&trial, *t));
                    dot(n0, n1) > 0.0 && shape(&trial, *t) >= SHAPE.min(shape(&moved, *t))
                });
                if fine {
                    moved.insert(*v, q);
                }
            }
            pos = moved;
        }
        let flat = tris.iter().filter(|t| shape(&pos, **t) < FLAT).count();
        if flat > 0 {
            return Err(format!("the remesh left {flat} flat triangles (corners on a line); nothing changed: try a smaller region or another length"));
        }
        // Write back.
        let faces_before = region.len();
        for id in &region {
            self.model.faces.remove(id);
            self.model.uvs.remove(id);
        }
        let in_use: BTreeSet<u64> = tris.iter().flatten().copied().collect();
        let mut ids: BTreeMap<u64, u64> = BTreeMap::new();
        for v in &in_use {
            if self.model.vertices.contains_key(v) {
                ids.insert(*v, *v);
                self.model.vertices.insert(*v, pos[v]);
            }
        }
        // New vertices take their source's parts and weights, in order of
        // creation so a source made by a split is already mapped.
        let fresh: Vec<u64> = in_use
            .iter()
            .copied()
            .filter(|v| !ids.contains_key(v))
            .collect();
        for v in &fresh {
            let mut src = source.get(v).copied().unwrap_or(0);
            while let Some(s) = source.get(&src) {
                if ids.contains_key(&src) {
                    break;
                }
                src = *s;
            }
            let from = ids.get(&src).copied().unwrap_or(src);
            let new = if self.model.vertices.contains_key(&from) {
                self.clone_vertex(from, pos[v])
            } else {
                self.add_vertex(pos[v])
            };
            ids.insert(*v, new);
        }
        let mut added = BTreeSet::new();
        for t in &tris {
            added.insert(self.add_face(t.iter().map(|v| ids[v]).collect())?);
        }
        let candidates: Vec<u64> = pos
            .keys()
            .copied()
            .filter(|v| self.model.vertices.contains_key(v))
            .collect();
        self.drop_loose(candidates);
        self.prune_selection();
        self.flush_faces(added);
        Ok(RemeshDone {
            faces_before,
            faces_after: tris.len(),
            protected_faces,
            held_vertices,
            length: target,
            splits,
            collapses,
            flips,
        })
    }
}
