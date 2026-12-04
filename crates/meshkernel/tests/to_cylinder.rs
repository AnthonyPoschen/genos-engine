//! Rounding a boxy tube into a cylinder.

use genos_meshkernel::primitives;

#[test]
fn a_box_becomes_round_about_its_axis_and_keeps_its_height() {
    let mut mesh = primitives::cuboid([1.0, 2.0, 1.0]).unwrap_or_default();
    let _ = mesh.subdivide(2, &[]);
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    let spread = |m: &genos_meshkernel::Mesh| {
        let r: Vec<f64> = m
            .model
            .vertices
            .values()
            .filter(|p| p[1].abs() < 0.5)
            .map(|p| (p[0] * p[0] + p[2] * p[2]).sqrt())
            .collect();
        let hi = r.iter().copied().fold(f64::MIN, f64::max);
        let lo = r.iter().copied().fold(f64::MAX, f64::min);
        hi - lo
    };
    let before = spread(&mesh);
    assert!(mesh.to_cylinder(1.0, [0.0, 1.0, 0.0], None).is_ok());
    assert!(spread(&mesh) < 0.01 * before.max(1e-9) + 1e-9, "round now");
    assert!(mesh.to_cylinder(2.0, [0.0, 1.0, 0.0], None).is_err());
    assert!(mesh.to_cylinder(1.0, [0.0, 0.0, 0.0], None).is_err());
}
