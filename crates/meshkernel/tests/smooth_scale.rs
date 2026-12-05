//! Smoothing to a world scale: bands narrower than the scale go, and
//! Taubin keeps the size while plain Laplacian at that many steps shrinks.

use genos_meshkernel::{primitives, Mesh, SmoothMode};

/// A unit sphere with horizontal bands 0.15 apart, 0.005 deep.
fn banded() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 256, 192).unwrap_or_default();
    for p in mesh.model.vertices.values_mut() {
        let k = 1.0 + 0.005 * (p[1] * std::f64::consts::TAU / 0.15).sin();
        *p = [p[0] * k, p[1] * k, p[2] * k];
    }
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    mesh
}

/// Mean radius and the largest departure from it, on the middle band.
fn radii(mesh: &Mesh) -> (f64, f64) {
    let r: Vec<f64> = mesh
        .model
        .vertices
        .values()
        .filter(|p| p[1].abs() < 0.5)
        .map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt())
        .collect();
    let n = f64::from(u32::try_from(r.len()).unwrap_or(u32::MAX));
    let mean = r.iter().sum::<f64>() / n;
    (mean, r.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max))
}

#[test]
fn bands_under_the_scale_go_and_taubin_keeps_the_size() {
    let (_, before) = radii(&banded());
    let mut taubin = banded();
    let steps = taubin.smooth_selection_to_scale(0.15, SmoothMode::Taubin);
    let (mean, ripple) = radii(&taubin);
    let mut plain = banded();
    let plain_steps = plain.smooth_selection_to_scale(0.15, SmoothMode::Laplacian);
    let (shrunk, plain_ripple) = radii(&plain);
    assert!(steps.as_ref().is_ok_and(|n| *n > 5), "{steps:?}");
    assert!(ripple < 0.25 * before, "ripple {ripple} of {before}");
    assert!((mean - 1.0).abs() < 0.003, "Taubin kept the size: {mean}");
    assert!(plain_ripple < 0.25 * before);
    assert!(shrunk < mean - 0.001, "Laplacian shrinks: {shrunk}");
    assert!(plain_steps.is_ok());
    assert!(plain
        .smooth_selection_to_scale(0.0, SmoothMode::Taubin)
        .is_err());
    assert!(plain
        .smooth_selection_to_scale(0.15, SmoothMode::Relax)
        .is_err());
}

/// Why `scale` exists: per-step Taubin (pass band 0.1) leaves bands nine or
/// more edges long as they were, however many steps it runs.
#[test]
fn per_step_taubin_keeps_slow_bands() {
    let (_, before) = radii(&banded());
    let mut taubin = banded();
    assert!(taubin
        .smooth_selection_as(0.5, 100, SmoothMode::Taubin)
        .is_ok());
    let (_, ripple) = radii(&taubin);
    assert!(ripple > 0.8 * before, "kept {ripple} of {before}");
}

/// The mask scales the whole change: a vertex left a tenth free moves a
/// tenth as far as a free one, however many steps the scale takes.
#[test]
fn the_mask_scales_the_whole_change() {
    let start = banded();
    let mut free = banded();
    assert!(free
        .smooth_selection_to_scale(0.15, SmoothMode::Taubin)
        .is_ok());
    let mut held = banded();
    for v in held.model.vertices.keys().copied().collect::<Vec<_>>() {
        held.mask.insert(v, 0.9);
    }
    assert!(held
        .smooth_selection_to_scale(0.15, SmoothMode::Taubin)
        .is_ok());
    let moved = |m: &Mesh| {
        m.model
            .vertices
            .iter()
            .map(|(v, p)| {
                let q = start.model.vertices[v];
                ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
            })
            .fold(0.0, f64::max)
    };
    let ratio = moved(&held) / moved(&free);
    assert!((ratio - 0.1).abs() < 0.01, "moved {ratio} as far");
}
