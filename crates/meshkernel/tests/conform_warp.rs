//! `conform_warp` brings a whole form to reference outlines by moving every
//! vertex through a smooth map, not by snapping the silhouette. Fault cases:
//! a sphere warped to an egg keeps each vertex's proportional place across
//! its slice (so the surface stays smooth); locked vertices do not move;
//! a front and a side warp compose and both views end within tolerance; and
//! the run reports each round and stops when it cannot improve.

#![allow(
    clippy::panic,
    reason = "a test helper that cannot build its fixture has nothing to assert"
)]

use std::collections::BTreeSet;

use genos_meshkernel::conform_warp::{Params, Pin, View};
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
    View {
        camera: Camera {
            yaw,
            pitch: 0.0,
            center: [0.0; 3],
            extent: 1.0,
        },
        radius: 0.2,
        outline,
        options: options(),
    }
}

const PULL: f64 = 0.05;
const BASE: f64 = 0.03;

fn params() -> Params {
    Params {
        rounds: 12,
        strength: 0.9,
        tolerance: 0.002,
        locked: BTreeSet::new(),
        ripple_scope: None,
        ripple_tolerance: 2.0,
        base_window: BASE,
        detail_reach: 0.02,
        pull: PULL,
        detail_pull: 1.0,
        only_spans: None,
    }
}

fn all_faces(mesh: &Mesh) -> BTreeSet<u64> {
    mesh.model.faces.keys().copied().collect()
}

#[test]
fn a_sphere_warps_to_an_egg_and_keeps_each_vertex_in_proportion() {
    let mut mesh = sphere();
    let before = mesh.model.vertices.clone();
    let faces = all_faces(&mesh);
    let report = mesh
        .conform_warp(&[view(0.0, egg(0.08, 0.0))], &[], &faces, &params())
        .unwrap_or_else(|e| panic!("{e}"));
    let last = report
        .rounds
        .last()
        .map_or(report.before.views[0].p95, |r| r.views[0].p95);
    assert!(
        last < report.before.views[0].p95 * 0.4,
        "p95 fell from {} to {last}: {report:?}",
        report.before.views[0].p95
    );
    // A vertex of the sphere at 45 degrees round the vertical axis and the
    // same height as a vertex on its silhouette: x after / x before is the
    // same for both (one factor per slice), so it keeps its proportional place.
    let mut checked = 0;
    for (id, p) in &before {
        let q = mesh.model.vertices[id];
        if p[0].abs() > 0.02 && p[2].abs() > 0.02 && p[1].abs() < 0.05 {
            let silhouette = before
                .values()
                .filter(|s| (s[1] - p[1]).abs() < 1e-9)
                .map(|s| s[0].abs())
                .fold(0.0, f64::max);
            let after = mesh
                .model
                .vertices
                .iter()
                .filter(|(k, _)| (before[*k][1] - p[1]).abs() < 1e-9)
                .map(|(_, s)| s[0].abs())
                .fold(0.0, f64::max);
            let (rb, ra) = (p[0].abs() / silhouette, q[0].abs() / after);
            assert!(
                (rb - ra).abs() < 0.03,
                "vertex {id}: proportion {rb} became {ra}"
            );
            checked += 1;
        }
    }
    assert!(checked > 20, "checked {checked} interior-of-slice vertices");
    let depth_moved = before
        .iter()
        .map(|(id, p)| (p[2] - mesh.model.vertices[id][2]).abs())
        .fold(0.0, f64::max);
    assert!(
        depth_moved < 1e-9,
        "a front view leaves depth alone: {depth_moved}"
    );
    // The baseline is the egg itself: the sphere put through the outline's
    // exact per-row map has more curvature than the sphere, and the warp may
    // add no more than a degree of ripple to that.
    let mut ideal = sphere();
    for p in ideal.model.vertices.values_mut() {
        let y = p[1] * 1.3;
        *p = [p[0] * 0.8 * (1.0 - 0.25 * y / 0.13), y, p[2]];
    }
    let scales = genos_meshkernel::conform_warp::GUARD_SCALES;
    let baseline = ideal.ripple(&all_faces_vertices(&ideal), &scales).index();
    let ripple = mesh.ripple(&all_faces_vertices(&mesh), &scales).index();
    assert!(
        ripple <= baseline + 1.0,
        "ripple at 8 and 16 mm within a degree of the egg's own {baseline}: {ripple}"
    );
}

