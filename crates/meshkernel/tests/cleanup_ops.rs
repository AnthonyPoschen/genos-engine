//! Blender batch 3, cleanup on the selection, each fixture against what
//! Blender does with the same selection.

use std::collections::BTreeSet;

use genos_meshcheck::topology;
use genos_meshkernel::primitives;
use genos_meshkernel::select::{Mode, SetOp};
use genos_meshkernel::Mesh;

fn cube() -> Mesh {
    primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn closed(mesh: &Mesh) -> bool {
    let t = topology::check(&mesh.model);
    t.boundary_edges == 0 && t.non_manifold_edges.is_empty() && t.inconsistent_winding.is_empty()
}

fn pick(mesh: &mut Mesh, keep: impl Fn([f64; 3]) -> bool, centre: bool) {
    let (v, e, f) = mesh.by_vertex(|_, p| keep(p), centre);
    mesh.apply_selection(SetOp::Set, v, e, f);
}

#[test]
fn merge_at_centre_collapses_the_top_into_a_point() {
    let mut mesh = cube();
    mesh.set_select_mode(Mode::Vertex);
    pick(&mut mesh, |p| p[1] > 0.5, false);
    assert!(mesh.merge_at_centre().is_ok());
    assert_eq!(mesh.model.vertices.len(), 5, "a square pyramid");
    assert_eq!(mesh.model.faces.len(), 5);
    assert!(mesh
        .model
        .vertices
        .values()
        .any(|p| near(p[0], 0.0) && near(p[1], 1.0) && near(p[2], 0.0)));
    assert!(closed(&mesh));
}

#[test]
fn dissolve_faces_joins_a_grid_into_one_face() {
    let mut mesh = primitives::grid(2.0, 2.0, 2, 2).unwrap_or_default();
    pick(&mut mesh, |_| true, false);
    assert!(mesh.dissolve_faces().is_ok());
    assert_eq!(mesh.model.faces.len(), 1);
    assert_eq!(
        mesh.model.faces.values().next().map_or(0, Vec::len),
        8,
        "the outline keeps its edge midpoints"
    );
    assert_eq!(mesh.model.vertices.len(), 8, "the centre vertex is gone");
}

#[test]
fn dissolve_edges_merges_the_faces_either_side() {
    let mut mesh = cube();
    let edge = mesh.all_edges().into_iter().find(|e| {
        let (a, b) = (mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]);
        near(a[1], 1.0) && near(b[1], 1.0) && near(a[0], 1.0) && near(b[0], 1.0)
    });
    mesh.set_select_mode(Mode::Edge);
    mesh.apply_selection(
        SetOp::Set,
        BTreeSet::new(),
        edge.into_iter().collect(),
        BTreeSet::new(),
    );
    assert!(mesh.dissolve_edges().is_ok());
    assert_eq!(mesh.model.faces.len(), 5);
    assert!(mesh.model.faces.values().any(|c| c.len() == 6));
    assert!(closed(&mesh));
}

#[test]
fn recalculate_outside_fixes_flipped_faces() {
    let mut mesh = cube();
    let some: Vec<u64> = mesh.model.faces.keys().copied().take(2).collect();
    assert!(mesh.flip_faces(&some).is_ok());
    assert!(!closed(&mesh));
    let flipped = mesh.recalculate_normals();
    assert_eq!(flipped.len(), 2);
    assert!(closed(&mesh));
    let all: Vec<u64> = mesh.model.faces.keys().copied().collect();
    assert!(mesh.flip_faces(&all).is_ok());
    assert_eq!(mesh.recalculate_normals().len(), 6, "inside out turns back");
}

#[test]
fn triangulate_then_tris_to_quads_round_trips_the_cube() {
    let mut mesh = cube();
    pick(&mut mesh, |_| true, false);
    assert!(mesh.triangulate_selection().is_ok());
    assert_eq!(mesh.model.faces.len(), 12);
    assert!(closed(&mesh));
    pick(&mut mesh, |_| true, false);
    assert!(mesh.tris_to_quads(40.0).is_ok());
    assert_eq!(mesh.model.faces.len(), 6);
    assert!(mesh.model.faces.values().all(|c| c.len() == 4));
    assert!(closed(&mesh));
}

#[test]
fn non_manifold_finds_the_rim_of_a_hole() {
    let mut mesh = cube();
    pick(&mut mesh, |p| p[1] > 0.5, true);
    let top: Vec<u64> = mesh.selection.faces.iter().copied().collect();
    assert!(mesh.delete_faces(&top).is_ok());
    assert_eq!(mesh.non_manifold_edges().len(), 4);
}

#[test]
fn shortest_path_walks_the_grid_edge() {
    let mesh = primitives::grid(4.0, 4.0, 4, 4).unwrap_or_default();
    let at = |x: f64, z: f64| {
        mesh.model
            .vertices
            .iter()
            .find(|(_, p)| near(p[0], x) && near(p[2], z))
            .map_or(0, |(id, _)| *id)
    };
    let path = mesh
        .shortest_path(at(-2.0, -2.0), at(2.0, -2.0))
        .unwrap_or_default();
    assert_eq!(path.len(), 5);
    assert!(path.iter().all(|v| near(mesh.model.vertices[v][2], -2.0)));
}
