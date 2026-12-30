//! A jagged rim smoothed as a curve: the zigzag goes, the loop keeps its size.

use genos_meshkernel::primitives;

#[test]
fn a_jagged_hole_rim_becomes_round_and_keeps_its_size() {
    let mut mesh = primitives::grid(2.0, 2.0, 16, 16).unwrap_or_default();
    // Cut a hole in the middle, then zigzag its rim.
    let inner: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            c.iter().all(|v| {
                mesh.model
                    .vertices
                    .get(v)
                    .is_some_and(|p| p[0].abs() < 0.4 && p[2].abs() < 0.4)
            })
        })
        .map(|(f, _)| *f)
        .collect();
    for f in inner {
        mesh.model.faces.remove(&f);
    }
    let rim: Vec<u64> = mesh
        .boundary_edges()
        .into_iter()
        .flatten()
        .filter(|v| {
            mesh.model
                .vertices
                .get(v)
                .is_some_and(|p| p[0].abs() < 0.6 && p[2].abs() < 0.6)
        })
        .collect();
    mesh.selection.vertices = rim.iter().copied().collect();
    for v in mesh.selection.vertices.clone() {
        if let Some(p) = mesh.model.vertices.get_mut(&v) {
            // Alternate along the loop: grid steps change (x + z) parity.
            let parity = ((p[0] * 8.0).round() + (p[2] * 8.0).round()).rem_euclid(2.0);
            p[1] = if parity < 0.5 { 0.05 } else { -0.05 };
        }
    }
    let spread = |m: &genos_meshkernel::Mesh| {
        m.selection
            .vertices
            .iter()
            .filter_map(|v| m.model.vertices.get(v))
            .map(|p| p[1].abs())
            .fold(0.0, f64::max)
    };
    let size = |m: &genos_meshkernel::Mesh| {
        m.selection
            .vertices
            .iter()
            .filter_map(|v| m.model.vertices.get(v))
            .map(|p| p[0].hypot(p[2]))
            .sum::<f64>()
    };
    let (zig, around) = (spread(&mesh), size(&mesh));
    assert!(mesh.smooth_curve(0.5, 20).is_ok());
    assert!(spread(&mesh) < 0.2 * zig, "the zigzag is gone");
    assert!(
        (size(&mesh) - around).abs() < 0.05 * around,
        "the loop keeps its size"
    );
    mesh.selection.vertices.clear();
    assert!(mesh.smooth_curve(0.5, 5).is_err());
    assert!(mesh.smooth_curve(0.0, 5).is_err());
}

/// An open rim p0..p4 with a spike at p2, and an edge p1–p3 across the
/// spike's face (as where a bridge meets a rim), plus a skin vertex q.
fn spiked() -> (genos_meshkernel::Mesh, [u64; 6]) {
    let mut m = genos_meshkernel::Mesh::new();
    let ids = [[-2.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, -1.0]].map(|p| m.add_vertex(p));
    let [p0, p1, p2, p3, p4, q] = ids;
    for f in [vec![p1, p2, p3], vec![p1, p3, q], vec![p0, p1, q], vec![p3, p4, q]] {
        m.add_face(f).unwrap_or_default();
    }
    m.selection.vertices = [p0, p1, p2, p3, p4].into_iter().collect();
    (m, ids)
}

#[test]
fn along_the_boundary_a_rim_vertex_with_an_edge_across_still_moves() {
    let (mut held, ids) = spiked();
    let p1 = held.model.vertices[&ids[1]];
    assert!(held.smooth_curve(0.5, 2).is_ok());
    assert_eq!(held.model.vertices[&ids[1]], p1, "without boundary, p1 has three chain neighbours and is held");
    let (mut free, _) = spiked();
    assert!(free.smooth_curve_along(0.5, 2, true, 0.0).is_ok());
    assert_ne!(free.model.vertices[&ids[1]], p1, "along the boundary p1 has two and moves");
    assert!(free.model.vertices[&ids[2]][2] < 1.0, "the spike comes down");
}

