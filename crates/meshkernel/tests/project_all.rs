//! Tests for `project_all`: BVH-accelerated high-to-low cage projection.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;
use genos_meshkernel::project_all::ProjectAsk;
use genos_meshkernel::Mesh;

fn run(docs: &mut Documents, doc: &str, cmd: &str) -> Result<Value, String> {
    let val = parse(cmd).map_err(|e| format!("invalid json: {e}"))?;
    docs.execute(doc, "agent", &val, None)
}

/// A high-res sculpted sphere: radius 1.0 plus deterministic organic lobes.
fn sculpted_target() -> Result<Mesh, String> {
    let mut target = primitives::uv_sphere(1.0, 48, 32)?;
    for p in target.model.vertices.values_mut() {
        let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-12);
        let dir = [p[0] / len, p[1] / len, p[2] / len];
        let lobe = 0.14 * (2.0 * dir[0]).sin() * (2.0 * dir[1]).cos()
            + 0.08 * (3.0 * dir[2]).cos();
        let r = 1.0 + lobe;
        *p = [dir[0] * r, dir[1] * r, dir[2] * r];
    }
    Ok(target)
}

#[test]
fn project_all_reduces_surface_error_preserves_uvs_weights_and_zero_folds() -> Result<(), String> {
    let target = sculpted_target()?;

    let mut cage = primitives::uv_sphere(1.22, 16, 12)?;
    let all_verts: Vec<u64> = cage.model.vertices.keys().copied().collect();
    let all_faces: Vec<u64> = cage.model.faces.keys().copied().collect();
    cage.add_part("body", None, &all_verts, &all_faces)?;
    cage.project_uvs(&all_faces, genos_meshkernel::surface::Projection::Box, 1.0)?;
    cage.add_bone("root", None, [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0]))?;
    cage.set_weights(&all_verts, &[("root".into(), 1.0)])?;

    let uvs_before = cage.model.uvs.clone();
    let faces_before = cage.model.faces.clone();
    let weights_before = cage.model.weights.clone();
    let bones_before = cage.model.bones.clone();
    let parts_before = cage.parts.clone();

    let mut docs = Documents::new();
    docs.open("low", cage)?;
    docs.open("high", target)?;

    let reply = run(
        &mut docs,
        "low",
        r#"{"command":"project_all","target_doc":"high","relax_steps":2}"#,
    )?;

    let projected = reply.get("projected").and_then(Value::as_u64).unwrap_or(0);
    let before_mean = reply.get("before_mean_distance").and_then(Value::as_f64).unwrap_or(0.0);
    let after_mean = reply.get("after_mean_distance").and_then(Value::as_f64).unwrap_or(1.0);
    let before_p95 = reply.get("before_p95_distance").and_then(Value::as_f64).unwrap_or(0.0);
    let after_p95 = reply.get("after_p95_distance").and_then(Value::as_f64).unwrap_or(1.0);
    let folds = reply.get("folds").and_then(Value::as_u64).unwrap_or(99);
    let boundary_loops = reply.get("boundary_loops").and_then(Value::as_u64).unwrap_or(99);

    assert_eq!(projected, u64::try_from(all_verts.len()).unwrap_or(u64::MAX));
    assert!(before_mean > 0.15, "expected substantial initial gap, got {before_mean}");
    assert!(after_mean < 1e-3, "expected residual mean error near zero, got {after_mean}");
    assert!(after_p95 < before_p95 * 0.05, "expected p95 error drop: {before_p95} -> {after_p95}");
    assert_eq!(folds, 0, "expected 0 folds after projection");
    assert_eq!(boundary_loops, 0, "closed sphere stays closed");

    let after = docs.value("low")?;
    assert_eq!(after.model.uvs, uvs_before, "UVs must remain untouched");
    assert_eq!(after.model.faces, faces_before, "topology must remain untouched");
    assert_eq!(after.model.weights, weights_before, "skin weights must remain untouched");
    assert_eq!(after.model.bones, bones_before, "bones must remain untouched");
    assert_eq!(after.parts, parts_before, "parts must remain untouched");
    Ok(())
}

