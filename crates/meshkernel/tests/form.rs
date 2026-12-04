//! Gross-form fidelity (`outline_fit`): overlap and width, height and
//! thickness ratios against a traced outline, on a face-like patch and a
//! hard-surface plate. Trusted only if widening, narrowing, thinning and
//! thickening each drop the overlap and move the matching ratio, while the
//! untouched feature scores near a perfect fit. Detail checklist ticks
//! count only when the region's form criterion passes.

mod common;

use std::collections::BTreeMap;

use genos_meshkernel::grade::corpus::Entry;
use genos_meshkernel::grade::harness::{markdown, validate};
use genos_meshkernel::grade::mutate::{
    apply_op, curves_markdown, dose_response, mutant, Mutation, Op,
};
use genos_meshkernel::grade::{grade, pack, Check, Region};
use genos_meshkernel::outline_fit::faces_within;
use genos_meshkernel::primitives;
use genos_meshkernel::shade::Camera;
use genos_meshkernel::Mesh;

const FORM: &str = "form_off";

fn ok<T: Default + std::fmt::Debug>(result: Result<T, impl std::fmt::Debug>) -> T {
    assert!(result.is_ok(), "{result:?}");
    result.unwrap_or_default()
}

fn take_ok<T: std::fmt::Debug>(result: Result<T, impl std::fmt::Debug>, fallback: T) -> T {
    assert!(result.is_ok(), "{result:?}");
    result.unwrap_or(fallback)
}

fn some<T: Default>(value: Option<T>, why: &str) -> T {
    assert!(value.is_some(), "{why}");
    value.unwrap_or_default()
}

fn fit_of(
    result: Result<genos_meshkernel::outline_fit::Fit, String>,
) -> genos_meshkernel::outline_fit::Fit {
    assert!(result.is_ok(), "{result:?}");
    result.unwrap_or(genos_meshkernel::outline_fit::Fit {
        iou: 0.0,
        width_ratio: 0.0,
        height_ratio: 0.0,
        area_ratio: 0.0,
        thickness_ratio: 0.0,
        offset: [0.0, 0.0],
        mesh_box: [0.0; 4],
        reference_box: [0.0; 4],
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test writes its report where the caller asks"
)]
fn write_report(name: &str, md: &str) {
    eprintln!("{name}\n{md}");
    if let Ok(dir) = std::env::var("GENOS_EVAL_OUT") {
        let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{name}.md")), md);
    }
}

fn check(text: &str) -> Check {
    let parsed = genos_json::parse(text).and_then(|v| Check::from_value(&v));
    assert!(parsed.is_ok(), "{parsed:?}");
    parsed.unwrap_or_else(|_| Check {
        name: String::new(),
        evaluator: String::new(),
        params: genos_json::Value::Null,
        region: String::new(),
        detects: Vec::new(),
        trust: String::new(),
    })
}

fn form_check(name: &str, region: &str) -> Check {
    check(&format!(
        r#"{{"name":"{name}","evaluator":"outline_fit","region":"{region}",
            "params":{{"min_iou":0.8,"max_ratio_off":0.1,"faces":"region"}},
            "detects":["{FORM}"]}}"#
    ))
}

fn box_outline(b: [f64; 4]) -> Vec<[f64; 2]> {
    vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

fn camera(yaw: f64, pitch: f64, center: [f64; 3], extent: f64) -> Camera {
    Camera {
        yaw,
        pitch,
        center,
        extent,
    }
}

fn add_feature(mesh: &mut Mesh, name: &str, faces: &[u64]) {
    assert!(mesh.add_part(name, None, &[], faces).is_ok(), "part {name}");
}

/// A front-facing band on a sphere (a mouth-like patch) and the rectangle
/// traced from its own silhouette.
fn mouth_entry() -> Entry {
    let mut mesh = primitives::uv_sphere(0.5, 64, 48).unwrap_or_default();
    let faces: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, corners)| {
            corners.iter().all(|v| {
                mesh.model.vertices.get(v).is_some_and(|p| {
                    p[0] >= -0.2 && p[0] <= 0.2 && p[1] >= -0.1 && p[1] <= 0.1 && p[2] >= 0.3
                })
            })
        })
        .map(|(f, _)| *f)
        .collect();
    assert!(faces.len() > 8, "mouth patch too small: {}", faces.len());
    add_feature(&mut mesh, "mouth", &faces);
    let cam = camera(0.0, 0.0, [0.0, 0.0, 0.0], 0.4);
    let ids = mesh.parts["mouth"].vertices.clone();
    let feature = faces_within(&mesh, &ids);
    let probe = fit_of(mesh.outline_fit(
        &cam,
        0.4,
        &[[-0.4, -0.4], [0.4, -0.4], [0.4, 0.4], [-0.4, 0.4]],
        &feature,
        256,
    ));
    let outline = box_outline(probe.mesh_box);
    Entry::synthetic("mouth-patch", "head", "front-facing mouth-like patch", mesh).region(
        "mouth",
        Region {
            parts: vec!["mouth".into()],
            yaw: 0.0,
            pitch: 0.0,
            outline,
            view_center: Some([0.0, 0.0, 0.0]),
            view_radius: Some(0.4),
            ..Region::default()
        },
    )
}

