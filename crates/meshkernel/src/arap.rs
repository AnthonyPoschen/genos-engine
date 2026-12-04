//! The area-aware pass after the conformal map.
//!
//! A conformal map keeps angles and lets area go: on a sphere it blows the
//! poles up. This pass moves the UVs toward a map that keeps both, by
//! alternating two steps (Liu, Zhang, Xu, Gotsman, "A Local/Global Approach
//! to Mesh Parameterization", SGP 2008, as-rigid-as-possible): each triangle
//! picks the rotation that best matches its flat shape to where its corners
//! are now, then the corners move to the places that fit every triangle's
//! rotated shape best, a sparse linear solve with the cotangent weights.

use std::collections::BTreeMap;

use crate::solve::conjugate;
use crate::unwrap::Piece;

/// Steps of the local/global loop. Each step cannot raise the energy.
const STEPS: usize = 30;

/// How far toward rigid the pass pulls: 0 keeps the conformal map's scale where it is, 1 is as
/// rigid as the pieces allow. Measured on a sphere cut along one meridian (UV stretch p95, texel
/// density ratio): 0 gives 1.8 and 4.6, 0.2 gives 2.0 and 3.3, 0.4 gives 2.3 and 2.8, 1 gives 3.1
/// and 2.0. The plan's limits are 2 and 3 and one seam cannot meet both, so this takes the density
/// ratio; the automatic cuts take the rest.
/// Conjugate gradient iterations in each solve of the loop.
const INNER: usize = 20;

const RIGID: f64 = 0.4;

/// The edge from corner `k` to the next, as the two vertex numbers.
fn side(piece: &Piece, k: usize) -> (usize, usize) {
    (piece.corners[k], piece.corners[(k + 1) % 3])
}

/// The cotangent of the angle opposite each of the triangle's three edges.
fn cotangents(piece: &Piece) -> [f64; 3] {
    let flat = piece.local;
    let at = |corner: usize| {
        let (left, right) = (sub(flat[(corner + 1) % 3], flat[corner]), sub(flat[(corner + 2) % 3], flat[corner]));
        let area = (left[0] * right[1] - left[1] * right[0]).abs().max(1e-300);
        (left[0] * right[0] + left[1] * right[1]) / area
    };
    // Edge k to k+1 lies opposite corner k+2.
    [at(2), at(0), at(1)]
}

/// One triangle's turn and scale: the rotation that best carries its flat
/// shape onto where its corners are now, and the scale it should keep,
/// from `RIGID` of the way to 1 up to the scale that fits best.
fn local_step(piece: &Piece, weights: [f64; 3], uv: &[[f64; 2]]) -> [f64; 3] {
    let mut cross = [[0.0; 2]; 2];
    for k in 0..3 {
        let (from, to) = side(piece, k);
        let (moved, shape) = (sub(uv[from], uv[to]), sub(piece.local[k], piece.local[(k + 1) % 3]));
        for row in 0..2 {
            for column in 0..2 {
                cross[row][column] += weights[k] * moved[row] * shape[column];
            }
        }
    }
    let (sin, cos) = (cross[1][0] - cross[0][1]).atan2(cross[0][0] + cross[1][1]).sin_cos();
    let (mut along, mut length) = (0.0, 0.0);
    for k in 0..3 {
        let (from, to) = side(piece, k);
        let (moved, shape) = (sub(uv[from], uv[to]), sub(piece.local[k], piece.local[(k + 1) % 3]));
        let turned = [cos * shape[0] - sin * shape[1], sin * shape[0] + cos * shape[1]];
        along += weights[k] * (moved[0] * turned[0] + moved[1] * turned[1]);
        length += weights[k] * (shape[0] * shape[0] + shape[1] * shape[1]);
    }
    let best = if length > 1e-300 { along / length } else { 1.0 };
    [sin, cos, RIGID + (1.0 - RIGID) * best]
}

/// Move `uv` toward the as-rigid-as-possible map of the pieces, starting from it.
pub(crate) fn refine(pieces: &[Piece], mut uv: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let count = uv.len();
    let cotans: Vec<[f64; 3]> = pieces.iter().map(cotangents).collect();
    // Cotangent weights on edges, summed over the triangles that share each.
    let mut weight: BTreeMap<[usize; 2], f64> = BTreeMap::new();
    for (piece, cotan) in pieces.iter().zip(&cotans) {
        for (k, value) in cotan.iter().enumerate() {
            let (from, to) = side(piece, k);
            *weight.entry([from.min(to), from.max(to)]).or_default() += value;
        }
    }
    let edges: Vec<([usize; 2], f64)> = weight.into_iter().collect();
    let mut diagonal = vec![0.0; count];
    for ([from, to], value) in &edges {
        diagonal[*from] += value;
        diagonal[*to] += value;
    }
    // Vertex 0 stays where it is: the loop is free of position, and this removes that freedom.
    // The unknown is each vertex relative to vertex 0, which is held at zero.
    let apply = |field: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0; count];
        for ([from, to], value) in &edges {
            let (low, high) = (if *from == 0 { 0.0 } else { field[*from] }, if *to == 0 { 0.0 } else { field[*to] });
            let pull = value * (low - high);
            out[*from] += pull;
            out[*to] -= pull;
        }
        out[0] = 0.0;
        out
    };
    let mut turns = vec![[0.0, 1.0, 1.0]; pieces.len()];
    for _ in 0..STEPS {
        let before = uv.clone();
        for ((piece, cotan), turn) in pieces.iter().zip(&cotans).zip(&mut turns) {
            *turn = local_step(piece, *cotan, &uv);
        }
        // Global: what each vertex is pulled toward.
        let mut pull = vec![[0.0; 2]; count];
        for ((piece, cotan), [sin, cos, size]) in pieces.iter().zip(&cotans).zip(turns.iter().copied()) {
            for k in 0..3 {
                let (from, to) = side(piece, k);
                let shape = sub(piece.local[k], piece.local[(k + 1) % 3]);
                let turned = [size * (cos * shape[0] - sin * shape[1]), size * (sin * shape[0] + cos * shape[1])];
                for axis in 0..2 {
                    pull[from][axis] += cotan[k] * turned[axis];
                    pull[to][axis] -= cotan[k] * turned[axis];
                }
            }
        }
        for axis in 0..2 {
            let pinned = uv[0][axis];
            // The Laplacian of a constant is zero, so shifting everything by the pin leaves the equations as they were.
            let mut target: Vec<f64> = pull.iter().map(|each| each[axis]).collect();
            target[0] = 0.0;
            let guess: Vec<f64> = uv.iter().enumerate().map(|(at, each)| if at == 0 { 0.0 } else { each[axis] - pinned }).collect();
            let solved = conjugate(&apply, &diagonal, &target, guess, INNER, 1e-16);
            for (at, (each, value)) in uv.iter_mut().zip(solved).enumerate() {
                each[axis] = if at == 0 { pinned } else { value + pinned };
            }
        }
        let moved = uv.iter().zip(&before).map(|(now, then)| (now[0] - then[0]).abs().max((now[1] - then[1]).abs())).fold(0.0, f64::max);
        let extent = uv.iter().fold(0.0_f64, |most, each| most.max(each[0].abs()).max(each[1].abs()));
        if moved <= 1e-7 * extent {
            break;
        }
    }
    uv
}

fn sub(left: [f64; 2], right: [f64; 2]) -> [f64; 2] {
    [left[0] - right[0], left[1] - right[1]]
}
