//! Regression tests for P2.5 sculpt and check fixes:
//! (a) `brush_stroke` rejects boolean/non-string `mirror` values explicitly.
//! (b) `brush_stroke` with `on_surface: true` and small radius (<= 6 mm) on a
//!     dense mesh with off-surface waypoints completes quickly (< 1 s).
//! (c) `layer_check` accelerated by BVH runs fast on multi-thousand-face
//!     nested meshes and detects clean clearance vs penetration accurately.

use std::time::Instant;

use genos_json::{parse, Value};
use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::document::Documents;
use genos_meshkernel::layers::Slot;
use genos_meshkernel::multires::Stroke;
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

fn run(docs: &mut Documents, doc: &str, cmd: &str) -> Result<Value, String> {
    let val = parse(cmd).map_err(|e| format!("invalid json: {e}"))?;
    docs.execute(doc, "agent", &val, None)
}

#[test]
fn brush_stroke_rejects_boolean_mirror_and_accepts_axis_strings() -> Result<(), String> {
    let sphere = primitives::uv_sphere(0.1, 16, 12)?;
    let mut docs = Documents::new();
    docs.open("s", sphere)?;

    let err_true = run(
        &mut docs,
        "s",
        r#"{"command":"brush_stroke","kind":"inflate","path":[[0.05,0,0.08]],"radius":0.03,"strength":0.005,"mirror":true}"#,
    )
    .err()
    .unwrap_or_default();
    assert!(err_true.contains("mirror") && err_true.contains("true"), "got: {err_true}");

    let err_false = run(
        &mut docs,
        "s",
        r#"{"command":"brush_stroke","kind":"inflate","path":[[0.05,0,0.08]],"radius":0.03,"strength":0.005,"mirror":false}"#,
    )
    .err()
    .unwrap_or_default();
    assert!(err_false.contains("mirror") && err_false.contains("false"), "got: {err_false}");

    let err_num = run(
        &mut docs,
        "s",
        r#"{"command":"brush_stroke","kind":"inflate","path":[[0.05,0,0.08]],"radius":0.03,"strength":0.005,"mirror":1}"#,
    )
    .err()
    .unwrap_or_default();
    assert!(err_num.contains("mirror"), "got: {err_num}");

    run(
        &mut docs,
        "s",
        r#"{"command":"brush_stroke","kind":"inflate","path":[[0.05,0,0.08]],"radius":0.03,"strength":0.001,"mirror":null}"#,
    )?;

    let before = docs.value("s")?.model.vertices.clone();
    run(
        &mut docs,
        "s",
        r#"{"command":"brush_stroke","kind":"inflate","path":[[0.06,0,0.08]],"radius":0.03,"strength":0.004,"mirror":"x"}"#,
    )?;
    let after = &docs.value("s")?.model.vertices;
    let moved = |v: &u64, p: &[f64; 3]| (0..3).any(|k| (p[k] - before[v][k]).abs() > 1e-6);
    let moved_pos_x = after.iter().any(|(v, p)| p[0] > 0.03 && moved(v, p));
    let moved_neg_x = after.iter().any(|(v, p)| p[0] < -0.03 && moved(v, p));
    assert!(moved_pos_x && moved_neg_x, "mirror: x must move both +X and -X sides");
    Ok(())
}

#[test]
fn brush_stroke_on_surface_small_radius_off_surface_waypoint_is_fast() -> Result<(), String> {
    let mut mesh = primitives::uv_sphere(0.1, 32, 24)?;
    mesh.subdivide(2, &[])?;
    assert!(mesh.model.faces.len() >= 10_000, "dense mesh: {} faces", mesh.model.faces.len());

    let stroke = Stroke {
        kind: Brush::Inflate,
        path: vec![
            [-0.02, 0.0, 0.25],
            [0.0, 0.01, 0.25],
            [0.02, 0.0, 0.25],
        ],
        radius: 0.004,
        strength: [0.001, 0.001],
        spacing: 0.25,
        jitter: 0.0,
        seed: 7,
        on_surface: true,
        delta: [0.0; 3],
        mirror: None,
        project: None,
        tip: genos_meshkernel::tip::Tip::default(),
        value: None,
    };

    let start = Instant::now();
    let (dabs, touched) = mesh.brush_stroke(&stroke)?;
    let elapsed = start.elapsed();

    assert!(dabs >= 10, "expected multiple dabs along path, got {dabs}");
    assert!(touched > 0, "off-surface waypoints must snap onto surface and move vertices");
    assert!(
        elapsed.as_secs_f64() < 1.0,
        "small-radius on_surface stroke stalled: {:.3} s",
        elapsed.as_secs_f64()
    );
    Ok(())
}

fn dense_nested_layers(outer_radius: f64, bump_inner: bool) -> Result<Mesh, String> {
    let mut inner = primitives::uv_sphere(1.0, 48, 32)?;
    inner.subdivide(1, &[])?;
    if bump_inner {
        for p in inner.model.vertices.values_mut() {
            if p[2] > 0.92 {
                p[2] += 0.12;
            }
        }
    }
    let inner_verts: Vec<u64> = inner.model.vertices.keys().copied().collect();

    let mut outer = primitives::uv_sphere(outer_radius, 48, 32)?;
    outer.subdivide(1, &[])?;
    let added = inner.append(&outer);

    inner.add_part("body", None, &inner_verts, &[])?;
    inner.add_part("jacket", None, &added.added_vertices, &[])?;
    inner.set_slot(Slot {
        name: "skin".into(),
        order: 0,
        alternatives: vec!["body".into()],
        active: Some("body".into()),
    })?;
    inner.set_slot(Slot {
        name: "outer".into(),
        order: 1,
        alternatives: vec!["jacket".into()],
        active: Some("jacket".into()),
    })?;
    Ok(inner)
}

#[test]
fn layer_check_bvh_is_fast_and_detects_clean_vs_penetration() -> Result<(), String> {
    let clean = dense_nested_layers(1.05, false)?;
    assert!(clean.model.faces.len() >= 10_000, "faces: {}", clean.model.faces.len());

    let t0 = Instant::now();
    let res_clean = clean.layer_check(0.2)?;
    let dt_clean = t0.elapsed();
    assert_eq!(res_clean.len(), 1);
    assert!(res_clean[0].vertices.is_empty(), "clean nested pair has 0 penetrations");
    assert!(
        res_clean[0].occluded_faces.len() > 5_000,
        "inner layer is covered by outer layer: {}",
        res_clean[0].occluded_faces.len()
    );
    assert!(
        dt_clean.as_secs_f64() < 1.5,
        "BVH layer_check on {} faces took {:.3} s",
        clean.model.faces.len(),
        dt_clean.as_secs_f64()
    );

    let mut poked = dense_nested_layers(1.05, true)?;
    let t1 = Instant::now();
    let res_poked = poked.layer_check(0.2)?;
    let dt_poked = t1.elapsed();
    assert_eq!(res_poked.len(), 1);
    assert!(
        !res_poked[0].vertices.is_empty(),
        "deliberate inner bulge through outer shell must be detected"
    );
    assert!(res_poked[0].max_depth > 0.05, "max_depth={}", res_poked[0].max_depth);
    assert!(
        dt_poked.as_secs_f64() < 1.5,
        "BVH layer_check (poked) took {:.3} s",
        dt_poked.as_secs_f64()
    );

    let pushed = poked.push_inside("body", "jacket", 0.2, 0.01)?;
    assert_eq!(pushed, res_poked[0].vertices.len());
    let after = poked.layer_check(0.2)?;
    assert!(after[0].vertices.is_empty(), "push_inside must clear penetration");
    Ok(())
}
