//! `conform_warp` brings a whole form to reference outlines by moving every
//! vertex through a smooth map, not by snapping the silhouette. Fault cases:
//! a sphere warped to an egg keeps each vertex's proportional place across
//! its slice (so the surface stays smooth); locked vertices do not move;
//! a front and a side warp compose and both views end within tolerance; and
//! the run reports each round and stops when it cannot improve.

#![allow(clippy::panic, reason = "a test helper that cannot build its fixture has nothing to assert")]

use std::collections::BTreeSet;

use genos_meshkernel::conform_warp::{Feature, Params, Pin, View};
use genos_meshkernel::contour_deviation::Options;
use genos_meshkernel::shade::Camera;
use genos_meshkernel::{primitives, Mesh};

/// A unit-ish sphere of radius 0.1.
fn sphere() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 48, 32).unwrap_or_default();
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0] * 0.1, p[1] * 0.1, p[2] * 0.1];
    }
    mesh
}

fn options() -> Options {
    Options {
        grid: 768,
        step: 0.002,
        reach: 0.06,
        ignore: Vec::new(),
        spans: Vec::new(),
        landmarks: Vec::new(),
        landmark_reach: 0.02,
        vertex_reach: 0.004,
        scale: 1000.0,
        unit: "mm".into(),
    }
}

/// An egg outline in `[right, up]`: half-width `w` (wider low), half-height 0.13.
fn egg(w: f64, shift: f64) -> Vec<[f64; 2]> {
    (0..360)
        .map(|d| {
            let t = f64::from(d).to_radians();
            let y = 0.13 * t.sin();
            let width = w * (1.0 - 0.25 * y / 0.13);
            [width * t.cos() + shift, y]
        })
        .collect()
}

fn view(yaw: f64, outline: Vec<[f64; 2]>) -> View {
    View { camera: Camera { yaw, pitch: 0.0, center: [0.0; 3], extent: 1.0 }, radius: 0.2, outline, options: options(), vertical: true, features: None }
}

fn params() -> Params {
    Params { rounds: 12, strength: 0.9, tolerance: 0.002, slice: 0.008, smooth: 2.0, locked: BTreeSet::new(), lock_falloff: 0.03, pin_radius: 0.05, regularise: 4, ripple_scope: None, ripple_tolerance: 2.0 }
}

fn all_faces(mesh: &Mesh) -> BTreeSet<u64> {
    mesh.model.faces.keys().copied().collect()
}

#[test]
fn a_sphere_warps_to_an_egg_and_keeps_each_vertex_in_proportion() {
    let mut mesh = sphere();
    let before = mesh.model.vertices.clone();
    let faces = all_faces(&mesh);
    let report = mesh.conform_warp(&[view(0.0, egg(0.08, 0.0))], &[], &faces, &params()).unwrap_or_else(|e| panic!("{e}"));
    let last = report.rounds.last().map_or(report.before.views[0].p95, |r| r.views[0].p95);
    assert!(last < report.before.views[0].p95 * 0.4, "p95 fell from {} to {last}: {report:?}", report.before.views[0].p95);
    // A vertex of the sphere at 45 degrees round the vertical axis and the
    // same height as a vertex on its silhouette: x after / x before is the
    // same for both (one factor per slice), so it keeps its proportional place.
    let mut checked = 0;
    for (id, p) in &before {
        let q = mesh.model.vertices[id];
        if p[0].abs() > 0.02 && p[2].abs() > 0.02 && p[1].abs() < 0.05 {
            let silhouette = before.values().filter(|s| (s[1] - p[1]).abs() < 1e-9).map(|s| s[0].abs()).fold(0.0, f64::max);
            let after = mesh.model.vertices.iter().filter(|(k, _)| (before[*k][1] - p[1]).abs() < 1e-9).map(|(_, s)| s[0].abs()).fold(0.0, f64::max);
            let (rb, ra) = (p[0].abs() / silhouette, q[0].abs() / after);
            assert!((rb - ra).abs() < 0.03, "vertex {id}: proportion {rb} became {ra}");
            checked += 1;
        }
    }
    assert!(checked > 20, "checked {checked} interior-of-slice vertices");
    let depth_moved = before.iter().map(|(id, p)| (p[2] - mesh.model.vertices[id][2]).abs()).fold(0.0, f64::max);
    assert!(depth_moved < 1e-9, "a front view leaves depth alone: {depth_moved}");
}

#[test]
fn the_warp_adds_no_roughness() {
    let mut mesh = sphere();
    let rough_before = mesh.roughness().values().copied().fold(0.0, f64::max);
    let faces = all_faces(&mesh);
    let report = mesh.conform_warp(&[view(0.0, egg(0.08, 0.0))], &[], &faces, &params()).unwrap_or_else(|e| panic!("{e}"));
    let after = report.rounds.last().map_or(0.0, |r| r.roughness[1]);
    assert!(after < rough_before + 3.0, "max ring roughness {rough_before} -> {after} degrees");
}

