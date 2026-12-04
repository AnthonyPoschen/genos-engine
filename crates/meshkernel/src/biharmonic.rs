//! Smooth-by-construction displacement fields on a mesh: minimise the
//! bi-Laplacian energy `|L d|^2` of a per-vertex displacement `d` plus soft
//! constraints `w (a . d - g)^2` and a light anchor `eps |d|^2`, with some
//! vertices held at zero. Solved matrix-free by Jacobi-preconditioned
//! conjugate gradients on the uniform Laplacian, so there is no row, slice or
//! axis structure for a correction to band along.

type V3 = [f64; 3];

fn f(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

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
    pub neighbours: &'a [Vec<usize>],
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
                let k = f(nb.len());
                let mut m = [0.0; 3];
                for j in nb {
                    for c in 0..3 {
                        m[c] += x[*j][c] / k;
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
            let k = f(nb.len());
            for j in nb {
                for c in 0..3 {
                    z[*j][c] -= y[i][c] / k;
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
                o[r] += self.eps * x[i][r] + b[r][0] * x[i][0] + b[r][1] * x[i][1] + b[r][2] * x[i][2];
            }
        }
        out
    }

    /// The displacement field. Fixed vertices get zero.
    #[must_use]
    pub fn solve(&self, constraints: &[Constraint], iterations: usize, tolerance: f64) -> Vec<V3> {
        let n = self.neighbours.len();
        let mut blocks = vec![[[0.0; 3]; 3]; n];
        let mut rhs = vec![[0.0; 3]; n];
        for c in constraints {
            if c.vertex >= n || !self.free[c.vertex] {
                continue;
            }
            for r in 0..3 {
                rhs[c.vertex][r] += c.w * c.a[r] * c.g;
                for s in 0..3 {
                    blocks[c.vertex][r][s] += c.w * c.a[r] * c.a[s];
                }
            }
        }
        // Jacobi: diag(L^T L)_ii = 1 + sum over neighbours k of i (1/deg k)^2
        // (+ cross terms ignored), plus the anchor and the constraint block.
        let mut diag = vec![[1.0; 3]; n];
        for (i, nb) in self.neighbours.iter().enumerate() {
            let mut d = if nb.is_empty() { 0.0 } else { 1.0 };
            for k in nb {
                let deg = f(self.neighbours[*k].len().max(1));
                d += 1.0 / (deg * deg);
            }
            for c in 0..3 {
                diag[i][c] = (d + self.eps + blocks[i][c][c]).max(1e-12);
            }
        }
        let dot = |a: &[V3], b: &[V3]| a.iter().zip(b).map(|(p, q)| p[0] * q[0] + p[1] * q[1] + p[2] * q[2]).sum::<f64>();
        let mut x = vec![[0.0; 3]; n];
        let mut r = rhs.clone();
        let precondition = |r: &[V3]| r.iter().zip(&diag).map(|(v, d)| [v[0] / d[0], v[1] / d[1], v[2] / d[2]]).collect::<Vec<V3>>();
        let mut z = precondition(&r);
        let mut p = z.clone();
        let mut rz = dot(&r, &z);
        let stop = dot(&rhs, &rhs).sqrt() * tolerance;
        for _ in 0..iterations {
            if dot(&r, &r).sqrt() <= stop {
                break;
            }
            let ap = self.apply(&p, &blocks);
            let pap = dot(&p, &ap);
            if pap.abs() < 1e-300 {
                break;
            }
            let alpha = rz / pap;
            for i in 0..n {
                for c in 0..3 {
                    x[i][c] += alpha * p[i][c];
                    r[i][c] -= alpha * ap[i][c];
                }
            }
            z = precondition(&r);
            let next = dot(&r, &z);
            let beta = next / rz;
            rz = next;
            for i in 0..n {
                for c in 0..3 {
                    p[i][c] = z[i][c] + beta * p[i][c];
                }
            }
        }
        x
    }
}
