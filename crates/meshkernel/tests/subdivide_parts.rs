//! Subdividing keeps parts whole.

use genos_meshkernel::primitives;

#[test]
fn a_part_takes_the_new_points_inside_it() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.add_part("box", None, &all, &[]).is_ok());
    assert!(mesh.subdivide(2, &[]).is_ok());
    assert_eq!(mesh.parts["box"].vertices.len(), mesh.model.vertices.len());
}
