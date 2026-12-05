//! Clay, clay strips, the mask brush and refine-under-the-brush: each does
//! what it says on a known surface, the same through a stroke's spatial
//! index as through the plain scan, and the same every run.

use genos_json::{parse, Value};
use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::document::Documents;
use genos_meshkernel::multires::Stroke;
use genos_meshkernel::tip::Tip;
use genos_meshkernel::{primitives, Mesh};

/// A flat 1 × 1 grid at y = 0 (normal +y), 40 × 40 cells.
fn plane() -> Mesh {
    primitives::grid(1.0, 1.0, 40, 40).unwrap_or_default()
}

fn height(mesh: &Mesh, x: f64, z: f64) -> f64 {
    mesh.model
        .vertices
        .values()
        .find(|p| (p[0] - x).abs() < 1e-9 && (p[2] - z).abs() < 1e-9)
        .map_or(f64::NAN, |p| p[1])
}

fn one_dab(kind: Brush, at: [f64; 3], radius: f64, strength: f64, along: [f64; 3]) -> Stroke {
    Stroke {
        kind,
        path: vec![at],
        radius,
        strength: [strength, strength],
        spacing: 0.25,
        jitter: 0.0,
        seed: 0,
        on_surface: false,
        delta: along,
        mirror: None,
        project: None,
        tip: Tip::default(),
        value: None,
    }
}

#[test]
fn clay_fills_a_hollow_and_leaves_a_bump_above_its_plane() {
    let mut mesh = plane();
    for p in mesh.model.vertices.values_mut() {
        if (p[0] - 0.05).abs() < 1e-9 && p[2].abs() < 1e-9 {
            p[1] = -0.02;
        }
        if (p[0] + 0.05).abs() < 1e-9 && p[2].abs() < 1e-9 {
            p[1] = 0.02;
        }
    }
    let done = mesh.brush(Brush::Clay, [0.0; 3], 0.2, 0.005, [0.0; 3]);
    assert!(done.is_ok_and(|n| n > 0));
    assert!(height(&mesh, 0.05, 0.0) > -0.02 + 0.004, "the hollow fills: {}", height(&mesh, 0.05, 0.0));
    assert!((height(&mesh, -0.05, 0.0) - 0.02).abs() < 1e-12, "the bump above the plane stays");
    let centre = height(&mesh, 0.0, 0.0);
    assert!(centre > 0.003 && centre < 0.006, "the flat rises toward the plane: {centre}");
}

#[test]
fn negative_clay_cuts_down_and_never_raises() {
    let mut mesh = plane();
    let before = mesh.clone();
    assert!(mesh.brush(Brush::Clay, [0.0; 3], 0.2, -0.004, [0.0; 3]).is_ok());
    assert!(height(&mesh, 0.0, 0.0) < -0.002);
    for (id, p) in &mesh.model.vertices {
        assert!(p[1] <= before.model.vertices[id][1] + 1e-15);
    }
}

#[test]
fn clay_strips_have_a_square_tip_along_the_stroke() {
    let r = 0.2;
    let mut round = plane();
    let mut strip = plane();
    assert!(round.brush(Brush::Clay, [0.0; 3], r, 0.004, [1.0, 0.0, 0.0]).is_ok());
    assert!(strip.brush(Brush::ClayStrips, [0.0; 3], r, 0.004, [1.0, 0.0, 0.0]).is_ok());
    // A corner of the square: outside the round tip, inside the strip.
    assert!(height(&round, 0.15, 0.15).abs() < 1e-15);
    assert!(height(&strip, 0.15, 0.15) > 1e-4);
    // Turned 45 degrees the same point lies on the strip's axis, out past
    // its end.
    let mut turned = plane();
    assert!(turned.brush(Brush::ClayStrips, [0.0; 3], r, 0.004, [1.0, 0.0, 1.0]).is_ok());
    assert!(height(&turned, 0.15, 0.15).abs() < 1e-15);
}

#[test]
fn the_mask_brush_protects_and_frees() {
    let mut mesh = plane();
    let stroke = one_dab(Brush::Mask, [0.0; 3], 0.1, 1.0, [0.0; 3]);
    assert!(mesh.brush_stroke(&stroke).is_ok());
    assert!((mesh.mask_info().1) > 0.0);
    let before = mesh.clone();
    assert!(mesh.brush(Brush::Draw, [0.0; 3], 0.1, 0.01, [0.0; 3]).is_ok());
    assert_eq!(height(&mesh, 0.0, 0.0), 0.0, "fully masked at the centre");
    assert!(height(&mesh, 0.075, 0.0) > 0.0, "partly masked near the rim");
    assert_eq!(mesh.model.faces, before.model.faces);
    let clear = one_dab(Brush::Mask, [0.0; 3], 0.5, -1.0, [0.0; 3]);
    assert!(mesh.brush_stroke(&clear).is_ok());
    assert!(mesh.mask_info().0 < before.mask_info().0, "a negative strength frees");
}