/// A dense plate in the XY plane facing +Z, and the rectangle traced from it.
fn plate_entry() -> Entry {
    let mut mesh = primitives::grid(1.0, 0.6, 80, 48).unwrap_or_default();
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0], -p[2], 0.0];
    }
    let faces: Vec<u64> = mesh.model.faces.keys().copied().collect();
    add_feature(&mut mesh, "panel", &faces);
    let cam = camera(0.0, 0.0, [0.0, 0.0, 0.0], 0.8);
    let ids = mesh.parts["panel"].vertices.clone();
    let feature = faces_within(&mesh, &ids);
    let probe = fit_of(mesh.outline_fit(
        &cam,
        0.8,
        &[[-0.8, -0.8], [0.8, -0.8], [0.8, 0.8], [-0.8, 0.8]],
        &feature,
        256,
    ));
    let outline = box_outline(probe.mesh_box);
    Entry::synthetic(
        "plate",
        "hard_surface",
        "front-facing hard-surface plate",
        mesh,
    )
    .region(
        "panel",
        Region {
            parts: vec!["panel".into()],
            yaw: 0.0,
            pitch: 0.0,
            outline,
            view_center: Some([0.0, 0.0, 0.0]),
            view_radius: Some(0.8),
            ..Region::default()
        },
    )
}

fn scale_op(axis: [f64; 3], sign: f64) -> Op {
    Op::Scale { axis, sign }
}

fn plan(_base: &Entry, region: &str) -> Vec<(Mutation, Vec<f64>)> {
    let doses = vec![0.1, 0.2, 0.35, 0.4];
    [
        ("widen", [1.0, 0.0, 0.0], 1.0),
        ("narrow", [1.0, 0.0, 0.0], -1.0),
        ("thicken", [0.0, 1.0, 0.0], 1.0),
        ("thin", [0.0, 1.0, 0.0], -1.0),
    ]
    .into_iter()
    .map(|(name, axis, sign)| {
        (
            Mutation::new(name, scale_op(axis, sign), region, region, FORM),
            doses.clone(),
        )
    })
    .collect()
}

fn reading(check: &Check, entry: &Entry, region: &str, key: &str) -> f64 {
    let r = some(entry.regions.get(region).cloned(), "region");
    let verdict = check
        .against(&entry.reference)
        .run(&entry.mesh, &r, &entry.regions);
    assert!(verdict.is_ok(), "{verdict:?}");
    some(ok(verdict).reading(key), key)
}

#[test]
fn the_untouched_features_fit() {
    for (entry, region, name) in [
        (mouth_entry(), "mouth", "mouth_form"),
        (plate_entry(), "panel", "panel_form"),
    ] {
        let check = form_check(name, region);
        let iou = reading(&check, &entry, region, "iou");
        let width = reading(&check, &entry, region, "width_ratio");
        let height = reading(&check, &entry, region, "height_ratio");
        let thick = reading(&check, &entry, region, "thickness_ratio");
        assert!(iou > 0.9, "{name} iou {iou}");
        assert!((width - 1.0).abs() < 0.05, "{name} width {width}");
        assert!((height - 1.0).abs() < 0.05, "{name} height {height}");
        assert!((thick - 1.0).abs() < 0.05, "{name} thickness {thick}");
    }
}

