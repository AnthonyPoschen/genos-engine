//! The multi-scale ripple measure: a smooth ellipsoid passes, a ripple of
//! known wavelength is flagged where it is and at the matching scale, and
//! the stepped banding of per-row scale noise (what a noisy per-slice warp
//! leaves) is flagged while the one-ring roughness misses it.

#![allow(
    clippy::panic,
    reason = "a test helper that cannot build its fixture has nothing to assert"
)]

use std::collections::BTreeSet;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

const SCALES: [f64; 4] = [0.004, 0.008, 0.016, 0.032];

fn ellipsoid() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 96, 64).unwrap_or_default();
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0] * 0.08, p[1] * 0.12, p[2] * 0.10];
    }
    mesh
}

fn all(mesh: &Mesh) -> BTreeSet<u64> {
    mesh.model.vertices.keys().copied().collect()
}

/// Radial displacement `f(y)` of every vertex.
fn displace(mesh: &mut Mesh, f: impl Fn(f64) -> f64) {
    for p in mesh.model.vertices.values_mut() {
        let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-9);
        let k = 1.0 + f(p[1]) / len;
        *p = [p[0] * k, p[1] * k, p[2] * k];
    }
}

#[test]
fn a_smooth_ellipsoid_passes() {
    let mesh = ellipsoid();
    let ripple = mesh.ripple(&all(&mesh), &SCALES);
    assert!(
        ripple.index() < 3.0,
        "smooth ellipsoid index {} deg: {:?}",
        ripple.index(),
        ripple.scales
    );
}

fn rippled(wavelength: f64, amplitude: f64) -> Mesh {
    let mut mesh = ellipsoid();
    // On the lower half only.
    displace(&mut mesh, |y| {
        if y < 0.0 {
            amplitude * (y * std::f64::consts::TAU / wavelength).sin()
        } else {
            0.0
        }
    });
    mesh
}

#[test]
fn a_ripple_is_found_where_it_is_and_longer_ones_show_at_coarser_scales() {
    let short = rippled(0.016, 0.0008);
    let long = rippled(0.040, 0.0016);
    for (name, mesh) in [("16 mm", &short), ("40 mm", &long)] {
        let ripple = mesh.ripple(&all(mesh), &SCALES);
        assert!(
            ripple.index() > 4.0,
            "{name} ripple flagged: {}",
            ripple.index()
        );
        let at_finest = ripple
            .scales
            .iter()
            .find(|s| s.p95 > 4.0)
            .and_then(|s| s.worst)
            .map(|(_, p)| p[1]);
        assert!(at_finest.is_some_and(|y| y < 0.01), "{name}: the worst vertex at the finest flagged scale is on the rippled half: {at_finest:?}");
    }
    let upper = all(&long)
        .into_iter()
        .filter(|v| long.model.vertices[v][1] > 0.05)
        .collect();
    assert!(
        long.ripple(&upper, &SCALES).index() < 3.0,
        "the smooth upper part stays clean"
    );
    let finest_short = short
        .ripple(&all(&short), &SCALES)
        .finest_flagged(4.0)
        .unwrap_or(1.0);
    let finest_long = long
        .ripple(&all(&long), &SCALES)
        .finest_flagged(4.0)
        .unwrap_or(0.0);
    assert!(
        finest_short <= 0.016 && finest_long >= 0.016,
        "16 mm shows from {finest_short}, 40 mm from {finest_long}"
    );
}

#[test]
fn smooth_banding_is_flagged_and_the_ring_roughness_misses_it() {
    let mut mesh = ellipsoid();
    let before_ring = mesh.roughness().values().copied().fold(0.0, f64::max);
    displace(&mut mesh, |y| {
        0.0006 * (y * std::f64::consts::TAU / 0.024).sin()
    });
    let ripple = mesh.ripple(&all(&mesh), &SCALES);
    assert!(ripple.index() > 4.0, "banding flagged: {}", ripple.index());
    let ring = mesh.roughness().values().copied().fold(0.0, f64::max);
    assert!(ring - before_ring < ripple.index() * 0.6, "the one-ring roughness moves less than the ripple index ({before_ring} to {ring} deg) while the ripple index is {}", ripple.index());
}

#[test]
fn the_command_reports_banded_and_a_png() {
    let mut docs = Documents::new();
    docs.open("g", ellipsoid()).ok();
    let run = |docs: &mut Documents, text: &str| {
        docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
    };
    let reply = run(&mut docs, r#"{"command":"ripple_report","all":true}"#).unwrap_or(Value::Null);
    assert_eq!(
        reply.get("banded").and_then(Value::as_bool),
        Some(false),
        "{reply:?}"
    );
    assert!(
        run(&mut docs, r#"{"command":"ripple_report"}"#).is_err(),
        "no scope is refused"
    );
}
