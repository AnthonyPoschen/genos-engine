//! Blender batch 1 on the selection: duplicate, separate, shrink/fatten,
//! smooth. Each fixture states the Blender result it matches.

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

fn pick_top(mesh: &mut Mesh) {
    let (v, e, f) = mesh.by_normal([0.0, 1.0, 0.0], 10.0);
    mesh.apply_selection(SetOp::Set, v, e, f);
}

#[test]
fn duplicate_copies_the_face_in_place_and_selects_the_copy() {
    let mut mesh = cube();
    pick_top(&mut mesh);
    let before = mesh.selection.faces.clone();
    assert!(mesh.duplicate_selection().is_ok());
    assert_eq!((mesh.model.vertices.len(), mesh.model.faces.len()), (12, 7));
    assert_eq!(mesh.selection.faces.len(), 1);
    assert!(mesh.selection.faces.is_disjoint(&before));
    assert!(mesh
        .selection
        .vertices
        .iter()
        .all(|v| near(mesh.model.vertices[v][1], 1.0)));
    // The copy is a loose open quad, as in Blender.
    assert_eq!(topology::check(&mesh.model).boundary_loops, 1);
}

#[test]
fn separate_moves_the_faces_into_their_own_part() {
    let mut mesh = cube();
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.add_part("body", None, &all, &[]).is_ok());
    pick_top(&mut mesh);
    assert!(mesh.separate_selection("lid", None).is_ok());
    assert_eq!(mesh.model.faces.len(), 6);
    let lid = mesh.part_vertices("lid", false).unwrap_or_default();
    let body = mesh.part_vertices("body", false).unwrap_or_default();
    assert_eq!(lid.len(), 4);
    assert!(
        lid.is_disjoint(&body),
        "the separated faces leave the old part"
    );
    assert_eq!(
        topology::check(&mesh.model).boundary_loops,
        2,
        "a hole in the body and the lid's edge"
    );
}

#[test]
fn shrink_fatten_moves_corners_along_their_normals() {
    let mut mesh = cube();
    let (v, e, f) = mesh.by_vertex(|_, _| true, false);
    mesh.apply_selection(SetOp::Set, v, e, f);
    assert!(mesh.shrink_fatten(0.1, None).is_ok());
    let expected = 1.0 + 0.1 / 3.0_f64.sqrt();
    assert!(mesh
        .model
        .vertices
        .values()
        .all(|p| p.iter().all(|c| near(c.abs(), expected))));
    assert!(mesh.shrink_fatten(-0.1, None).is_ok());
    assert!(mesh
        .model
        .vertices
        .values()
        .all(|p| p.iter().all(|c| near(c.abs(), 1.0))));
}

#[test]
fn smooth_pulls_a_spike_halfway_to_its_neighbours() {
    let mut mesh = primitives::grid(4.0, 4.0, 4, 4).unwrap_or_default();
    mesh.set_select_mode(Mode::Vertex);
    let (v, e, f) = mesh.by_vertex(|_, p| near(p[0], 0.0) && near(p[2], 0.0), false);
    mesh.apply_selection(SetOp::Set, v, e, f);
    assert!(mesh.move_selection([0.0, 1.0, 0.0], None).is_ok());
    assert!(mesh.smooth_selection(0.5, 1).is_ok());
    let centre = mesh
        .model
        .vertices
        .values()
        .find(|p| near(p[0], 0.0) && near(p[2], 0.0))
        .map_or(f64::NAN, |p| p[1]);
    assert!(near(centre, 0.5));
}

#[test]
fn smooth_leaves_open_boundary_vertices_alone() {
    let mut mesh = primitives::grid(2.0, 2.0, 2, 2).unwrap_or_default();
    let (v, e, f) = mesh.by_vertex(|_, _| true, false);
    mesh.apply_selection(SetOp::Set, v, e, f);
    let before = mesh.model.vertices.clone();
    assert!(mesh.smooth_selection(1.0, 5).is_ok());
    assert_eq!(
        before, mesh.model.vertices,
        "a flat grid's only inner vertex already sits at its neighbours' mean"
    );
}
