//! Seams, islands and unwrapping: texture coordinates that keep the shape of
//! the surface, one flat piece per island.
//!
//! A seam is an edge the surface is cut along. Faces that meet across an
//! edge that is not a seam are one island, and an island is flattened on its
//! own. The flattening is least squares conformal maps (Lévy, Petitjean,
//! Ray, Maillot, "Least Squares Conformal Maps for Automatic Texture Atlas
//! Generation", SIGGRAPH 2002): each triangle is asked to map by a rotation
//! and a scale, and the squares of what it misses are minimised over the
//! island with two vertices pinned. A surface that can be laid flat without
//! stretching (a box face, the side of a cylinder) comes out with stretch 1.

use std::collections::{BTreeMap, BTreeSet};

use crate::solve::conjugate;
use crate::vec3::{cross, dot, length, sub, unit, V3};
use crate::Mesh;

/// An edge as its two vertex ids, smaller first.
pub type Edge = [u64; 2];

/// The representative of `at`'s group in a union-find that always points at the smaller key.
fn root<K: Ord + Copy>(parent: &mut BTreeMap<K, K>, mut at: K) -> K {
    while parent[&at] != at {
        let up = parent[&parent[&at]];
        parent.insert(at, up);
        at = up;
    }
    at
}

fn edge(a: u64, b: u64) -> Edge {
    [a.min(b), a.max(b)]
}

/// One triangle of an island, in the island's own vertex numbers, with the
/// conformal coefficients of its three corners as `(re, im)`.
pub(crate) struct Piece {
    pub(crate) corners: [usize; 3],
    pub(crate) weights: [(f64, f64); 3],
    /// The corners laid flat in the triangle's own plane, without stretch.
    pub(crate) local: [[f64; 2]; 3],
}

impl Mesh {
    /// Mark edges as seams, or clear them.
    ///
    /// # Errors
    /// An edge is not the edge of any face.
    pub fn mark_seams(&mut self, edges: &[Edge], on: bool) -> Result<(), String> {
        let present = self.edges();
        for &[a, b] in edges {
            if !present.contains(&edge(a, b)) {
                return Err(format!("{a} to {b} is not an edge of any face"));
            }
        }
        for &[a, b] in edges {
            if on {
                self.seams.insert(edge(a, b));
            } else {
                self.seams.remove(&edge(a, b));
            }
        }
        Ok(())
    }

    /// The seams that are still edges of a face.
    #[must_use]
    pub fn seams(&self) -> Vec<Edge> {
        let present = self.edges();
        self.seams
            .iter()
            .copied()
            .filter(|e| present.contains(e))
            .collect()
    }