/// A dab through the stroke's index moves exactly what the plain scan does.
#[test]
fn indexed_and_plain_dabs_agree() {
    for kind in [Brush::Clay, Brush::ClayStrips, Brush::Mask] {
        let base = primitives::uv_sphere(0.1, 48, 32).unwrap_or_default();
        let (mut fast, mut plain) = (base.clone(), base);
        let at = [0.02, 0.03, 0.094];
        let strength = if kind == Brush::Mask { 0.7 } else { 0.002 };
        let a = fast.brush_stroke(&one_dab(kind, at, 0.03, strength, [1.0, 0.2, 0.0]));
        let b = plain.brush_tip(kind, at, 0.03, strength, [1.0, 0.2, 0.0], &Tip::default());
        assert_eq!(a.map(|(_, t)| t), b, "{kind:?}");
        assert_eq!(fast.model.vertices, plain.model.vertices, "{kind:?}");
        assert_eq!(fast.mask, plain.mask, "{kind:?}");
    }
}

fn run(docs: &mut Documents, cmd: &str) -> Value {
    docs.execute("s", "agent", &parse(cmd).unwrap_or(Value::Null), None)
        .unwrap_or(Value::Null)
}

#[test]
fn refine_splits_long_edges_under_the_stroke_only() {
    let mut docs = Documents::new();
    docs.open("s", primitives::uv_sphere(0.1, 16, 12).unwrap_or_default()).ok();
    let reply = run(
        &mut docs,
        r#"{"command":"brush_stroke","kind":"clay_strips","path":[[-0.03,0.0,0.096],[0.03,0.0,0.096]],"radius":0.015,"strength":0.002,"refine":0.006}"#,
    );
    let added = reply.get("added").and_then(Value::as_u64).unwrap_or(0);
    assert!(added > 50, "{reply:?}");
    let read = run(&mut docs, r#"{"command":"read"}"#);
    let read = read.get("reply").unwrap_or(&read);
    let points: std::collections::BTreeMap<String, [f64; 3]> = match read.get("vertices") {
        Some(Value::Object(pairs)) => pairs
            .iter()
            .filter_map(|(k, v)| {
                let p: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
                Some((k.clone(), [p[0], p[1], p[2]]))
            })
            .collect(),
        _ => std::collections::BTreeMap::new(),
    };
    assert_eq!(points.len(), 16 * 11 + 2 + usize::try_from(added).unwrap_or(0));
    assert!(!points.is_empty(), "no vertices");
    let Some(Value::Object(faces)) = read.get("faces") else {
        unreachable!("read replies with faces")
    };
    let mut edges: std::collections::BTreeMap<[String; 2], usize> = std::collections::BTreeMap::new();
    let mut longest_near = 0.0f64;
    for (_, f) in faces {
        let ids: Vec<String> = f.as_array().into_iter().flatten().filter_map(Value::as_u64).map(|v| v.to_string()).collect();
        for i in 0..ids.len() {
            let (a, b) = (ids[i].clone(), ids[(i + 1) % ids.len()].clone());
            let (pa, pb) = (points[&a], points[&b]);
            let mid = [f64::midpoint(pa[0], pb[0]), f64::midpoint(pa[1], pb[1])];
            if mid[0].abs() < 0.02 && mid[1].abs() < 0.005 && pa[2] > 0.0 {
                let d = ((pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2)).sqrt();
                longest_near = longest_near.max(d);
            }
            let key = if a < b { [a, b] } else { [b, a] };
            *edges.entry(key).or_default() += 1;
        }
    }
    assert!(edges.values().all(|n| *n == 2), "the sphere stays closed");
    assert!(longest_near <= 0.0061, "edges under the stroke are short: {longest_near}");
    let far = points.values().filter(|p| p[2] < -0.05).count();
    assert!(far > 0 && far < 200, "the back is not refined: {far}");
}

#[test]
fn refine_refuses_a_selection_and_mask_strokes_refuse_lock() {
    let mut docs = Documents::new();
    docs.open("s", primitives::uv_sphere(0.1, 16, 12).unwrap_or_default()).ok();
    let go = |docs: &mut Documents, cmd: &str| docs.execute("s", "agent", &parse(cmd).unwrap_or(Value::Null), None);
    assert!(go(&mut docs, r#"{"command":"brush_stroke","kind":"mask","path":[[0,0,0.1]],"radius":0.02,"strength":1,"lock":[]}"#).is_err());
    let mut mesh = primitives::uv_sphere(0.1, 16, 12).unwrap_or_default();
    mesh.selection.vertices.insert(1);
    assert!(mesh.refine_along(&[[0.0, 0.0, 0.1]], 0.02, 0.005).is_err());
}

#[test]
fn strokes_are_the_same_every_run() {
    let go = || {
        let mut mesh = primitives::uv_sphere(0.1, 32, 24).unwrap_or_default();
        let stroke = Stroke {
            kind: Brush::ClayStrips,
            path: vec![[-0.04, 0.02, 0.09], [0.0, 0.03, 0.095], [0.04, 0.02, 0.09]],
            radius: 0.012,
            strength: [0.001, 0.002],
            spacing: 0.2,
            jitter: 0.1,
            seed: 9,
            on_surface: true,
            delta: [0.0; 3],
            mirror: Some(0),
            project: None,
            tip: Tip::default(),
            value: None,
        };
        let done = mesh.brush_stroke_refined(&stroke, 0.004);
        (done, mesh.model.vertices, mesh.model.faces)
    };
    let (a, b) = (go(), go());
    assert!(a.0.is_ok());
    assert_eq!(a, b);
}
