//! The one linear solver the unwrap uses: preconditioned conjugate gradients
//! on a symmetric positive semi-definite operator given as a function.

/// Solve `apply(x) = target` from `guess`, with a Jacobi preconditioner.
/// Stops after `iterations`, or when the residual's square falls under
/// `tolerance` times the target's.
pub(crate) fn conjugate(
    apply: &impl Fn(&[f64]) -> Vec<f64>,
    diagonal: &[f64],
    target: &[f64],
    mut guess: Vec<f64>,
    iterations: usize,
    tolerance: f64,
) -> Vec<f64> {
    let precondition = |residual: &[f64]| -> Vec<f64> {
        residual
            .iter()
            .zip(diagonal)
            .map(|(value, scale)| {
                if scale.abs() > 1e-12 {
                    value / scale
                } else {
                    *value
                }
            })
            .collect()
    };
    let dot =
        |left: &[f64], right: &[f64]| -> f64 { left.iter().zip(right).map(|(a, b)| a * b).sum() };
    let start = apply(&guess);
    let mut residual: Vec<f64> = target
        .iter()
        .zip(&start)
        .map(|(want, have)| want - have)
        .collect();
    let mut scaled = precondition(&residual);
    let mut direction = scaled.clone();
    let mut inner = dot(&residual, &scaled);
    let floor = tolerance * dot(target, target).max(1e-300);
    for _ in 0..iterations {
        if dot(&residual, &residual) < floor {
            break;
        }
        let moved = apply(&direction);
        let curve = dot(&direction, &moved);
        if curve <= 0.0 {
            break;
        }
        let step = inner / curve;
        for at in 0..guess.len() {
            guess[at] += step * direction[at];
            residual[at] -= step * moved[at];
        }
        scaled = precondition(&residual);
        let next = dot(&residual, &scaled);
        let beta = next / inner;
        inner = next;
        for at in 0..guess.len() {
            direction[at] = scaled[at] + beta * direction[at];
        }
    }
    guess
}
