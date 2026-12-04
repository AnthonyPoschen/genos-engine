//! The opt-in surface-quality evaluator: a smooth form passes the organic
//! profile, stroke artefacts fail it, and a deliberate crease is not a
//! fault under the hard-surface profile or when it is masked out.

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::surface_quality::{Profile, Scope};
use genos_meshkernel::tip::Tip;
use genos_meshkernel::{primitives, Mesh};

fn smooth_ball() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    let _ = mesh.subdivide(1, &[]);
    mesh
}

fn scope(scale: f64) -> Scope {
    Scope {
        scale,
        ..Scope::default()
    }
}

fn organic() -> Profile {
    Profile::named("organic").unwrap_or_else(|_| unreachable_profile())
}

fn unreachable_profile() -> Profile {
    Profile {
        name: String::new(),
        rough_degrees: 0.0,
        p95_degrees: 0.0,
        max_ridges: 0,
        max_crescents: 0,
        max_bumps: 0,
        lines_allowed: false,
        band_p95_degrees: 0.0,
        max_bands: 0,
    }
}

/// Small pointed dabs in a row and a few stray ones: stroke artefacts.
fn stroked() -> Mesh {
    let mut mesh = smooth_ball();
    for k in 0..9 {
        let x = -0.4 + 0.1 * f64::from(k);
        let z = (1.0 - x * x).sqrt();
        let _ = mesh.brush(Brush::Draw, [x, 0.0, z], 0.08, 0.02, [0.0; 3]);
    }
    for at in [[0.0, 0.6, 0.8], [0.6, -0.5, 0.62]] {
        let _ = mesh.brush(Brush::Inflate, at, 0.07, 0.02, [0.0; 3]);
    }
    mesh
}

/// A straight crease cut across the front, as a panel line.
fn creased() -> (Mesh, Vec<u64>) {
    let mut mesh = smooth_ball();
    let tip = Tip::default();
    for k in 0..=40 {
        let y = -0.6 + 0.03 * f64::from(k);
        let z = (1.0 - y * y).sqrt();
        let _ = mesh.brush_tip(Brush::Crease, [0.0, y, z], 0.05, 0.01, [0.0; 3], &tip);
    }
    let near: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() < 0.09 && p[2] > 0.0 && p[1].abs() < 0.72)
        .map(|(id, _)| *id)
        .collect();
    (mesh, near)
}

#[test]
fn a_smooth_form_passes_and_stroke_artefacts_fail_the_organic_profile() {
    let smooth = smooth_ball().surface_quality(&organic(), &scope(0.0));
    assert!(smooth.pass, "smooth: {smooth:?}");
    let rough = stroked().surface_quality(&organic(), &scope(0.0));
    assert!(!rough.pass, "stroked: {rough:?}");
    assert_ne!(rough.faults.len(), 0);
    assert!(rough.p95_degrees > smooth.p95_degrees);
}

#[test]
fn a_deliberate_crease_is_not_a_fault_for_hard_surface_or_when_masked() {
    let (mut mesh, near) = creased();
    let flagged = mesh.surface_quality(&organic(), &scope(0.0));
    assert!(!flagged.pass, "organic flags the crease: {flagged:?}");
    let hard = Profile::named("hard_surface").unwrap_or_else(|_| unreachable_profile());
    let kept = mesh.surface_quality(&hard, &scope(0.0));
    assert!(kept.pass, "hard surface keeps the crease: {kept:?}");
    assert!(kept.faults.iter().all(|f| f.kind == "bump"));
    mesh.selection.vertices = near.into_iter().collect();
    let _ = mesh.mask_selection(1.0);
    let masked = mesh.surface_quality(
        &organic(),
        &Scope {
            skip_masked: true,
            ..Scope::default()
        },
    );
    assert!(masked.pass, "masked out: {masked:?}");
}

#[test]
fn thresholds_are_parameters_and_nothing_runs_it_by_default() {
    let mesh = stroked();
    let mut lenient = organic();
    lenient.rough_degrees = 90.0;
    lenient.p95_degrees = 90.0;
    lenient.max_bands = usize::MAX;
    assert!(mesh.surface_quality(&lenient, &scope(0.0)).pass);
    assert!(Profile::named("shiny").is_err());
    let report =
        genos_meshcheck::evaluate(&mesh.model, &genos_meshcheck::Options::default()).to_json();
    let text = genos_json::encode(&report);
    assert!(!text.contains("surface_quality") && !text.contains("crescent"));
}

/// A ball with slow horizontal bands, 0.25 apart and 0.004 deep: a sweep of
/// stroke rows. Too slow for the lump scale, plain for the band scale.
fn banded() -> Mesh {
    let mut mesh = smooth_ball();
    for p in mesh.model.vertices.values_mut() {
        let k = 1.0 + 0.004 * (p[1] * std::f64::consts::TAU / 0.25).sin();
        *p = [p[0] * k, p[1] * k, p[2] * k];
    }
    mesh
}

#[test]
fn slow_bands_fail_the_organic_profile_at_the_band_scale() {
    let smooth = smooth_ball().surface_quality(&organic(), &scope(0.0));
    let report = banded().surface_quality(&organic(), &scope(0.0));
    assert!(
        report.p95_degrees <= organic().p95_degrees,
        "the lump scale misses them: {report:?}"
    );
    assert!(!report.pass, "bands: {report:?}");
    assert!(
        report.band_p95_degrees > 2.0 * smooth.band_p95_degrees.max(0.05),
        "{} vs {}",
        report.band_p95_degrees,
        smooth.band_p95_degrees
    );
    assert!(report.faults.iter().any(|f| f.kind == "band"));
    assert!(
        smooth.band_p95_degrees <= organic().band_p95_degrees,
        "{smooth:?}"
    );
}
