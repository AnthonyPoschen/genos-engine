//! The paint mask: painted, selected, inverted, blurred, saved, and obeyed
//! by every brush and by `select_smooth`.

use genos_json::{parse, Value};
use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::document::Documents;
use genos_meshkernel::multires::Stroke;
use genos_meshkernel::tip::Tip;
use genos_meshkernel::{primitives, Mesh, SmoothMode};

fn sphere() -> Mesh {
    primitives::uv_sphere(1.0, 32, 24).unwrap_or_default()
}

fn moved(before: &Mesh, after: &Mesh, keep: impl Fn([f64; 3]) -> bool) -> f64 {
    before
        .model
        .vertices
        .iter()
        .filter(|(_, p)| keep(**p))
        .map(|(id, p)| {
            let q = after.model.vertices[id];
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
        })
        .fold(0.0, f64::max)
}

#[test]
fn a_masked_half_is_left_alone_by_brushes_and_smoothing() {
    let mut mesh = sphere();
    mesh.selection.vertices = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0] > 0.0)
        .map(|(id, _)| *id)
        .collect();
    assert!(mesh.mask_selection(1.0).is_ok());
    mesh.selection.vertices.clear();
    let before = mesh.clone();
    for kind in [Brush::Inflate, Brush::Grab, Brush::Smooth, Brush::Taubin] {
        let _ = mesh.brush(kind, [0.0, 0.0, 1.0], 0.6, 0.05, [0.0, 0.1, 0.0]);
    }
    assert!(moved(&before, &mesh, |p| p[0] > 0.0) < 1e-12);
    assert!(moved(&before, &mesh, |p| p[0] < -0.05) > 0.01);
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    let held = mesh.clone();
    let _ = mesh.smooth_selection_as(0.5, 3, SmoothMode::Laplacian);
    assert!(moved(&held, &mesh, |p| p[0] > 0.0) < 1e-12);
    assert!(moved(&held, &mesh, |p| p[0] < -0.05) > 1e-4);
}

#[test]
fn a_soft_painted_and_blurred_mask_feathers_an_edit() {
    let mut mesh = sphere();
    let _ = mesh.mask_paint([0.0, 0.0, 1.0], 0.5, 1.0, 1.0, &Tip::default());
    let _ = mesh.mask_blur(2);
    let centre = mesh
        .model
        .vertices
        .iter()
        .min_by(|a, b| {
            let d = |p: &[f64; 3]| (p[2] - 1.0).abs() + p[0].abs() + p[1].abs();
            d(a.1).total_cmp(&d(b.1))
        })
        .map_or(0, |(id, _)| *id);
    let far = mesh
        .model
        .vertices
        .iter()
        .find(|(_, p)| p[2] < -0.9)
        .map_or(0, |(id, _)| *id);
    assert!(
        mesh.freedom(centre) < 0.5,
        "the centre is held: {} at {:?}",
        mesh.freedom(centre),
        mesh.model.vertices[&centre]
    );
    assert!((mesh.freedom(far) - 1.0).abs() < 1e-12, "far away is free");
    let partial = mesh
        .model
        .vertices
        .keys()
        .filter(|v| (0.2..0.8).contains(&mesh.freedom(**v)))
        .count();
    assert!(partial > 10, "a soft band, not a hard edge: {partial}");
    mesh.mask_invert();
    assert!(mesh.freedom(centre) > 0.5);
    assert!(mesh.freedom(far) < 1e-12);
    assert!(mesh
        .mask_paint([0.0; 3], 0.0, 1.0, 1.0, &Tip::default())
        .is_err());
    assert!(mesh.mask_blur(0).is_err());
}

#[test]
fn the_mask_is_saved_and_each_sculpt_level_keeps_its_own() {
    let mut mesh = sphere();
    let _ = mesh.mask_paint([0.0, 1.0, 0.0], 0.4, 0.7, 1.0, &Tip::default());
    let low_mask = mesh.mask.clone();
    assert!(!low_mask.is_empty());
    let _ = mesh.multires_add(1);
    assert!(mesh.mask.is_empty() || mesh.mask == low_mask);
    mesh.mask.clear();
    let _ = mesh.mask_paint([0.0, -1.0, 0.0], 0.3, 1.0, 1.0, &Tip::default());
    let high_mask = mesh.mask.clone();
    let _ = mesh.multires_level(genos_meshkernel::multires::Level::Low);
    assert_eq!(mesh.mask, low_mask);
    let _ = mesh.multires_level(genos_meshkernel::multires::Level::High);
    assert_eq!(mesh.mask, high_mask);
    let text = mesh.save_text();
    let back = Mesh::load_text(&text).unwrap_or_default();
    assert_eq!(back.mask, high_mask);
}

#[test]
fn a_mask_stroke_can_paint_a_fractional_target() {
    let mut painted = sphere();
    let mut stroked = painted.clone();
    assert!(painted
        .mask_paint([0.0, 1.0, 0.0], 0.4, 0.7, 1.0, &Tip::default())
        .is_ok());
    let stroke = Stroke {
        kind: Brush::Mask,
        path: vec![[0.0, 1.0, 0.0]],
        radius: 0.4,
        strength: [1.0, 1.0],
        spacing: 0.25,
        jitter: 0.0,
        seed: 0,
        on_surface: false,
        delta: [0.0; 3],
        mirror: None,
        project: None,
        tip: Tip::default(),
        value: Some(0.7),
    };
    assert!(stroked.brush_stroke(&stroke).is_ok());
    assert_eq!(painted.mask, stroked.mask);
    let peak = painted.mask.values().copied().fold(0.0, f64::max);
    assert!((peak - 0.7).abs() < 1e-12, "peak {peak}");

    let mut docs = Documents::new();
    docs.open("s", sphere()).ok();
    let cmd = r#"{"command":"brush_stroke","kind":"mask","path":[[0,1,0]],"radius":0.4,"strength":1,"value":0.7,"on_surface":false}"#;
    assert!(docs
        .execute("s", "agent", &parse(cmd).unwrap_or(Value::Null), None)
        .is_ok());
    let via_command = docs.value("s").ok();
    assert!(
        via_command.is_some_and(|m| m.mask == painted.mask),
        "brush_stroke kind mask with value matches mask_paint"
    );
    let grab = r#"{"command":"brush_stroke","kind":"grab","path":[[0,1,0]],"radius":0.4,"value":0.7}"#;
    let err = docs
        .execute("s", "agent", &parse(grab).unwrap_or(Value::Null), None)
        .err()
        .unwrap_or_default();
    assert!(err.contains("kind mask"), "{err}");
    let bad = r#"{"command":"brush_stroke","kind":"mask","path":[[0,1,0]],"radius":0.4,"value":1.5}"#;
    let err = docs
        .execute("s", "agent", &parse(bad).unwrap_or(Value::Null), None)
        .err()
        .unwrap_or_default();
    assert!(err.contains("0 to 1"), "{err}");
}
