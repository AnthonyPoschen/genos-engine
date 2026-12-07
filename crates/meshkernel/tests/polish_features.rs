//! Tests for `polish_features`: feature-aware bilateral Taubin polish.

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::polish_features::PolishAsk;
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

fn run(docs: &mut Documents, doc: &str, cmd: &str) -> Result<Value, String> {
    let val = parse(cmd).map_err(|e| format!("invalid json: {e}"))?;
    docs.execute(doc, "agent", &val, None)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = dot(v, v).sqrt().max(1e-12);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn face_normal(mesh: &Mesh, fid: u64) -> [f64; 3] {
    let c = &mesh.model.faces[&fid];
    let p0 = mesh.model.vertices[&c[0]];
    let p1 = mesh.model.vertices[&c[1]];
    let p2 = mesh.model.vertices[&c[2]];
    unit(cross(sub(p1, p0), sub(p2, p0)))
}

/// Build a subdivided cube with crisp 90-degree creases by subdividing each face
/// with full sharpness on all 12 cube edges, then add deterministic lumps on the
/// interior of each face (leaving the 90-degree edges crisp).
fn noisy_creased_cube() -> Result<Mesh, String> {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0])?;
    let mut edges = Vec::new();
    for corners in mesh.model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            let e = if a < b { (a, b) } else { (b, a) };
            if !edges.contains(&e) {
                edges.push(e);
            }
        }
    }
    let creases: Vec<([u64; 2], f64)> = edges.into_iter().map(|(a, b)| ([a, b], 10.0)).collect();
    mesh.subdivide(3, &creases)?;

    for (&vid, p) in &mut mesh.model.vertices {
        let on_planes = (0..3).filter(|&k| (p[k].abs() - 1.0).abs() < 1e-4).count();
        if on_planes == 1 {
            let sign = if vid % 2 == 0 { 1.0 } else { -1.0 };
            let bump = 0.035 * sign * ((p[0] * 7.0).sin() + (p[1] * 9.0).cos() + (p[2] * 11.0).sin()) / 3.0;
            for c in p.iter_mut() {
                if (c.abs() - 1.0).abs() < 1e-4 {
                    *c += c.signum() * bump;
                }
            }
        }
    }
    Ok(mesh)
}

#[test]
fn polish_features_smooths_lumps_while_keeping_sharp_creases_crisp() -> Result<(), String> {
    let mut mesh = noisy_creased_cube()?;

    let mut edge_faces: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
    for (&fid, corners) in &mesh.model.faces {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            let e = if a < b { [a, b] } else { [b, a] };
            edge_faces.entry(e).or_default().push(fid);
        }
    }
    let sharp_edges: Vec<([u64; 2], [u64; 2])> = edge_faces
        .iter()
        .filter_map(|(&e, fs)| {
            let [f1, f2] = fs.as_slice() else { return None };
            let deg = dot(face_normal(&mesh, *f1), face_normal(&mesh, *f2))
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees();
            (deg > 70.0).then_some((e, [*f1, *f2]))
        })
        .collect();
    assert!(!sharp_edges.is_empty(), "creased cube must have sharp 90° edges");

    let report = mesh.polish_features(&PolishAsk {
        steps: 10,
        strength: 0.6,
        crease_angle_deg: 28.0,
        keep_part_borders: true,
        keep_seams: true,
        ..PolishAsk::default()
    })?;

    assert!(report.moved > 0);
    assert!(report.feature_edges >= sharp_edges.len());
    assert!(report.feature_vertices > 0);
    assert!(
        report.before_roughness_p95 > 5.0,
        "noisy cube should start rough: {}",
        report.before_roughness_p95
    );
    assert!(
        report.after_roughness_p95 < report.before_roughness_p95 * 0.4,
        "polish should cut roughness sharply: {} -> {}",
        report.before_roughness_p95,
        report.after_roughness_p95
    );

    let min_crease_deg = sharp_edges
        .iter()
        .map(|(_, [f1, f2])| {
            dot(face_normal(&mesh, *f1), face_normal(&mesh, *f2))
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees()
        })
        .fold(180.0_f64, f64::min);
    assert!(
        min_crease_deg > 84.0,
        "sharp 90° creases must stay crisp, worst dihedral was {min_crease_deg:.2}°"
    );
    Ok(())
}