#[test]
fn widening_narrowing_thinning_and_thickening_are_each_seen() {
    let check_m = form_check("mouth_form", "mouth");
    let check_p = form_check("panel_form", "panel");
    let mut curves = Vec::new();
    let mut entries = Vec::new();
    let mouth = mouth_entry();
    let plate = plate_entry();
    for (base, region, check) in [(&mouth, "mouth", &check_m), (&plate, "panel", &check_p)] {
        for (mutation, doses) in plan(base, region) {
            // Spot-check the strongest dose: IoU drops and the matching ratio moves.
            let severe = take_ok(mutant(base, &mutation, 0.4), base.clone());
            let iou = reading(check, &severe, region, "iou");
            assert!(iou < 0.8, "{} {} iou {iou}", base.id, mutation.name);
            let key = if mutation.name == "widen" || mutation.name == "narrow" {
                "width_ratio"
            } else {
                "height_ratio"
            };
            let ratio = reading(check, &severe, region, key);
            let expect = if mutation.name == "narrow" || mutation.name == "thin" {
                0.6
            } else {
                1.4
            };
            assert!(
                (ratio - expect).abs() < 0.08,
                "{} {} {key} {ratio} want {expect}",
                base.id,
                mutation.name
            );
            curves.extend(dose_response(
                base,
                &mutation,
                &doses,
                std::slice::from_ref(check),
            ));
            for d in doses.into_iter().filter(|d| *d >= 0.2) {
                entries.push(take_ok(mutant(base, &mutation, d), base.clone()));
            }
        }
        entries.push(base.clone().label(region, &[], &[FORM]));
    }
    write_report("form-dose", &curves_markdown(&curves));
    let tables = validate(&entries, &[check_m, check_p]);
    let md = markdown(&tables);
    write_report("form-synthetic", &md);
    assert!(
        tables
            .iter()
            .any(|t| t.check == "mouth_form" && t.trusted()),
        "{md}"
    );
    assert!(
        tables
            .iter()
            .any(|t| t.check == "panel_form" && t.trusted()),
        "{md}"
    );
    assert!(
        curves
            .iter()
            .all(genos_meshkernel::grade::mutate::Curve::right),
        "{}",
        curves_markdown(&curves)
    );
}

#[test]
fn a_lasso_takes_only_the_visible_faces_inside_the_outline() {
    let mesh = primitives::uv_sphere(0.5, 48, 32).unwrap_or_default();
    let cam = camera(0.0, 0.0, [0.0, 0.0, 0.0], 0.5);
    let outline = [[-0.2, -0.1], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.1]];
    let picked = mesh.lasso_faces(&cam, &outline);
    assert!(picked.len() > 10, "lasso too small: {}", picked.len());
    for face in &picked {
        let corners = &mesh.model.faces[face];
        let pts: Vec<_> = corners
            .iter()
            .filter_map(|v| mesh.model.vertices.get(v).copied())
            .collect();
        let n = f64::from(u32::try_from(pts.len().max(1)).unwrap_or(1));
        let c = pts.iter().fold([0.0; 3], |a, p| {
            [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]
        });
        assert!(c[2] > 0.3, "a face facing away or behind was taken: {c:?}");
        assert!(
            c[0] > -0.23 && c[0] < 0.23 && c[1] > -0.13 && c[1] < 0.13,
            "a face outside the outline was taken: {c:?}"
        );
    }
    let fit = fit_of(mesh.outline_fit(&cam, 0.4, &outline, &picked, 256));
    assert!(fit.iou > 0.8, "lassoed feature {fit:?}");
    let wide = [[-0.4, -0.1], [0.4, -0.1], [0.4, 0.1], [-0.4, 0.1]];
    let half = fit_of(mesh.outline_fit(&cam, 0.45, &wide, &picked, 256));
    assert!(
        (half.width_ratio - 0.5).abs() < 0.08,
        "a feature half the reference's width: {half:?}"
    );
}

