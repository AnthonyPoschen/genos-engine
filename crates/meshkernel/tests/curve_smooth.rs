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
