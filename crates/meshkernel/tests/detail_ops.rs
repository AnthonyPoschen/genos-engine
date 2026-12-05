//! Blender batch 4, detail on the selection, against Blender's results.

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

fn pick_all(mesh: &mut Mesh) {
    let (v, e, f) = mesh.by_vertex(|_, _| true, false);
    mesh.apply_selection(SetOp::Set, v, e, f);
}

/// A cube with a loop cut at x = 0, so the top is two faces.
fn split_cube() -> Mesh {
    let mut mesh = cube();
    let edge = mesh.all_edges().into_iter().find(|e| {
        let (a, b) = (mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]);
        !near(a[0], b[0])
    });
    assert!(mesh.loop_cut(edge.unwrap_or_default(), 0.5).is_ok());
    mesh
}

fn pick_top(mesh: &mut Mesh) {
    let (v, e, f) = mesh.by_vertex(|_, p| p[1] > 0.9, true);
    mesh.apply_selection(SetOp::Set, v, e, f);
}

#[test]
fn bisect_cuts_the_sides_and_selects_the_cut() {
    let mut mesh = cube();
    pick_all(&mut mesh);
    assert!(mesh
        .bisect_selection([0.0, 0.0, 0.0], [0.0, 1.0, 0.0])
        .is_ok());
    assert_eq!(
        (mesh.model.vertices.len(), mesh.model.faces.len()),
        (12, 10)
    );
    assert_eq!(mesh.selection.edges.len(), 4);
    assert!(mesh
        .selection
        .vertices
        .iter()
        .all(|v| near(mesh.model.vertices[v][1], 0.0)));
    assert!(closed(&mesh));
}

#[test]
fn region_inset_moves_the_outline_in_as_one() {
    let mut mesh = split_cube();
    pick_top(&mut mesh);
    assert_eq!(mesh.selection.faces.len(), 2);
    assert!(mesh.inset_region(0.2).is_ok());
    let (lo, hi) = mesh.inspect_selection().bounds.unwrap_or_default();
    assert!(near(lo[0], -0.8) && near(hi[0], 0.8) && near(lo[2], -0.8) && near(hi[2], 0.8));
    assert!(near(lo[1], 1.0) && near(hi[1], 1.0));
    assert!(closed(&mesh));
}

#[test]
fn individual_extrude_gives_each_face_its_own_walls() {
    let mut mesh = split_cube();
    pick_top(&mut mesh);
    assert!(mesh.extrude_individual(0.5).is_ok());
    assert_eq!(mesh.model.faces.len(), 10 + 8);
    let (lo, hi) = mesh.inspect_selection().bounds.unwrap_or_default();
    assert!(near(lo[1], 1.5) && near(hi[1], 1.5));
    assert!(closed(&mesh));
}

#[test]
fn three_loop_cuts_space_evenly() {
    let mut mesh = cube();
    let edge = mesh.all_edges().into_iter().find(|e| {
        let (a, b) = (mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]);
        !near(a[1], b[1])
    });
    mesh.set_select_mode(Mode::Edge);
    mesh.apply_selection(
        SetOp::Set,
        BTreeSet::new(),
        edge.into_iter().collect(),
        BTreeSet::new(),
    );
    assert!(mesh.loop_cuts(3).is_ok());
    assert_eq!(mesh.model.vertices.len(), 8 + 12);
    for level in [-0.5, 0.0, 0.5] {
        let on = mesh
            .selection
            .vertices
            .iter()
            .filter(|v| near(mesh.model.vertices[*v][1], level))
            .count();
        assert_eq!(on, 4, "a loop of four at y = {level}");
    }
    assert_eq!(mesh.selection.vertices.len(), 12);
    assert!(closed(&mesh));
}
