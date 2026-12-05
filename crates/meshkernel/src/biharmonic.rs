//! Smooth-by-construction displacement fields on a mesh: minimise the
//! bi-Laplacian energy `|L d|^2` of a per-vertex displacement `d` plus soft
//! constraints `w (a . d - g)^2` and a light anchor `eps |d|^2`, with some
//! vertices held at zero. Solved matrix-free by Jacobi-preconditioned
//! conjugate gradients on a Laplacian whose neighbour weights are given
//! (inverse edge length makes it follow the geometry where the mesh density
//! changes, which the uniform one does not), so there is no row, slice or
//! axis structure for a correction to band along.

type V3 = [f64; 3];

/// A soft constraint on one vertex: `a . d = g` with weight `w`, `a` a unit vector.
#[derive(Clone, Copy, Debug)]
pub struct Constraint {
    pub vertex: usize,
    pub a: V3,
    pub g: f64,
    pub w: f64,
}

/// The problem: neighbours of every vertex, which vertices may move, and the
/// anchor weight that sets how far a lone constraint's influence spreads
/// (about `edge / eps^(1/4)`).
pub struct Field<'a> {
    /// Each vertex's neighbours with weights summing to one.
    pub neighbours: &'a [Vec<(usize, f64)>],
    pub free: &'a [bool],
    pub eps: f64,
}

/// `eps` that gives a lone constraint a reach of about `reach` on a mesh whose
/// edges are `edge` long.
#[must_use]
pub fn anchor_for(edge: f64, reach: f64) -> f64 {
    (edge / reach.max(edge)).powi(4)
}

impl Field<'_> {
    fn laplacian(&self, x: &[V3]) -> Vec<V3> {
        self.neighbours
            .iter()
            .enumerate()
            .map(|(i, nb)| {
                if nb.is_empty() {
                    return [0.0; 3];
                }
                let mut m = [0.0; 3];
                for (j, w) in nb {
                    for c in 0..3 {
                        m[c] += x[*j][c] * w;
                    }
                }
                [x[i][0] - m[0], x[i][1] - m[1], x[i][2] - m[2]]
            })
            .collect()
    }

    fn laplacian_t(&self, y: &[V3]) -> Vec<V3> {
        let mut z = y.to_vec();
        for (i, nb) in self.neighbours.iter().enumerate() {
            if nb.is_empty() {
                continue;
            }
            for (j, w) in nb {
                for c in 0..3 {
                    z[*j][c] -= y[i][c] * w;
                }
            }
        }
        z
    }

    fn apply(&self, x: &[V3], blocks: &[[[f64; 3]; 3]]) -> Vec<V3> {
        let mut out = self.laplacian_t(&self.laplacian(x));
        for (i, o) in out.iter_mut().enumerate() {
            if !self.free[i] {
                *o = [0.0; 3];
                continue;
            }
            let b = &blocks[i];
            for r in 0..3 {
                o[r] +=
                    self.eps * x[i][r] + b[r][0] * x[i][0] + b[r][1] * x[i][1] + b[r][2] * x[i][2];
            }
        }
        out
    }

    /// The displacement field. Fixed vertices get zero.
    #[must_use]
    pub fn solve(&self, constraints: &[Constraint], iterations: usize, tolerance: f64) -> Vec<V3> {
        let count = self.neighbours.len();
        let mut blocks = vec![[[0.0; 3]; 3]; count];
        let mut rhs = vec![[0.0; 3]; count];
        for c in constraints {
            if c.vertex >= count || !self.free[c.vertex] {
                continue;
            }
            for res in 0..3 {
                rhs[c.vertex][res] += c.w * c.a[res] * c.g;
                for s in 0..3 {
                    blocks[c.vertex][res][s] += c.w * c.a[res] * c.a[s];
                }
            }
        }
        // Jacobi: diag(L^T L)_ii = 1 + sum over neighbours k of i (1/deg k)^2
        // (+ cross terms ignored), plus the anchor and the constraint block.
        let mut diag = vec![[1.0; 3]; count];
        for (i, nb) in self.neighbours.iter().enumerate() {
            let mut d = if nb.is_empty() { 0.0 } else { 1.0 };
            for (k, _) in nb {
                let w = self.neighbours[*k]
                    .iter()
                    .find(|(j, _)| *j == i)
                    .map_or(0.0, |(_, w)| *w);
                d += w * w;
            }
            for c in 0..3 {
                diag[i][c] = (d + self.eps + blocks[i][c][c]).max(1e-12);
            }
        }
        let dot = |a: &[V3], b: &[V3]| {
            a.iter()
                .zip(b)
                .map(|(dir, q)| dir[0] * q[0] + dir[1] * q[1] + dir[2] * q[2])
                .sum::<f64>()
        };
        let mut sol = vec![[0.0; 3]; count];
        let mut res = rhs.clone();
        let precondition = |res: &[V3]| {
            res.iter()
                .zip(&diag)
                .map(|(v, d)| [v[0] / d[0], v[1] / d[1], v[2] / d[2]])
                .collect::<Vec<V3>>()
        };
        let mut pre = precondition(&res);
        let mut dir = pre.clone();
        let mut rz = dot(&res, &pre);
        let stop = dot(&rhs, &rhs).sqrt() * tolerance;
        for _ in 0..iterations {
            if dot(&res, &res).sqrt() <= stop {
                break;
            }
            let ap = self.apply(&dir, &blocks);
            let pap = dot(&dir, &ap);
            if pap.abs() < 1e-300 {
                break;
            }
            let alpha = rz / pap;
            for i in 0..count {
                for c in 0..3 {
                    sol[i][c] += alpha * dir[i][c];
                    res[i][c] -= alpha * ap[i][c];
                }
            }
            pre = precondition(&res);
            let next = dot(&res, &pre);
            let beta = next / rz;
            rz = next;
            for i in 0..count {
                for c in 0..3 {
                    dir[i][c] = pre[i][c] + beta * dir[i][c];
                }
            }
        }
        sol
    }
}
