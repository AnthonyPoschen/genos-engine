//! Proportional editing reaches only the surface it is moving: a separate
//! part close by stays put unless asked, and masked vertices stay put.

use genos_meshkernel::select::{Falloff, Proportional};
use genos_meshkernel::{primitives, Mesh};

/// A ball with a small separate ball just in front of it, like an eyeball
/// under a socket; the front vertices of the big ball are selected.
fn socket_and_eye() -> (Mesh, Vec<u64>) {
    let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    let eye = primitives::uv_sphere(0.2, 12, 8).unwrap_or_default();
    let change = mesh.append(&eye);
    let added = change.added_vertices.clone();
    let _ = mesh.translate_vertices(&added, [0.0, 0.0, 1.1]);
    mesh.selection.vertices = mesh
        .model
        .vertices
        .iter()
        .filter(|(id, p)| !added.contains(id) && p[2] > 0.97)
        .map(|(id, _)| *id)
        .collect();
    (mesh, added)
}

fn prop(connected: bool) -> Proportional {
    Proportional {
        radius: 0.6,
        falloff: Falloff::Smooth,
        connected,
    }
}

#[test]
fn a_separate_part_is_left_alone_unless_asked() {
    let (mut mesh, eye) = socket_and_eye();
    let before: Vec<[f64; 3]> = eye.iter().map(|v| mesh.model.vertices[v]).collect();
    assert!(mesh
        .move_selection([0.0, 0.0, -0.1], Some(prop(true)))
        .is_ok());
    let after: Vec<[f64; 3]> = eye.iter().map(|v| mesh.model.vertices[v]).collect();
    assert_eq!(before, after, "the eye stayed put");
    let (mut loose, eye) = socket_and_eye();
    assert!(loose
        .move_selection([0.0, 0.0, -0.1], Some(prop(false)))
        .is_ok());
    let moved = eye.iter().any(|v| {
        let (a, b) = (loose.model.vertices[v], mesh.model.vertices[v]);
        (a[2] - b[2]).abs() > 1e-9
    });
    assert!(moved, "connected false reaches the eye");
}

#[test]
fn masked_vertices_are_held_against_the_falloff() {
    let (mut mesh, _) = socket_and_eye();
    let near: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(id, p)| !mesh.selection.vertices.contains(id) && p[2] > 0.9 && p[2] < 0.97)
        .map(|(id, _)| *id)
        .collect();
    assert_ne!(near.len(), 0);
    for v in &near {
        mesh.mask.insert(*v, 1.0);
    }
    let before: Vec<[f64; 3]> = near.iter().map(|v| mesh.model.vertices[v]).collect();
    assert!(mesh
        .move_selection([0.0, 0.0, -0.1], Some(prop(true)))
        .is_ok());
    let after: Vec<[f64; 3]> = near.iter().map(|v| mesh.model.vertices[v]).collect();
    assert_eq!(before, after);
}