#[test]
fn carry_moves_the_skin_beside_the_rim_by_a_share_of_its_move() {
    let (mut m, ids) = spiked();
    let q = m.model.vertices[&ids[5]];
    assert!(m.smooth_curve_along(0.5, 2, true, 3.0).is_ok());
    let moved = m.model.vertices[&ids[5]];
    // q's nearest moved rim vertex is p1 (or p3), which went up toward the
    // spike; q follows it by less than p1 moved.
    let rise = moved[2] - q[2];
    assert!(rise > 0.0 && rise < m.model.vertices[&ids[1]][2], "q follows p1 by a share: {moved:?}");
    let (mut none, _) = spiked();
    assert!(none.smooth_curve_along(0.5, 2, true, 0.0).is_ok());
    assert_eq!(none.model.vertices[&ids[5]], q, "no carry, no skin move");
    assert!(m.smooth_curve_along(0.5, 2, true, -1.0).is_err());
}

use genos_meshkernel::document::Documents;
use genos_json::{parse, Value};

fn edit(docs: &mut Documents, command: &str) -> Result<Value, String> {
    docs.execute("shell", "agent", &parse(command)?, None)
}

#[test]
fn space_runs_parallel_rows_independently_and_pins_their_ends() -> Result<(), String> {
    let mut mesh = primitives::grid(4.0, 2.0, 2, 1)?;
    for point in mesh.model.vertices.values_mut() {
        if point[0] == 0.0 {
            point[0] = 1.5;
        }
    }
    let mut docs = Documents::new();
    docs.open("shell", mesh)?;
    edit(&mut docs, r#"{"command":"select","by":"ids","mode":"edge","edges":[[1,3],[3,5],[2,4],[4,6]]}"#)?;
    let before = docs.value("shell")?.clone();
    let report = edit(&mut docs, r#"{"command":"select_space"}"#)?;
    assert_eq!(report.get("chains").and_then(Value::as_u64), Some(2));
    assert_eq!(report.get("ratio_before").and_then(Value::as_f64), Some(7.0));
    let after = docs.value("shell")?;
    assert_eq!(after.model.faces, before.model.faces);
    for (id, point) in &after.model.vertices {
        if *id == 3 || *id == 4 {
            assert!(point[0].abs() < 1e-12);
            assert_eq!(point[1..], before.model.vertices[id][1..]);
        } else {
            assert_eq!(point, &before.model.vertices[id]);
        }
    }
    docs.undo("shell", "agent")?;
    assert_eq!(docs.value("shell")?, &before);
    edit(&mut docs, r#"{"command":"select","by":"ids","mode":"edge","edges":[[1,3],[3,5],[3,4]]}"#)?;
    let branch = docs.value("shell")?.clone();
    assert!(edit(&mut docs, r#"{"command":"select_space"}"#).is_err());
    assert_eq!(docs.value("shell")?, &branch);
    Ok(())
}

#[test]
fn spacing_a_whole_loft_keeps_unequal_meridians_in_shared_planes() -> Result<(), String> {
    let mut docs = Documents::new();
    docs.open("shell", genos_meshkernel::Mesh::new())?;
    edit(&mut docs, r#"{"command":"add_primitive","primitive":{"kind":"loft","segments":8,"sections":[[0,0,0,1,1],[0.1,0,0,1.1,1],[1,0,0,1.3,1]]}}"#)?;
    edit(&mut docs, r#"{"command":"select","by":"all","mode":"edge"}"#)?;
    let report = edit(&mut docs, r#"{"command":"select_space","axis":"y"}"#)?;
    assert_eq!(report.get("chains").and_then(Value::as_u64), Some(8));
    let model = &docs.value("shell")?.model;
    let heights: Vec<_> = model.vertices.values().map(|p| p[1]).filter(|y| *y > 0.0 && *y < 1.0).collect();
    assert_eq!(heights.len(), 8);
    assert!((0.45..0.55).contains(&heights[0]));
    assert!(heights.iter().all(|y| (y - heights[0]).abs() < 1e-12));
    Ok(())
}