    fn edges(&self) -> BTreeSet<Edge> {
        let mut found = BTreeSet::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                found.insert(edge(a, corners[(i + 1) % corners.len()]));
            }
        }
        found
    }

    /// The islands of `faces` (empty means every face): groups of faces that
    /// meet across an edge that is not a seam. Each group is sorted by face
    /// id, and the groups by their first face. The edge of the selection
    /// counts as a cut.
    ///
    /// # Errors
    /// A face does not exist.
    pub fn islands(&self, faces: &[u64]) -> Result<Vec<Vec<u64>>, String> {
        let ids: Vec<u64> = if faces.is_empty() {
            self.model.faces.keys().copied().collect()
        } else {
            faces.to_vec()
        };
        let mut parent: BTreeMap<u64, u64> = BTreeMap::new();
        for &id in &ids {
            self.face(id)?;
            parent.insert(id, id);
        }
        let mut across: BTreeMap<Edge, Vec<u64>> = BTreeMap::new();
        for &id in &ids {
            let corners = self.face(id)?;
            for (i, &a) in corners.iter().enumerate() {
                across
                    .entry(edge(a, corners[(i + 1) % corners.len()]))
                    .or_default()
                    .push(id);
            }
        }
        for (e, sharing) in &across {
            if self.seams.contains(e) {
                continue;
            }
            for &other in &sharing[1..] {
                let (a, b) = (root(&mut parent, sharing[0]), root(&mut parent, other));
                if a != b {
                    parent.insert(a.max(b), a.min(b));
                }
            }
        }
        let mut groups: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for &id in &ids {
            let r = root(&mut parent, id);
            groups.entry(r).or_default().push(id);
        }
        let mut out: Vec<Vec<u64>> = groups.into_values().collect();
        for group in &mut out {
            group.sort_unstable();
        }
        out.sort();
        Ok(out)
    }

    /// Flatten each island of `faces` (empty means every face) and write the
    /// corner UVs, replacing any the faces had. An island comes out at the
    /// size of the surface it covers (one UV unit is one mesh unit) with its
    /// lower left corner at the origin, so islands lie on top of each other
    /// until [`Mesh::pack_uvs`] places them. Returns how many islands were flattened.
    ///
    /// # Errors
    /// A face does not exist, or an island has no area or is a single point.
    pub fn unwrap_uvs(&mut self, faces: &[u64]) -> Result<usize, String> {
        let islands = self.islands(faces)?;
        let mut made: BTreeMap<u64, BTreeMap<u64, [f64; 2]>> = BTreeMap::new();
        for island in &islands {
            let name = format!("the island of face {}", island[0]);
            for (face, corners) in self.flatten(island).map_err(|e| format!("{name}: {e}"))? {
                made.insert(face, corners);
            }
        }
        self.model.uvs.extend(made);
        Ok(islands.len())
    }

    /// The island's corners, joined where faces meet across an edge that is
    /// not a seam: a corner class is one flat vertex. A vertex on a seam is
    /// therefore several classes, one for each side of the cut.
    fn corner_classes(&self, island: &[u64]) -> Result<BTreeMap<(u64, usize), usize>, String> {
        let mut parent: BTreeMap<(u64, usize), (u64, usize)> = BTreeMap::new();
        let mut meeting: BTreeMap<Edge, Vec<(u64, usize)>> = BTreeMap::new();
        for &id in island {
            let corners = self.face(id)?;
            for (i, &a) in corners.iter().enumerate() {
                parent.insert((id, i), (id, i));
                meeting
                    .entry(edge(a, corners[(i + 1) % corners.len()]))
                    .or_default()
                    .push((id, i));
            }
        }
        for (e, sides) in &meeting {
            if self.seams.contains(e) {
                continue;
            }
            for vertex in *e {
                let corner_of = |&(face, i): &(u64, usize)| {
                    let n = self.model.faces[&face].len();
                    if self.model.faces[&face][i] == vertex {
                        (face, i)
                    } else {
                        (face, (i + 1) % n)
                    }
                };
                let first = corner_of(&sides[0]);
                for side in &sides[1..] {
                    let (a, b) = (root(&mut parent, first), root(&mut parent, corner_of(side)));
                    if a != b {
                        parent.insert(a.max(b), a.min(b));
                    }
                }
            }
        }
        let mut number: BTreeMap<(u64, usize), usize> = BTreeMap::new();
        let mut out = BTreeMap::new();
        for &key in parent.clone().keys() {
            let r = root(&mut parent, key);
            let next = number.len();
            out.insert(key, *number.entry(r).or_insert(next));
        }
        Ok(out)
    }

    fn flatten(&self, island: &[u64]) -> Result<BTreeMap<u64, BTreeMap<u64, [f64; 2]>>, String> {
        let class = self.corner_classes(island)?;
        let mut points: Vec<V3> = vec![[0.0; 3]; class.values().max().map_or(0, |m| m + 1)];
        let mut pieces: Vec<Piece> = Vec::new();
        let mut area3 = 0.0;
        for &id in island {
            let corners = self.face(id)?;
            for (i, &v) in corners.iter().enumerate() {
                points[class[&(id, i)]] = self.position(v)?;
            }
            for k in 1..corners.len() - 1 {
                let at = [0, k, k + 1];
                let (p0, p1, p2) = (
                    self.position(corners[0])?,
                    self.position(corners[k])?,
                    self.position(corners[k + 1])?,
                );
                let normal = cross(sub(p1, p0), sub(p2, p0));
                let twice = length(normal);
                if twice < 1e-14 {
                    continue;
                }
                let Some(e1) = unit(sub(p1, p0)) else {
                    continue;
                };
                let Some(e2) = unit(cross(normal, e1)) else {
                    continue;
                };
                let local = |p: V3| [dot(sub(p, p0), e1), dot(sub(p, p0), e2)];
                let (q0, q1, q2) = (local(p0), local(p1), local(p2));
                let root = twice.sqrt();
                let w = |from: [f64; 2], to: [f64; 2]| {
                    ((to[0] - from[0]) / root, (to[1] - from[1]) / root)
                };
                pieces.push(Piece {
                    corners: at.map(|c| class[&(id, c)]),
                    weights: [w(q1, q2), w(q2, q0), w(q0, q1)],
                    local: [q0, q1, q2],
                });
                area3 += twice * 0.5;
            }
        }
        if pieces.is_empty() {
            return Err("it has no area".into());
        }
        let mean = points
            .iter()
            .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]])
            .map(|s| s / f64::from(u32::try_from(points.len()).unwrap_or(u32::MAX)));
        let far = |from: V3| {
            (0..points.len())
                .max_by(|&i, &j| {
                    length(sub(points[i], from)).total_cmp(&length(sub(points[j], from)))
                })
                .unwrap_or(0)
        };
        let (a, b) = (far(mean), far(points[far(mean)]));
        let gap = length(sub(points[a], points[b]));
        if gap < 1e-12 {
            return Err("it is a single point".into());
        }
        let solved = conformal(&pieces, &points, [a, b], gap);
        let area_uv: f64 = pieces.iter().map(|p| signed_area(&solved, p.corners)).sum();
        let mirror = if area_uv < 0.0 { -1.0 } else { 1.0 };
        let scale = (area3 / area_uv.abs().max(1e-300)).sqrt();
        let flat: Vec<[f64; 2]> = solved
            .iter()
            .map(|q| [q[0] * mirror * scale, q[1] * scale])
            .collect();
        let flat = crate::arap::refine(&pieces, flat);
        let uv = square_up(&flat, &pieces);
        let mut out = BTreeMap::new();
        for &id in island {
            out.insert(
                id,
                self.face(id)?
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| (v, uv[class[&(id, i)]]))
                    .collect(),
            );
        }
        Ok(out)
    }
}