#[test]
fn the_warp_adds_no_roughness() {
    let mut mesh = sphere();
    let rough_before = mesh.roughness().values().copied().fold(0.0, f64::max);
    let faces = all_faces(&mesh);
    let report = mesh
        .conform_warp(&[view(0.0, egg(0.08, 0.0))], &[], &faces, &params())
        .unwrap_or_else(|e| panic!("{e}"));
    let after = report.rounds.last().map_or(0.0, |r| r.roughness[1]);
    assert!(
        after < rough_before + 3.0,
        "max ring roughness {rough_before} -> {after} degrees"
    );
}

#[test]
fn locked_vertices_do_not_move_and_the_warp_fades_out_round_them() {
    let mut mesh = sphere();
    let before = mesh.model.vertices.clone();
    let locked: BTreeSet<u64> = before
        .iter()
        .filter(|(_, p)| p[0] > 0.085 && p[1].abs() < 0.03)
        .map(|(id, _)| *id)
        .collect();
    assert!(!locked.is_empty());
    let faces = all_faces(&mesh);
    let mut p = params();
    p.locked = locked.clone();
    let report = mesh
        .conform_warp(&[view(0.0, egg(0.08, 0.0))], &[], &faces, &p)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        report.rounds.iter().any(|r| r.kept),
        "at least one round kept: {report:?}"
    );
    for id in &locked {
        assert_eq!(
            before[id], mesh.model.vertices[id],
            "locked vertex {id} moved"
        );
    }
    let moved = before
        .iter()
        .filter(|(id, _)| !locked.contains(id))
        .map(|(id, p)| (p[0] - mesh.model.vertices[id][0]).abs())
        .fold(0.0, f64::max);
    assert!(moved > 0.005, "the rest still warped: {moved}");
}

#[test]
fn a_front_and_a_side_warp_compose() {
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let front = view(0.0, egg(0.08, 0.0));
    let side = view(-90.0, egg(0.11, 0.0));
    let report = mesh
        .conform_warp(&[front, side], &[], &faces, &params())
        .unwrap_or_else(|e| panic!("{e}"));
    let last = report.rounds.last().unwrap_or(&report.before);
    for (k, v) in last.views.iter().enumerate() {
        assert!(
            v.p95 < 0.004,
            "view {k} p95 {} m after {} rounds: {report:?}",
            v.p95,
            report.rounds.len()
        );
    }
    let first = &report.before;
    assert!(
        last.views[0].p95 < first.views[0].p95 && last.views[1].p95 < first.views[1].p95,
        "both views improved"
    );
}

#[test]
fn a_pin_pulls_its_vertex_to_the_target_and_the_report_says_so() {
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let top = mesh
        .model
        .vertices
        .iter()
        .max_by(|a, b| a.1[1].total_cmp(&b.1[1]))
        .map_or(0, |(id, _)| *id);
    let pin = Pin {
        vertex: top,
        view: 0,
        target: [0.0, 0.13],
    };
    let mut p = params();
    p.tolerance = 0.001;
    let report = mesh
        .conform_warp(&[view(0.0, egg(0.1, 0.0))], &[pin], &faces, &p)
        .unwrap_or_else(|e| panic!("{e}"));
    let err = report
        .rounds
        .last()
        .and_then(|r| r.pins)
        .map_or(f64::MAX, |p| p[1]);
    assert!(
        err < 0.008,
        "pin error {err} m from {:?}",
        report.before.pins
    );
    assert!(report.before.pins.is_some_and(|p| p[1] > 0.02));
}

