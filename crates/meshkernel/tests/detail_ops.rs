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

#[test]
fn a_loop_cut_vertex_joins_the_parts_that_hold_both_ends_of_its_edge() {
    let mut mesh = cube();
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let left: Vec<u64> = mesh.model.vertices.iter().filter(|(_, p)| p[0] < 0.0).map(|(id, _)| *id).collect();
    assert!(mesh.add_part("whole", None, &all, &[]).is_ok());
    assert!(mesh.add_part("left", None, &left, &[]).is_ok());
    let edge = mesh.all_edges().into_iter().find(|e| {
        let (a, b) = (mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]);
        !near(a[1], b[1])
    });
    mesh.set_select_mode(Mode::Edge);
    mesh.apply_selection(SetOp::Set, BTreeSet::new(), edge.into_iter().collect(), BTreeSet::new());
    assert!(mesh.loop_cuts(2).is_ok());
    let whole = mesh.part_vertices("whole", false).unwrap_or_default();
    assert_eq!(whole.len(), mesh.model.vertices.len(), "every cut vertex is on an edge of the whole cube");
    let left_now = mesh.part_vertices("left", false).unwrap_or_default();
    assert_eq!(left_now.len(), 4 + 2 * 2, "two cuts on each of the two left vertical edges");
    assert!(left_now.iter().all(|v| mesh.model.vertices[v][0] < 0.0), "no vertex off the left side joins it");
}

fn select_edge(mesh: &mut Mesh, find: impl Fn([f64; 3], [f64; 3]) -> bool) {
    let edge = mesh.all_edges().into_iter().find(|e| find(mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]));
    mesh.set_select_mode(Mode::Edge);
    mesh.apply_selection(SetOp::Set, BTreeSet::new(), edge.into_iter().collect(), BTreeSet::new());
}

#[test]
fn an_offset_loop_cut_holds_an_edge_between_two_support_loops() {
    let mut mesh = primitives::grid(1.0, 1.0, 10, 10).unwrap_or_default();
    // an interior edge along x, on the line z = 0.1
    select_edge(&mut mesh, |a, b| near(a[2], 0.1) && near(b[2], 0.1) && (a[0] - b[0]).abs() > 0.05 && a[0].abs() < 0.2);
    assert!(mesh.offset_loop_cut(0.2, false).is_ok());
    assert_eq!(mesh.model.vertices.len(), 121 + 22, "two loops of eleven");
    let mut heights: Vec<f64> = mesh.selection.vertices.iter().map(|v| mesh.model.vertices[v][2] - 0.1).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    assert_eq!(heights.len(), 2, "two lines: {heights:?}");
    let below = heights;
    assert!(below.iter().all(|d| (d.abs() - 0.02).abs() < 1e-6), "0.02 each side: {below:?}");
    assert!(below[0] * below[1] < 0.0, "one each side");
}

#[test]
fn an_offset_in_world_units_and_a_border_edge_give_what_room_there_is() {
    let mut mesh = primitives::grid(1.0, 1.0, 10, 10).unwrap_or_default();
    select_edge(&mut mesh, |a, b| near(a[2], 0.5) && near(b[2], 0.5) && (a[0] - b[0]).abs() > 0.05);
    assert!(mesh.offset_loop_cut(0.03, true).is_ok());
    assert_eq!(mesh.model.vertices.len(), 121 + 11, "one loop on the border side only");
    let z: Vec<f64> = mesh.selection.vertices.iter().map(|v| mesh.model.vertices[v][2]).collect();
    assert!(z.iter().all(|z| (z - 0.47).abs() < 1e-6), "{z:?}");
}

#[test]
fn a_bad_offset_or_selection_is_refused_and_leaves_the_mesh() {
    let mut mesh = primitives::grid(1.0, 1.0, 4, 4).unwrap_or_default();
    select_edge(&mut mesh, |a, b| near(a[2], 0.0) && near(b[2], 0.0));
    let before = mesh.model.vertices.len();
    assert!(mesh.offset_loop_cut(0.0, false).is_err());
    assert!(mesh.offset_loop_cut(0.7, false).is_err());
    mesh.apply_selection(SetOp::Set, BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    assert!(mesh.offset_loop_cut(0.2, false).is_err(), "no edge selected");
    assert_eq!(mesh.model.vertices.len(), before);
}