/// Turn the island so its bounding box is as small as it can be, then put its
/// lower left corner at the origin. The best turn has a boundary edge along
/// an axis, so those are the turns tried.
fn square_up(flat: &[[f64; 2]], pieces: &[Piece]) -> Vec<[f64; 2]> {
    let mut seen: BTreeMap<[usize; 2], usize> = BTreeMap::new();
    for piece in pieces {
        for k in 0..3 {
            let (a, b) = (piece.corners[k], piece.corners[(k + 1) % 3]);
            *seen.entry([a.min(b), a.max(b)]).or_default() += 1;
        }
    }
    let turned = |angle: f64| -> (Vec<[f64; 2]>, f64) {
        let (s, c) = angle.sin_cos();
        let moved: Vec<[f64; 2]> = flat
            .iter()
            .map(|q| [q[0] * c - q[1] * s, q[0] * s + q[1] * c])
            .collect();
        let low = moved
            .iter()
            .fold([f64::INFINITY; 2], |m, q| [m[0].min(q[0]), m[1].min(q[1])]);
        let high = moved.iter().fold([f64::NEG_INFINITY; 2], |m, q| {
            [m[0].max(q[0]), m[1].max(q[1])]
        });
        let area = (high[0] - low[0]) * (high[1] - low[1]);
        (
            moved
                .iter()
                .map(|q| [q[0] - low[0], q[1] - low[1]])
                .collect(),
            area,
        )
    };
    let mut best = turned(0.0);
    for [a, b] in seen.into_iter().filter(|(_, n)| *n == 1).map(|(e, _)| e) {
        let angle = -(flat[b][1] - flat[a][1]).atan2(flat[b][0] - flat[a][0]);
        let candidate = turned(angle);
        if candidate.1 < best.1 * (1.0 - 1e-9) {
            best = candidate;
        }
    }
    best.0
}

fn signed_area(uv: &[[f64; 2]], c: [usize; 3]) -> f64 {
    let (a, b, d) = (uv[c[0]], uv[c[1]], uv[c[2]]);
    ((b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1])) * 0.5
}