#[test]
fn locked_vertices_do_not_move_and_the_warp_fades_out_round_them() {
    let mut mesh = sphere();
    let before = mesh.model.vertices.clone();
    let locked: BTreeSet<u64> = before.iter().filter(|(_, p)| p[0] > 0.085 && p[1].abs() < 0.03).map(|(id, _)| *id).collect();
    assert!(!locked.is_empty());
    let faces = all_faces(&mesh);
    let mut p = params();
    p.locked = locked.clone();
    p.lock_falloff = 0.05;
    let report = mesh.conform_warp(&[view(0.0, egg(0.08, 0.0))], &[], &faces, &p).unwrap_or_else(|e| panic!("{e}"));
    assert!(report.rounds.iter().any(|r| r.kept), "at least one round kept: {report:?}");
    for id in &locked {
        assert_eq!(before[id], mesh.model.vertices[id], "locked vertex {id} moved");
    }
    let moved = before.iter().filter(|(id, _)| !locked.contains(id)).map(|(id, p)| (p[0] - mesh.model.vertices[id][0]).abs()).fold(0.0, f64::max);
    assert!(moved > 0.005, "the rest still warped: {moved}");
}

#[test]
fn a_front_and_a_side_warp_compose() {
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let front = view(0.0, egg(0.08, 0.0));
    let side = view(-90.0, egg(0.11, 0.0));
    let report = mesh.conform_warp(&[front, side], &[], &faces, &params()).unwrap_or_else(|e| panic!("{e}"));
    let last = report.rounds.last().unwrap_or(&report.before);
    for (k, v) in last.views.iter().enumerate() {
        assert!(v.p95 < 0.004, "view {k} p95 {} m after {} rounds: {report:?}", v.p95, report.rounds.len());
    }
    let first = &report.before;
    assert!(last.views[0].p95 < first.views[0].p95 && last.views[1].p95 < first.views[1].p95, "both views improved");
}

#[test]
fn a_pin_pulls_its_vertex_to_the_target_and_the_report_says_so() {
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let top = mesh.model.vertices.iter().max_by(|a, b| a.1[1].total_cmp(&b.1[1])).map_or(0, |(id, _)| *id);
    let pin = Pin { vertex: top, view: 0, target: [0.0, 0.13] };
    let mut p = params();
    p.tolerance = 0.001;
    let report = mesh.conform_warp(&[view(0.0, egg(0.1, 0.0))], &[pin], &faces, &p).unwrap_or_else(|e| panic!("{e}"));
    let err = report.rounds.last().and_then(|r| r.pins).map_or(f64::MAX, |p| p[1]);
    assert!(err < 0.008, "pin error {err} m from {:?}", report.before.pins);
    assert!(report.before.pins.is_some_and(|p| p[1] > 0.02));
}

#[test]
fn a_run_that_cannot_improve_stops_and_says_why() {
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let report = mesh.conform_warp(&[view(0.0, egg(0.1, 0.0))], &[], &faces, &Params { tolerance: 1e-9, ..params() }).unwrap_or_else(|e| panic!("{e}"));
    assert!(!report.stopped.is_empty() && report.stopped != "within tolerance", "{}", report.stopped);
    assert!(mesh.conform_warp(&[], &[], &faces, &params()).is_err(), "no views is refused");
}

#[test]
fn a_noisy_outline_never_raises_the_surface_ripple() {
    // An egg outline with a jitter of up to 1.5 mm per point: the slice maps
    // are fitted with a curvature penalty and a round that raised the ripple
    // would be undone, so the surface does not band.
    let jitter = |d: usize| {
        let k = f64::from(u32::try_from(d).unwrap_or(0));
        0.0015 * (k * 12.9898).sin()
    };
    let outline: Vec<[f64; 2]> = egg(0.08, 0.0).iter().enumerate().map(|(d, p)| [p[0] + jitter(d), p[1] + jitter(d + 7)]).collect();
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let report = mesh.conform_warp(&[view(0.0, outline)], &[], &faces, &params()).unwrap_or_else(|e| panic!("{e}"));
    let before = report.before.ripple;
    for (k, round) in report.rounds.iter().enumerate() {
        if round.kept {
            assert!(round.ripple <= before * 1.6 + 2.0, "round {k} ripple {} from {before}", round.ripple);
        }
    }
    let after = mesh.ripple(&all_faces_vertices(&mesh), &genos_meshkernel::conform_warp::GUARD_SCALES).index();
    assert!(after <= before * 1.6 + 2.0, "ripple {before} -> {after} deg");
    assert!(report.rounds.last().is_some_and(|r| r.views[0].p95 < report.before.views[0].p95), "and the outline still improved");
}

fn all_faces_vertices(mesh: &Mesh) -> BTreeSet<u64> {
    mesh.model.vertices.keys().copied().collect()
}