#[test]
fn a_run_that_cannot_improve_stops_and_says_why() {
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let report = mesh
        .conform_warp(
            &[view(0.0, egg(0.1, 0.0))],
            &[],
            &faces,
            &Params {
                tolerance: 1e-9,
                ..params()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !report.stopped.is_empty() && report.stopped != "within tolerance",
        "{}",
        report.stopped
    );
    assert!(
        mesh.conform_warp(&[], &[], &faces, &params()).is_err(),
        "no views is refused"
    );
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
    let outline: Vec<[f64; 2]> = egg(0.08, 0.0)
        .iter()
        .enumerate()
        .map(|(d, p)| [p[0] + jitter(d), p[1] + jitter(d + 7)])
        .collect();
    let mut mesh = sphere();
    let faces = all_faces(&mesh);
    let report = mesh
        .conform_warp(&[view(0.0, outline)], &[], &faces, &params())
        .unwrap_or_else(|e| panic!("{e}"));
    let before = report.before.ripple;
    for (k, round) in report.rounds.iter().enumerate() {
        if round.kept {
            assert!(
                round.ripple <= before * 1.6 + 2.0,
                "round {k} ripple {} from {before}",
                round.ripple
            );
        }
    }
    let after = mesh
        .ripple(
            &all_faces_vertices(&mesh),
            &genos_meshkernel::conform_warp::GUARD_SCALES,
        )
        .index();
    assert!(
        after <= before * 1.6 + 2.0,
        "ripple {before} -> {after} deg"
    );
    assert!(
        report
            .rounds
            .last()
            .is_some_and(|r| r.views[0].p95 < report.before.views[0].p95),
        "and the outline still improved"
    );
}

fn all_faces_vertices(mesh: &Mesh) -> BTreeSet<u64> {
    mesh.model.vertices.keys().copied().collect()
}

#[test]
fn profile_bumps_stay_local_with_no_full_width_ridge() {
    // A side profile with a nose, a lip and a chin bump on a sphere (the W4
    // case). The detail pass has a short reach, so each bump moves the
    // midline and not the cheeks, and the cheeks stay as calm as before.
    let bumps = [(0.0, 0.012), (-30.0, 0.008), (-65.0, 0.012)];
    let outline: Vec<[f64; 2]> = (0..360)
        .map(|d| {
            let deg = f64::from(d);
            let extra: f64 = bumps
                .iter()
                .map(|(at, h)| {
                    h * (-(((deg - at + 540.0).rem_euclid(360.0) - 180.0) / 8.0).powi(2)).exp()
                })
                .sum();
            let t = deg.to_radians();
            [(0.1 + extra) * t.cos(), (0.1 + extra) * t.sin()]
        })
        .collect();
    let mut mesh = sphere();
    let before = mesh.model.vertices.clone();
    let cheeks: BTreeSet<u64> = before
        .iter()
        .filter(|(_, q)| q[0].abs() > 0.05 && q[2] > 0.0 && q[1].abs() < 0.08)
        .map(|(id, _)| *id)
        .collect();
    let scales = genos_meshkernel::conform_warp::GUARD_SCALES;
    let calm = mesh.ripple(&cheeks, &scales).index();
    let faces = all_faces(&mesh);
    let report = mesh
        .conform_warp(&[view(-90.0, outline)], &[], &faces, &params())
        .unwrap_or_else(|e| panic!("{e}"));
    let last = report
        .rounds
        .iter()
        .rev()
        .find(|r| r.kept)
        .map_or(report.before.views[0].p95, |r| r.views[0].p95);
    assert!(
        last < 0.5 * report.before.views[0].p95,
        "the profile fitted: {} to {last}",
        report.before.views[0].p95
    );
    let shift = |row: f64, wide: bool| {
        before
            .iter()
            .filter(|(_, q)| {
                (q[1] - row).abs() < 0.01
                    && q[2] > 0.0
                    && if wide {
                        q[0].abs() > 0.06
                    } else {
                        q[0].abs() < 0.015
                    }
            })
            .map(|(id, q)| (mesh.model.vertices[id][2] - q[2]).abs())
            .fold(0.0, f64::max)
    };
    for (name, angle) in [("nose", 0.0_f64), ("lip", -30.0), ("chin", -65.0)] {
        let row = 0.1 * angle.to_radians().sin();
        let (centre, sides) = (shift(row, false), shift(row, true));
        assert!(centre > 0.004, "{name} moved at the centre: {centre}");
        assert!(
            sides < 0.5 * centre,
            "{name} stays local: centre {centre}, sides {sides}"
        );
    }
    let after = mesh.ripple(&cheeks, &scales).index();
    assert!(
        after <= calm + 1.0,
        "no ridge across the cheeks: ripple {calm} to {after} degrees"
    );
}

#[test]
fn the_ripple_guard_ignores_intended_form_and_catches_bands() {
    // Reshaping a sphere into an egg with a nose raises the raw ripple (the
    // egg is more curved), but all of it is explained by the smooth
    // displacement, so the guard's excess stays small. Horizontal bands 16 mm
    // apart are not explained by it, and score.
    let fine = || {
        let mut mesh = primitives::uv_sphere(1.0, 128, 96).unwrap_or_default();
        for p in mesh.model.vertices.values_mut() {
            *p = [p[0] * 0.1, p[1] * 0.1, p[2] * 0.1];
        }
        mesh
    };
    let start = fine();
    let before = start.model.vertices.clone();
    let all = all_faces_vertices(&start);
    let scales = genos_meshkernel::conform_warp::GUARD_SCALES;
    let raw0 = start.ripple(&all, &scales).index();
    let mut form = fine();
    for p in form.model.vertices.values_mut() {
        let y = p[1] * 1.3;
        let nose = 0.012
            * (-((p[0] / 0.015).powi(2) + (p[1] / 0.02).powi(2))).exp()
            * f64::from(u8::from(p[2] > 0.0));
        *p = [p[0] * 0.8 * (1.0 - 0.25 * y / 0.13), y, p[2] + nose];
    }
    let raw_form = form.ripple(&all, &scales).index();
    let form_excess =
        form.unintended_ripple(&before, &all, genos_meshkernel::conform_warp::GUARD_SMOOTH);
    assert!(
        raw_form > raw0 + 0.75,
        "the reshape does raise the raw ripple: {raw0} to {raw_form}"
    );
    assert!(
        form_excess < 0.75,
        "but it is intended form: excess {form_excess}"
    );
    let mut banded = fine();
    for p in banded.model.vertices.values_mut() {
        let k = 1.0 + 0.02 * (p[1] * std::f64::consts::TAU / 0.016).sin();
        *p = [p[0] * k, p[1], p[2] * k];
    }
    let band_excess =
        banded.unintended_ripple(&before, &all, genos_meshkernel::conform_warp::GUARD_SMOOTH);
    assert!(
        band_excess > 2.0,
        "bands are not intended: excess {band_excess}"
    );
}

#[test]
fn a_span_target_closes_that_span_and_holds_the_rest() {
    // The same profile with a nose and a chin bump, landmarks naming both;
    // only the chin is targeted, so the chin's midline moves and the nose's
    // does not.
    let bumps = [(0.0, 0.012), (-65.0, 0.012)];
    let outline: Vec<[f64; 2]> = (0..360)
        .map(|d| {
            let deg = f64::from(d);
            let extra: f64 = bumps
                .iter()
                .map(|(at, h)| {
                    h * (-(((deg - at + 540.0).rem_euclid(360.0) - 180.0) / 8.0).powi(2)).exp()
                })
                .sum();
            let t = deg.to_radians();
            [(0.1 + extra) * t.cos(), (0.1 + extra) * t.sin()]
        })
        .collect();
    let mut v = view(-90.0, outline.clone());
    v.options.landmarks = vec![("nose".into(), outline[0]), ("chin".into(), outline[295])];
    v.options.landmark_reach = 0.03;
    let mut mesh = sphere();
    let before = mesh.model.vertices.clone();
    let faces = all_faces(&mesh);
    let mut p = params();
    p.only_spans = Some(BTreeSet::from(["chin".to_owned()]));
    let report = mesh
        .conform_warp(&[v], &[], &faces, &p)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(report.rounds.iter().any(|r| r.kept), "{report:?}");
    let shift = |row: f64| {
        before
            .iter()
            .filter(|(_, q)| (q[1] - row).abs() < 0.01 && q[2] > 0.0 && q[0].abs() < 0.015)
            .map(|(id, q)| (mesh.model.vertices[id][2] - q[2]).abs())
            .fold(0.0, f64::max)
    };
    let (chin, nose) = (shift(0.1 * (-65.0_f64).to_radians().sin()), shift(0.0));
    assert!(chin > 0.004, "the chin span closed: {chin}");
    assert!(
        nose < 0.25 * chin,
        "the nose span held: nose {nose}, chin {chin}"
    );
}