/// Solve for the UVs that minimise what the pieces miss being conformal,
/// with vertex `pin[0]` at the origin and `pin[1]` at `(gap, 0)`.
fn conformal(pieces: &[Piece], points: &[V3], pin: [usize; 2], gap: f64) -> Vec<[f64; 2]> {
    let count = points.len();
    // Unknowns: u of each vertex, then v of each vertex. Pinned ones are fixed.
    let mut fixed: BTreeMap<usize, f64> = BTreeMap::new();
    fixed.insert(pin[0], 0.0);
    fixed.insert(count + pin[0], 0.0);
    fixed.insert(pin[1], gap);
    fixed.insert(count + pin[1], 0.0);
    let mut free_of = vec![usize::MAX; 2 * count];
    let mut free = 0;
    for (column, slot) in free_of.iter_mut().enumerate() {
        if !fixed.contains_key(&column) {
            *slot = free;
            free += 1;
        }
    }
    // Rows of the least squares problem: real part then imaginary part of each piece.
    let mut rows: Vec<Vec<(usize, f64)>> = Vec::new();
    for piece in pieces {
        let (mut re, mut im) = (Vec::new(), Vec::new());
        for (&vertex, &(a, b)) in piece.corners.iter().zip(&piece.weights) {
            re.extend([(vertex, a), (count + vertex, -b)]);
            im.extend([(vertex, b), (count + vertex, a)]);
        }
        rows.push(re);
        rows.push(im);
    }
    let mut rhs = vec![0.0; free];
    let mut diagonal = vec![0.0; free];
    for row in &rows {
        let pinned: f64 = row
            .iter()
            .filter_map(|(c, w)| fixed.get(c).map(|x| w * x))
            .sum();
        for &(column, w) in row {
            if free_of[column] != usize::MAX {
                rhs[free_of[column]] -= w * pinned;
                diagonal[free_of[column]] += w * w;
            }
        }
    }
    let apply = |y: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0; free];
        for row in &rows {
            let r: f64 = row
                .iter()
                .filter(|(c, _)| free_of[*c] != usize::MAX)
                .map(|&(c, w)| w * y[free_of[c]])
                .sum();
            for &(c, w) in row {
                if free_of[c] != usize::MAX {
                    out[free_of[c]] += w * r;
                }
            }
        }
        out
    };
    // A direct solve in nested dissection order; conjugate gradients on the normal equations if the factor fails.
    let x = direct(pieces, points, &rows, &free_of, free, &rhs).unwrap_or_else(|| {
        let mut guess = vec![0.0; free];
        for (column, &slot) in free_of.iter().enumerate() {
            if slot != usize::MAX && column < count {
                guess[slot] = gap * 0.5;
            }
        }
        conjugate(&apply, &diagonal, &rhs, guess, 20 * free + 200, 1e-20)
    });
    let value = |column: usize| {
        fixed
            .get(&column)
            .copied()
            .unwrap_or_else(|| x[free_of[column]])
    };
    (0..count).map(|v| [value(v), value(count + v)]).collect()
}

/// The normal equations of `rows` over the free unknowns, factored in nested dissection order and solved.
fn direct(
    pieces: &[Piece],
    points: &[V3],
    rows: &[Vec<(usize, f64)>],
    free_of: &[usize],
    free: usize,
    rhs: &[f64],
) -> Option<Vec<f64>> {
    let count = points.len();
    let mut adjacent: Vec<Vec<usize>> = vec![Vec::new(); count];
    for piece in pieces {
        for k in 0..3 {
            let (from, to) = (piece.corners[k], piece.corners[(k + 1) % 3]);
            adjacent[from].push(to);
            adjacent[to].push(from);
        }
    }
    let mut rank = vec![0; count];
    for (at, vertex) in crate::sparse::dissect(points, &adjacent)
        .into_iter()
        .enumerate()
    {
        rank[vertex] = at;
    }
    let mut columns: Vec<usize> = (0..free_of.len())
        .filter(|c| free_of[*c] != usize::MAX)
        .collect();
    columns.sort_by_key(|&c| (rank[c % count], c >= count));
    let order: Vec<usize> = columns.iter().map(|&c| free_of[c]).collect();
    let mut entries: Vec<(usize, usize, f64)> = Vec::with_capacity(rows.len() * 21);
    for row in rows {
        let live: Vec<(usize, f64)> = row
            .iter()
            .filter(|(c, _)| free_of[*c] != usize::MAX)
            .map(|&(c, w)| (free_of[c], w))
            .collect();
        for (at, &(first, weight)) in live.iter().enumerate() {
            for &(second, other) in &live[at..] {
                entries.push((first, second, weight * other));
            }
        }
    }
    Some(crate::sparse::Factor::new(free, &entries, order)?.solve(rhs))
}
