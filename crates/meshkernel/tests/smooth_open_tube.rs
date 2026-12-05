//! Smoothing an open tube (a neck with its seam ring open) keeps its radius:
//! the open rings are held and Taubin gives back what it takes from broad
//! forms, so only relief narrower than the scale goes.

use genos_meshkernel::{primitives, Mesh, SmoothMode};

/// An open tube of radius 0.06 and height about 0.12, 64 round, with a 2 mm
/// ripple of wavelength 12 mm along its height.
fn tube() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 64, 48).unwrap_or_default();
    let caps: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, f)| f.iter().any(|v| mesh.model.vertices[v][1].abs() > 0.75))
        .map(|(id, _)| *id)
        .collect();
    for id in caps {
        mesh.model.faces.remove(&id);
    }
    let used: std::collections::BTreeSet<u64> =
        mesh.model.faces.values().flatten().copied().collect();
    mesh.model.vertices.retain(|v, _| used.contains(v));
    for p in mesh.model.vertices.values_mut() {
        let r = p[0].hypot(p[2]).max(1e-9);
        let y = p[1] * 0.08;
        let k = 0.06 + 0.002 * (y * std::f64::consts::TAU / 0.012).sin();
        *p = [p[0] / r * k, y, p[2] / r * k];
    }
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    mesh
}

fn mean_radius(mesh: &Mesh) -> f64 {
    let r: Vec<f64> = mesh
        .model
        .vertices
        .values()
        .map(|p| p[0].hypot(p[2]))
        .collect();
    r.iter().sum::<f64>() / f64::from(u32::try_from(r.len()).unwrap_or(1))
}

fn ripple(mesh: &Mesh) -> f64 {
    let m = mean_radius(mesh);
    mesh.model
        .vertices
        .values()
        .filter(|p| p[1].abs() < 0.03)
        .map(|p| (p[0].hypot(p[2]) - m).abs())
        .fold(0.0, f64::max)
}

#[test]
fn taubin_to_a_scale_keeps_an_open_tube_s_radius() {
    let mut mesh = tube();
    let (r0, w0) = (mean_radius(&mesh), ripple(&mesh));
    mesh.smooth_selection_to_scale(0.02, SmoothMode::Taubin)
        .unwrap_or_default();
    let (r1, w1) = (mean_radius(&mesh), ripple(&mesh));
    assert!((r1 - r0).abs() < 0.01 * r0, "radius {r0} became {r1}");
    assert!(w1 < 0.5 * w0, "the ripple went: {w0} to {w1}");
}

#[test]
fn taubin_by_steps_keeps_an_open_tube_s_radius() {
    let mut mesh = tube();
    let r0 = mean_radius(&mesh);
    mesh.smooth_selection_as(0.5, 20, SmoothMode::Taubin)
        .unwrap_or_default();
    let r1 = mean_radius(&mesh);
    assert!((r1 - r0).abs() < 0.01 * r0, "radius {r0} became {r1}");
}

#[test]
fn plain_laplacian_does_shrink_it() {
    // The known-bad case the Taubin tests guard against.
    let mut mesh = tube();
    let r0 = mean_radius(&mesh);
    mesh.smooth_selection_as(0.5, 100, SmoothMode::Laplacian)
        .unwrap_or_default();
    assert!(mean_radius(&mesh) < r0 - 0.0005, "Laplacian shrinks a tube");
}
