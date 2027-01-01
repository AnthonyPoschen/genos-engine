//! A bounded, damped least-squares solve for offline rig fitting.
fn solve(mut matrix: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let n = matrix.len();
    for col in 0..n {
        let pivot =
            (col..n).max_by(|&a, &b| matrix[a][col].abs().total_cmp(&matrix[b][col].abs()))?;
        matrix.swap(pivot, col);
        let d = matrix[col][col];
        if d.abs() < 1e-20 {
            return None;
        }
        for a in &mut matrix[col][col..] {
            *a /= d;
        }
        let row = matrix[col].clone();
        for (i, other) in matrix.iter_mut().enumerate() {
            if i == col {
                continue;
            }
            let factor = other[col];
            for j in col..=n {
                other[j] -= factor * row[j];
            }
        }
    }
    Some(matrix.iter().map(|r| r[n]).collect())
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
/// The evaluation budget includes finite differences. Bounds may be infinite.
/// # Panics
/// All three parameter slices must have equal lengths and ordered bounds.
/// The residual count must stay fixed.
pub fn least_squares(
    start: &[f64],
    lower: &[f64],
    upper: &[f64],
    max_evals: usize,
    mut residuals: impl FnMut(&[f64]) -> Vec<f64>,
) -> Vec<f64> {
    let n = start.len();
    assert_eq!(n, lower.len());
    assert_eq!(n, upper.len());
    let bound = |i: usize, v: f64| v.clamp(lower[i], upper[i]);
    let mut x: Vec<_> = start
        .iter()
        .enumerate()
        .map(|(i, &v)| bound(i, v))
        .collect();
    if n == 0 || max_evals == 0 {
        return x;
    }
    let mut r = residuals(&x);
    let mut used = 1;
    let mut damping = 1e-3;
    while max_evals - used > n {
        let mut jac = Vec::<Vec<f64>>::new();
        for i in 0..n {
            let mut trial = x.clone();
            let delta = 1e-6 * x[i].abs().max(1.);
            trial[i] = bound(
                i,
                x[i] + if upper[i] - x[i] >= x[i] - lower[i] {
                    delta
                } else {
                    -delta
                },
            );
            let step = trial[i] - x[i];
            if step == 0. {
                jac.push(vec![0.; r.len()]);
                continue;
            }
            let values = residuals(&trial);
            used += 1;
            assert_eq!(values.len(), r.len());
            jac.push(values.iter().zip(&r).map(|(a, b)| (a - b) / step).collect());
        }
        let equations: Vec<Vec<_>> = jac
            .iter()
            .map(|a| {
                jac.iter()
                    .map(|b| dot(a, b))
                    .chain(std::iter::once(-dot(a, &r)))
                    .collect()
            })
            .collect();
        loop {
            if used == max_evals || damping > 1e14 {
                return x;
            }
            let mut h = equations.clone();
            for (i, row) in h.iter_mut().enumerate() {
                row[i] += damping * row[i].max(1e-8);
            }
            let Some(step) = solve(h) else {
                damping *= 10.;
                continue;
            };
            let trial: Vec<_> = (0..n).map(|i| bound(i, x[i] + step[i])).collect();
            if trial.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-10) {
                return x;
            }
            let values = residuals(&trial);
            used += 1;
            assert_eq!(values.len(), r.len());
            if dot(&values, &values) < dot(&r, &r) {
                x = trial;
                r = values;
                damping = (damping / 3.).max(1e-12);
                break;
            }
            damping *= 10.;
        }
    }
    x
}
#[test]
fn stops_at_a_bound() {
    let x = least_squares(&[0., 0.], &[-1.; 2], &[1.; 2], 50, |p| {
        vec![p[0] - 2., p[1] + 0.25]
    });
    assert!((x[0] - 1.).abs() < 1e-8 && (x[1] + 0.25).abs() < 1e-8);
}