#[test]
fn project_all_respects_pin_boundary_mask_and_target_path() -> Result<(), String> {
    let dir = common::unique_temp_dir();
    let target_file = dir.join("sculpt_target.json");

    let mut target = primitives::grid(2.0, 2.0, 24, 24)?;
    for p in target.model.vertices.values_mut() {
        let r2 = p[0] * p[0] + p[2] * p[2];
        p[1] = 0.25 * (-0.5 * r2).exp();
    }
    std::fs::write(&target_file, target.save_text()).map_err(|e| e.to_string())?;

    let mut source = primitives::grid(2.0, 2.0, 8, 8)?;
    let boundary_verts: Vec<(u64, [f64; 3])> = source
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() > 0.99 || p[2].abs() > 0.99)
        .map(|(v, p)| (*v, *p))
        .collect();

    let masked_v = source
        .model
        .vertices
        .iter()
        .find(|(_, p)| p[0].abs() < 0.01 && p[2].abs() < 0.01)
        .map(|(v, _)| *v)
        .ok_or("missing center vertex")?;
    let masked_pos_before = source.model.vertices[&masked_v];
    source.mask.insert(masked_v, 1.0);

    let mut docs = Documents::new();
    docs.open("sheet", source)?;

    let cmd = format!(
        r#"{{"command":"project_all","target_path":"{}","pin_boundary":true,"relax_steps":1}}"#,
        target_file.display()
    );
    let reply = run(&mut docs, "sheet", &cmd)?;
    let skipped_pinned = reply.get("skipped_pinned").and_then(Value::as_u64).unwrap_or(0);
    let skipped_masked = reply.get("skipped_masked").and_then(Value::as_u64).unwrap_or(0);
    let projected = reply.get("projected").and_then(Value::as_u64).unwrap_or(0);
    let folds = reply.get("folds").and_then(Value::as_u64).unwrap_or(99);

    assert_eq!(skipped_pinned, u64::try_from(boundary_verts.len()).unwrap_or(u64::MAX));
    assert_eq!(skipped_masked, 1);
    assert!(projected > 0);
    assert_eq!(folds, 0);

    let after = docs.value("sheet")?;
    for (v, old_p) in &boundary_verts {
        assert_eq!(after.model.vertices[v], *old_p, "boundary vertex {v} must stay pinned");
    }
    assert_eq!(after.model.vertices[&masked_v], masked_pos_before, "masked vertex must not move");
    let max_y = after
        .model
        .vertices
        .values()
        .map(|p| p[1])
        .fold(0.0_f64, f64::max);
    assert!(max_y > 0.15, "interior vertices should rise onto dome, max_y={max_y}");
    Ok(())
}

#[test]
fn project_all_supports_same_document_target_part_and_refuses_bad_args() -> Result<(), String> {
    let mut mesh = primitives::uv_sphere(1.15, 12, 8)?;
    let low_verts: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    mesh.add_part("cage", None, &low_verts, &[])?;

    let high = sculpted_target()?;
    let added = mesh.append(&high);
    mesh.add_part("sculpt", None, &added.added_vertices, &[])?;

    let report = mesh.project_all_self(&ProjectAsk {
        part: Some("cage".into()),
        target_part: Some("sculpt".into()),
        relax_steps: 1,
        ..ProjectAsk::default()
    })?;
    assert_eq!(report.projected, low_verts.len());
    assert!(report.after_mean_distance < 1e-3);
    assert_eq!(report.folds, 0);

    let mut docs = Documents::new();
    docs.open("m", mesh)?;
    assert!(run(&mut docs, "m", r#"{"command":"project_all"}"#).is_err());
    assert!(run(&mut docs, "m", r#"{"command":"project_all","target_doc":"missing"}"#).is_err());
    assert!(
        run(
            &mut docs,
            "m",
            r#"{"command":"project_all","target_doc":"m","target_path":"/tmp/x.json"}"#,
        )
        .is_err()
    );
    Ok(())
}