#[test]
fn polish_features_locks_open_boundaries_part_borders_and_mask_via_command() -> Result<(), String> {
    let mut grid = primitives::grid(2.0, 2.0, 10, 10)?;
    let left_verts: Vec<u64> = grid
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0] <= 1e-6)
        .map(|(v, _)| *v)
        .collect();
    let right_verts: Vec<u64> = grid
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0] >= -1e-6)
        .map(|(v, _)| *v)
        .collect();
    grid.add_part("left", None, &left_verts, &[])?;
    grid.add_part("right", None, &right_verts, &[])?;

    let border_verts: Vec<(u64, [f64; 3])> = grid
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() < 1e-6)
        .map(|(v, p)| (*v, [p[0], 0.12, p[2]]))
        .collect();
    for &(v, p) in &border_verts {
        grid.model.vertices.insert(v, p);
    }
    let boundary_before: Vec<(u64, [f64; 3])> = grid
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() > 0.99 || p[2].abs() > 0.99)
        .map(|(v, p)| (*v, *p))
        .collect();
    for (&v, p) in &mut grid.model.vertices {
        if p[0].abs() > 0.05 && p[0].abs() < 0.95 && p[2].abs() < 0.95 {
            p[1] = if v % 2 == 0 { 0.04 } else { -0.04 };
        }
    }

    let mut docs = Documents::new();
    docs.open("g", grid)?;
    let reply = run(
        &mut docs,
        "g",
        r#"{"command":"polish_features","steps":8,"strength":0.6,"crease_angle_deg":80.0,"keep_part_borders":true,"keep_seams":true}"#,
    )?;

    let before_r = reply.get("before_roughness_p95").and_then(Value::as_f64).unwrap_or(0.0);
    let after_r = reply.get("after_roughness_p95").and_then(Value::as_f64).unwrap_or(99.0);
    let feature_edges = reply.get("feature_edges").and_then(Value::as_u64).unwrap_or(0);
    assert!(feature_edges >= 10, "part border edges must be detected as features");
    assert!(after_r < before_r * 0.5, "noise must drop: {before_r} -> {after_r}");

    let after = docs.value("g")?;
    for (v, old_p) in &boundary_before {
        assert_eq!(after.model.vertices[v], *old_p, "open boundary vertex {v} must stay locked");
    }
    for (v, orig_p) in &border_verts {
        let now = after.model.vertices[v];
        assert!(
            (now[1] - orig_p[1]).abs() < 1e-9,
            "part-border ridge vertex {v} must not blur vertically: y={} vs {}",
            now[1],
            orig_p[1]
        );
    }
    Ok(())
}

#[test]
fn polish_features_preserves_sphere_volume_and_respects_mask() -> Result<(), String> {
    let mut sphere = primitives::uv_sphere(1.0, 32, 24)?;
    for (&vid, p) in &mut sphere.model.vertices {
        let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-12);
        if (p[1] / len).abs() < 0.85 {
            let delta = if vid % 2 == 0 { 0.025 } else { -0.025 };
            let r = 1.0 + delta;
            *p = [p[0] / len * r, p[1] / len * r, p[2] / len * r];
        }
    }

    let masked_v = sphere
        .model
        .vertices
        .iter()
        .find(|(_, p)| p[1].abs() < 0.1)
        .map(|(v, _)| *v)
        .ok_or("missing equatorial vertex")?;
    let masked_before = sphere.model.vertices[&masked_v];
    sphere.mask.insert(masked_v, 1.0);

    let mean_radius = |m: &Mesh| -> f64 {
        let sum: f64 = m
            .model
            .vertices
            .values()
            .map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt())
            .sum();
        sum / f64::from(u32::try_from(m.model.vertices.len()).unwrap_or(1))
    };
    let r_before = mean_radius(&sphere);

    let report = sphere.polish_features(&PolishAsk {
        steps: 10,
        strength: 0.5,
        crease_angle_deg: 60.0,
        ..PolishAsk::default()
    })?;

    let r_after = mean_radius(&sphere);
    assert_eq!(sphere.model.vertices[&masked_v], masked_before, "masked vertex must stay locked");
    assert!(
        report.after_roughness_p95 < report.before_roughness_p95 * 0.55,
        "sphere noise must drop: {} -> {}",
        report.before_roughness_p95,
        report.after_roughness_p95
    );
    assert!(
        (r_after - r_before).abs() < 0.01,
        "Taubin bilateral polish must preserve sphere volume: {r_before:.4} -> {r_after:.4}"
    );
    Ok(())
}