#[test]
fn a_centred_nose_bump_stays_narrow_with_a_detail_width() {
    // A side outline with a 20 mm nose at the front of a sphere. Profile detail
    // must not become a ridge across the whole width.
    let outline: Vec<[f64; 2]> = (0..360)
        .map(|d| {
            let deg = f64::from(d);
            let t = deg.to_radians();
            let nose = 0.02 * (-(((deg + 180.0).rem_euclid(360.0) - 180.0) / 10.0).powi(2)).exp();
            [(0.1 + nose) * t.cos(), (0.1 + nose) * t.sin()]
        })
        .collect();
    let run = |detail: Option<f64>| {
        let mut mesh = sphere();
        let before = mesh.model.vertices.clone();
        let mut side = view(-90.0, outline.clone());
        side.features = detail.map(|w| vec![Feature { name: "nose".into(), rows: [-0.015, 0.03], half_width: Some(w), feather: 0.008 }]);
        let faces = all_faces(&mesh);
        let mut p = params();
        p.smooth = 1.0;
        mesh.conform_warp(&[side], &[], &faces, &p).unwrap_or_else(|e| panic!("{e}"));
        let shift = |wide: bool| {
            before
                .iter()
                .filter(|(_, q)| q[1].abs() < 0.015 && q[2] > 0.0 && if wide { q[0].abs() > 0.07 } else { q[0].abs() < 0.02 })
                .map(|(id, q)| (mesh.model.vertices[id][2] - q[2]).abs())
                .fold(0.0, f64::max)
        };
        (shift(false), shift(true))
    };
    let (centre, wide) = run(Some(0.03));
    assert!(centre > 0.008, "the nose moved at the centre: {centre}");
    assert!(wide < 0.5 * centre, "and not out at the sides: centre {centre}, sides {wide}");
}

#[test]
fn profile_bumps_stay_narrow_with_no_full_width_ridge_and_a_span_without_a_width_is_reported() {
    // A side profile with a nose, a lip and a chin bump on a sphere, and a brow
    // bump whose span has no width. Band-limited base plus windowed residual:
    // the bumps come out narrow, the surface stays calm, the brow is reported.
    let bumps = [(0.0, 0.012), (-30.0, 0.008), (-65.0, 0.012), (35.0, 0.010)];
    let outline: Vec<[f64; 2]> = (0..360)
        .map(|d| {
            let deg = f64::from(d);
            let extra: f64 = bumps.iter().map(|(at, h)| h * (-(((deg - at + 540.0).rem_euclid(360.0) - 180.0) / 8.0).powi(2)).exp()).sum();
            let t = deg.to_radians();
            [(0.1 + extra) * t.cos(), (0.1 + extra) * t.sin()]
        })
        .collect();
    let span = |name: &str, angle: f64, half: Option<f64>| {
        let u = 0.1 * angle.to_radians().sin();
        Feature { name: name.into(), rows: [u - 0.012, u + 0.012], half_width: half, feather: 0.008 }
    };
    let mut side = view(-90.0, outline);
    side.features = Some(vec![span("nose", 0.0, Some(0.018)), span("lip", -30.0, Some(0.022)), span("chin", -65.0, Some(0.02)), span("brow", 35.0, None)]);
    let mut mesh = sphere();
    let before = mesh.model.vertices.clone();
    let faces = all_faces(&mesh);
    let report = mesh.conform_warp(&[side], &[], &faces, &Params { ripple_tolerance: 0.75, smooth: 1.0, ..params() }).unwrap_or_else(|e| panic!("{e}"));
    assert!(report.notes.iter().any(|n| n.contains("brow")), "the brow span with no width is reported: {:?}", report.notes);
    assert!(report.unapplied > 0.003, "and the correction left unapplied is reported: {}", report.unapplied);
    let shift = |row: f64, wide: bool| {
        before
            .iter()
            .filter(|(_, q)| (q[1] - row).abs() < 0.01 && q[2] > 0.0 && if wide { q[0].abs() > 0.06 } else { q[0].abs() < 0.015 })
            .map(|(id, q)| (mesh.model.vertices[id][2] - q[2]).abs())
            .fold(0.0, f64::max)
    };
    for (name, angle) in [("nose", 0.0_f64), ("chin", -65.0)] {
        let row = 0.1 * angle.to_radians().sin();
        let (centre, sides) = (shift(row, false), shift(row, true));
        assert!(centre > 0.005, "{name} moved at the centre: {centre}");
        assert!(sides < 0.5 * centre, "{name} is narrow: centre {centre}, sides {sides}");
    }
    let after = mesh.ripple(&all_faces_vertices(&mesh), &genos_meshkernel::conform_warp::GUARD_SCALES).index();
    assert!(after <= report.before.ripple + 3.0, "ripple stays near baseline: {} to {after}", report.before.ripple);
}
