//! Relax and volume-preserving (Taubin) smoothing, on a selection and as
//! brushes.

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::{primitives, Mesh, SmoothMode};

fn radius(p: [f64; 3]) -> f64 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// Mean and spread of the distance from the centre.
fn radii(mesh: &Mesh) -> (f64, f64) {
    let r: Vec<f64> = mesh.model.vertices.values().map(|p| radius(*p)).collect();
    let n = f64::from(u32::try_from(r.len()).unwrap_or(u32::MAX));
    let mean = r.iter().sum::<f64>() / n;
    let spread = (r.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
    (mean, spread)
}

fn noisy() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    let _ = mesh.randomize(0.03, 7);
    mesh
}

#[test]
fn taubin_removes_noise_without_the_shrink_of_plain_smoothing() {
    let (_, noise) = radii(&noisy());
    let mut plain = noisy();
    let _ = plain.smooth_selection_as(0.5, 10, SmoothMode::Laplacian);
    let mut kept = noisy();
    let _ = kept.smooth_selection_as(0.5, 10, SmoothMode::Taubin);
    let (plain_mean, plain_spread) = radii(&plain);
    let (kept_mean, kept_spread) = radii(&kept);
    assert!(plain_mean < 0.97, "plain smoothing shrinks: {plain_mean}");
    assert!(
        (kept_mean - 1.0).abs() < 0.01,
        "taubin keeps the size: {kept_mean}"
    );
    assert!(
        kept_spread < noise * 0.5,
        "noise {noise} plain {plain_spread} kept {kept_spread}"
    );
}

/// Slide vertices along the surface (no change of radius); relax evens the
/// spacing while the radius stays put, where plain smoothing shrinks it.
#[test]
fn relax_evens_the_spacing_without_moving_off_the_surface() {
    let slid = || {
        let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
        let ids: Vec<u64> = mesh.model.vertices.keys().copied().collect();
        for (k, id) in ids.iter().enumerate() {
            let p = mesh.model.vertices[id];
            let turn: f64 = if k % 2 == 0 { 0.03 } else { -0.03 };
            let (s, c) = turn.sin_cos();
            mesh.model
                .vertices
                .insert(*id, [p[0] * c - p[2] * s, p[1], p[0] * s + p[2] * c]);
        }
        mesh.selection.vertices = ids.into_iter().collect();
        mesh
    };
    let spacing = |mesh: &Mesh| {
        let edges: Vec<f64> = mesh
            .model
            .faces
            .values()
            .flat_map(|f| (0..f.len()).map(move |i| (f[i], f[(i + 1) % f.len()])))
            .map(|(a, b)| {
                let (p, q) = (mesh.model.vertices[&a], mesh.model.vertices[&b]);
                radius([p[0] - q[0], p[1] - q[1], p[2] - q[2]])
            })
            .collect();
        let n = f64::from(u32::try_from(edges.len()).unwrap_or(u32::MAX));
        let mean = edges.iter().sum::<f64>() / n;
        (edges.iter().map(|e| (e - mean).powi(2)).sum::<f64>() / n).sqrt() / mean
    };
    let before = spacing(&slid());
    let mut relaxed = slid();
    let _ = relaxed.smooth_selection_as(0.5, 5, SmoothMode::Relax);
    let mut plain = slid();
    let _ = plain.smooth_selection_as(0.5, 5, SmoothMode::Laplacian);
    assert!(
        spacing(&relaxed) < before * 0.8,
        "{} vs {before}",
        spacing(&relaxed)
    );
    let (relaxed_mean, _) = radii(&relaxed);
    let (plain_mean, _) = radii(&plain);
    assert!((relaxed_mean - 1.0).abs() < (plain_mean - 1.0).abs() * 0.5);
    assert!(SmoothMode::parse("bumpy").is_err());
}

#[test]
fn the_taubin_brush_keeps_more_volume_than_smooth() {
    let dab = |kind: Brush| {
        let mut mesh = noisy();
        mesh.selection.vertices.clear();
        for _ in 0..8 {
            let _ = mesh.brush(kind, [0.0, 1.0, 0.0], 0.7, 0.6, [0.0; 3]);
        }
        let top: Vec<f64> = mesh
            .model
            .vertices
            .values()
            .filter(|p| p[1] > 0.8)
            .map(|p| radius(*p))
            .collect();
        top.iter().sum::<f64>() / f64::from(u32::try_from(top.len()).unwrap_or(1))
    };
    let smooth = dab(Brush::Smooth);
    let taubin = dab(Brush::Taubin);
    let relax = dab(Brush::Relax);
    assert!(
        (taubin - 1.0).abs() < (smooth - 1.0).abs() * 0.5,
        "taubin {taubin} smooth {smooth}"
    );
    assert!(
        (relax - 1.0).abs() < (smooth - 1.0).abs(),
        "relax {relax} smooth {smooth}"
    );
    assert_eq!(Brush::parse("relax"), Ok(Brush::Relax));
    assert_eq!(Brush::parse("taubin"), Ok(Brush::Taubin));
}