#[test]
fn detail_ticks_count_only_when_gross_form_passes() {
    let mut mesh = common::panel(true, true, true);
    // The panel lies in XZ facing +Y; stand it up so a front camera sees it.
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0], -p[2], p[1]];
    }
    let face_verts: Vec<u64> = mesh
        .model
        .vertices
        .keys()
        .copied()
        .filter(|v| {
            !mesh
                .part_vertices("bracket", true)
                .is_ok_and(|s| s.contains(v))
        })
        .collect();
    let _ = mesh.add_part("face", None, &face_verts, &[]);
    let cam = camera(0.0, 0.0, [0.0, 0.0, 0.0], 0.8);
    let ids = mesh.parts["face"].vertices.clone();
    let feature = faces_within(&mesh, &ids);
    let probe = fit_of(mesh.outline_fit(
        &cam,
        0.8,
        &[[-0.8, -0.8], [0.8, -0.8], [0.8, 0.8], [-0.8, 0.8]],
        &feature,
        256,
    ));
    let region = Region {
        parts: vec!["face".into()],
        yaw: 0.0,
        pitch: 0.0,
        outline: box_outline(probe.mesh_box),
        view_center: Some([0.0, 0.0, 0.0]),
        view_radius: Some(0.8),
        ..Region::default()
    };
    let form = form_check("panel_form", "face");
    let details = check(
        r#"{"name":"panel_face_details","evaluator":"details","region":"face",
            "params":{"items":[
                {"name":"seams","cue":"groove","min":2,"max":2,"min_length":0.4},
                {"name":"rivets","cue":"bump","min":6,"max":6}]},
            "detects":["panel_details_missing"]}"#,
    );
    let regions = BTreeMap::from([("face".into(), region.clone())]);
    let good_checks = [form.clone(), details.clone()];
    let good = grade(&mesh, &good_checks, &regions);
    let details_ok = good
        .iter()
        .find(|(c, _)| c.name == "panel_face_details")
        .and_then(|(_, r)| r.as_ref().ok());
    assert!(
        details_ok.is_some_and(|v| !v.flagged),
        "details should pass on the intact panel: {good:?}"
    );
    let form_ok = good
        .iter()
        .find(|(c, _)| c.name == "panel_form")
        .and_then(|(_, r)| r.as_ref().ok());
    assert!(
        form_ok.is_some_and(|v| !v.flagged),
        "form should pass on the intact panel: {good:?}"
    );

    assert!(apply_op(&mut mesh, &region, &scale_op([1.0, 0.0, 0.0], 1.0), 0.4).is_ok());
    let bad_checks = [form, details];
    let bad = grade(&mesh, &bad_checks, &regions);
    let form_bad = bad
        .iter()
        .find(|(c, _)| c.name == "panel_form")
        .and_then(|(_, r)| r.as_ref().ok());
    assert!(
        form_bad.is_some_and(|v| v.flagged),
        "form should flag a 1.4× widened panel: {bad:?}"
    );
    let blocked = some(
        bad.iter()
            .find(|(c, _)| c.name == "panel_face_details")
            .and_then(|(_, r)| r.as_ref().ok())
            .cloned(),
        "details verdict",
    );
    assert!(blocked.flagged, "details must not tick: {blocked:?}");
    assert!(
        blocked.reading("form_blocked") == Some(1.0),
        "form_blocked reading: {blocked:?}"
    );
    assert!(
        blocked.note.contains("gross form failed"),
        "note: {blocked:?}"
    );
}

#[test]
fn a_form_check_is_unmet_without_an_outline() {
    let entry = Entry::synthetic(
        "bare",
        "head",
        "no outline",
        primitives::uv_sphere(0.5, 16, 12).unwrap_or_default(),
    );
    let check = form_check("mouth_form", "whole");
    let result = check.run(&entry.mesh, &Region::whole(), &entry.regions);
    assert!(result.is_err(), "{result:?}");
    let err = result.err().map_or_default(|e| format!("{e}"));
    assert!(err.contains("outline"), "{err}");
}

#[test]
fn shipped_packs_include_the_opt_in_form_checks() {
    let head = take_ok(
        pack("head"),
        genos_meshkernel::grade::Pack {
            name: String::new(),
            about: String::new(),
            checks: Vec::new(),
        },
    );
    assert!(
        head.checks
            .iter()
            .any(|c| c.name == "mouth_form" && c.evaluator == "outline_fit"),
        "head pack missing mouth_form"
    );
    let surface = take_ok(
        pack("surface"),
        genos_meshkernel::grade::Pack {
            name: String::new(),
            about: String::new(),
            checks: Vec::new(),
        },
    );
    assert!(
        surface
            .checks
            .iter()
            .any(|c| c.name == "panel_form" && c.evaluator == "outline_fit"),
        "surface pack missing panel_form"
    );
}
