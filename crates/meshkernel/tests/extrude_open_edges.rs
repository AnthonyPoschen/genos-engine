//! Extruding an open boundary ring directly (no cap face): a neck grown from
//! the skull-base rim. The new quads are wound like their neighbours, the
//! rim moves to the new ring, and an edge that is not on a boundary is
//! refused so a closed surface is never torn.

#![allow(clippy::panic, reason = "a test whose extrude fails has nothing to assert")]

use std::collections::BTreeMap;

use genos_meshkernel::{primitives, Mesh};

/// A 16-sided open tube of radius 0.05 and height 0.1 (its caps removed).
fn tube() -> Mesh {
    let mut mesh = primitives::cylinder(0.05, 0.1, 16).unwrap_or_default();
    let caps: Vec<u64> = mesh.model.faces.iter().filter(|(_, f)| f.len() > 4).map(|(id, _)| *id).collect();
    for id in caps {
        mesh.model.faces.remove(&id);
    }
    mesh
}

/// Directed edge uses: a consistently wound manifold uses each directed
/// edge at most once.
fn directed(mesh: &Mesh) -> BTreeMap<[u64; 2], usize> {
    let mut uses = BTreeMap::new();
    for f in mesh.model.faces.values() {
        for (i, &a) in f.iter().enumerate() {
            *uses.entry([a, f[(i + 1) % f.len()]]).or_insert(0) += 1;
        }
    }
    uses
}

fn select_bottom_rim(mesh: &mut Mesh) {
    mesh.selection.edges = mesh.boundary_edges().into_iter().filter(|e| mesh.model.vertices[&e[0]][1] < 0.0 && mesh.model.vertices[&e[1]][1] < 0.0).collect();
    mesh.selection.vertices = mesh.selection.edges.iter().flat_map(|e| [e[0], e[1]]).collect();
}

#[test]
fn an_open_ring_extrudes_into_a_wound_tube_with_a_new_rim() {
    let mut mesh = tube();
    let faces = mesh.model.faces.len();
    select_bottom_rim(&mut mesh);
    let change = mesh.extrude_selection(0.0, Some([0.0, -0.1, 0.0])).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(change.added_faces.len(), 16);
    assert_eq!(change.added_vertices.len(), 16);
    assert_eq!(mesh.model.faces.len(), faces + 16);
    assert!(directed(&mesh).values().all(|n| *n == 1), "every directed edge used once: the new quads are wound like the tube");
    assert_eq!(mesh.boundary_edges().len(), 32, "still two open rims");
    let rim_y: Vec<f64> = mesh.selection.vertices.iter().map(|v| mesh.model.vertices[v][1]).collect();
    assert_eq!(rim_y.len(), 16);
    assert!(rim_y.iter().all(|y| (y + 0.15).abs() < 1e-9), "the selection is the new rim at -0.15: {rim_y:?}");
}

#[test]
fn steps_and_taper_work_on_an_open_ring() {
    let mut mesh = tube();
    select_bottom_rim(&mut mesh);
    let change = mesh.extrude_steps([0.0, -0.09, 0.0], 3, 0.9).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(change.added_faces.len(), 48);
    let r: f64 = mesh.selection.vertices.iter().map(|v| mesh.model.vertices[v][0].hypot(mesh.model.vertices[v][2])).sum::<f64>() / 16.0;
    assert!((r - 0.05 * 0.9_f64.powi(3)).abs() < 1e-6, "tapered rim radius {r}");
    assert!(directed(&mesh).values().all(|n| *n == 1));
}

#[test]
fn an_inner_edge_is_refused_and_nothing_changes() {
    let mut mesh = primitives::uv_sphere(1.0, 8, 6).unwrap_or_default();
    let before = mesh.clone();
    let edge = {
        let f = mesh.model.faces.values().next().cloned().unwrap_or_default();
        if f[0] < f[1] { [f[0], f[1]] } else { [f[1], f[0]] }
    };
    mesh.selection.edges = std::iter::once(edge).collect();
    let got = mesh.extrude_selection(0.0, Some([0.0, 1.0, 0.0]));
    assert!(got.as_ref().is_err_and(|e| e.contains("not an open boundary edge")), "{got:?}");
    assert_eq!(mesh.model, before.model);
}

#[test]
fn an_edge_extrude_without_a_direction_goes_along_the_averaged_normal() {
    // A flat grid's outer rim: every bordering face has the same normal.
    let mut mesh = primitives::grid(1.0, 1.0, 4, 4).unwrap_or_default();
    mesh.selection.edges = mesh.boundary_edges().into_iter().collect();
    mesh.selection.vertices = mesh.selection.edges.iter().flat_map(|e| [e[0], e[1]]).collect();
    let rim = mesh.selection.edges.len();
    let change = mesh.extrude_selection(0.1, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(change.added_faces.len(), rim);
    let lifted: Vec<f64> = mesh.selection.vertices.iter().map(|v| mesh.model.vertices[v][1].abs()).collect();
    assert!(lifted.iter().all(|y| (y - 0.1).abs() < 1e-9), "the new rim is 0.1 along the normal: {lifted:?}");
}

#[test]
fn a_zero_length_edge_extrude_needs_no_direction() {
    let mut mesh = tube();
    select_bottom_rim(&mut mesh);
    let before: Vec<[f64; 3]> = mesh.model.vertices.values().copied().collect();
    let change = mesh.extrude_selection(0.0, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(change.added_faces.len(), 16);
    for v in &change.added_vertices {
        assert!(before.contains(&mesh.model.vertices[v]), "a zero-length extrude copies the rim in place");
    }
}

#[test]
fn a_ring_round_a_tube_has_no_default_direction_for_a_real_distance() {
    let mut mesh = tube();
    select_bottom_rim(&mut mesh);
    let got = mesh.extrude_selection(0.02, None);
    assert!(got.as_ref().is_err_and(|e| e.contains("give a direction")), "{got:?}");
}
