//! Selection fixtures, each checked against what Blender does with the same
//! selection and operator.

mod common;

use std::collections::BTreeSet;

use genos_json::{parse, Value};
use genos_meshcheck::topology;
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::primitives;
use genos_meshkernel::select::{Falloff, Mode, Pivot, Proportional, SetOp};
use genos_meshkernel::Mesh;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn cube() -> Mesh {
    primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default()
}

fn grid4() -> Mesh {
    primitives::grid(4.0, 4.0, 4, 4).unwrap_or_default()
}

fn closed(mesh: &Mesh) -> bool {
    let t = topology::check(&mesh.model);
    t.boundary_edges == 0 && t.non_manifold_edges.is_empty() && t.inconsistent_winding.is_empty()
}

fn pick_normal(mesh: &mut Mesh, direction: [f64; 3]) {
    let (v, e, f) = mesh.by_normal(direction, 10.0);
    mesh.apply_selection(SetOp::Set, v, e, f);
}

fn pick_box(mesh: &mut Mesh, min: [f64; 3], max: [f64; 3]) {
    let (v, e, f) = mesh.by_vertex(
        |_, p| (0..3).all(|k| p[k] >= min[k] && p[k] <= max[k]),
        true,
    );
    mesh.apply_selection(SetOp::Set, v, e, f);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn top_face_by_normal_inspects_like_blender() {
    let mut mesh = cube();
    pick_normal(&mut mesh, [0.0, 1.0, 0.0]);
    let i = mesh.inspect_selection();
    assert_eq!((i.faces, i.vertices, i.edges), (1, 4, 4));
    assert_eq!((i.components, i.boundary_edges), (1, 4));
    assert!(near(i.centroid[1], 1.0) && near(i.normal[1], 1.0));
}

#[test]
fn vertex_selection_flushes_to_faces_and_converts_modes() {
    let mut mesh = cube();
    mesh.set_select_mode(Mode::Vertex);
    pick_box(&mut mesh, [-9.0, 0.5, -9.0], [9.0, 9.0, 9.0]);
    assert_eq!(mesh.selection.vertices.len(), 4);
    assert_eq!(
        mesh.selection.faces.len(),
        1,
        "four top corners flush to the top face"
    );
    mesh.set_select_mode(Mode::Face);
    assert_eq!(mesh.selection.faces.len(), 1);
    // Blender: one vertex to face mode selects nothing.
    mesh.set_select_mode(Mode::Vertex);
    let one: BTreeSet<u64> = mesh.selection.vertices.iter().take(1).copied().collect();
    mesh.apply_selection(SetOp::Set, one, BTreeSet::new(), BTreeSet::new());
    mesh.set_select_mode(Mode::Face);
    assert!(mesh.selection.faces.is_empty());
}

#[test]
fn set_operations_union_subtract_intersect() {
    let mut mesh = cube();
    pick_normal(&mut mesh, [0.0, 1.0, 0.0]);
    let (v, e, f) = mesh.by_normal([1.0, 0.0, 0.0], 10.0);
    mesh.apply_selection(SetOp::Add, v.clone(), e.clone(), f.clone());
    assert_eq!(mesh.selection.faces.len(), 2);
    mesh.apply_selection(SetOp::Subtract, v.clone(), e.clone(), f.clone());
    assert_eq!(mesh.selection.faces.len(), 1);
    mesh.apply_selection(SetOp::Intersect, v, e, f);
    assert!(mesh.selection.faces.is_empty());
}

#[test]
fn edge_loop_and_ring_on_a_grid_span_the_row_and_column() {
    let mesh = grid4();
    // An interior edge along x at z = 0: the middle row.
    let edge = mesh.all_edges().into_iter().find(|e| {
        let (a, b) = (mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]);
        near(a[2], 0.0) && near(b[2], 0.0) && near(f64::midpoint(a[0], b[0]), -0.5)
    });
    let edge = edge.unwrap_or_default();
    let lp = mesh.edge_loop(edge).unwrap_or_default();
    assert_eq!(
        lp.len(),
        4,
        "the loop runs the whole row, boundary to boundary"
    );
    let (ring, faces) = mesh.edge_ring(edge).unwrap_or_default();
    assert_eq!(
        (ring.len(), faces.len()),
        (5, 4),
        "the ring crosses the column"
    );
}

#[test]
fn grow_then_shrink_returns_the_single_face() {
    // Away from the mesh edge: Blender's Select Less does not eat the boundary.
    let mut mesh = primitives::grid(6.0, 6.0, 6, 6).unwrap_or_default();
    pick_box(&mut mesh, [0.1, -1.0, 0.1], [0.9, 1.0, 0.9]);
    assert_eq!(mesh.selection.faces.len(), 1);
    mesh.grow_selection();
    assert_eq!(
        mesh.selection.faces.len(),
        9,
        "Blender grows a face to its vertex neighbours"
    );
    mesh.shrink_selection();
    assert_eq!(mesh.selection.faces.len(), 1);
}

#[test]
fn extrude_keeps_the_cap_selected_and_the_shell_closed() {
    let mut mesh = cube();
    pick_normal(&mut mesh, [0.0, 1.0, 0.0]);
    assert!(mesh.extrude_selection(1.0, None).is_ok());
    assert_eq!(mesh.model.faces.len(), 10);
    let i = mesh.inspect_selection();
    assert_eq!(i.faces, 1);
    assert!(near(i.centroid[1], 2.0));
    assert!(closed(&mesh));
    assert!(mesh.extrude_selection(0.0, Some([0.5, 0.5, 0.0])).is_ok());
    let i = mesh.inspect_selection();
    assert!(near(i.centroid[0], 0.5) && near(i.centroid[1], 2.5));
    assert!(closed(&mesh));
}

#[test]
fn stepped_extrude_tapers_each_joint() {
    let mut mesh = cube();
    pick_normal(&mut mesh, [1.0, 0.0, 0.0]);
    assert!(mesh.extrude_steps([3.0, 0.0, 0.0], 3, 0.5).is_ok());
    assert_eq!(mesh.model.faces.len(), 6 + 12);
    let i = mesh.inspect_selection();
    let (lo, hi) = i.bounds.unwrap_or_default();
    assert!(near(i.centroid[0], 4.0));
    assert!(
        near(hi[1] - lo[1], 2.0 * 0.125),
        "three steps at half scale"
    );
    assert!(closed(&mesh));
}

#[test]
fn loop_cut_on_the_selected_edge_selects_the_new_loop() {
    let mut mesh = cube();
    mesh.set_select_mode(Mode::Edge);
    let edge = mesh.all_edges().into_iter().find(|e| {
        let (a, b) = (mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]);
        !near(a[1], b[1])
    });
    let edge = edge.unwrap_or_default();
    mesh.apply_selection(
        SetOp::Set,
        BTreeSet::new(),
        BTreeSet::from([edge]),
        BTreeSet::new(),
    );
    assert!(mesh.loop_cut_selection(0.5).is_ok());
    assert_eq!(mesh.model.vertices.len(), 12);
    assert_eq!(
        (mesh.selection.vertices.len(), mesh.selection.edges.len()),
        (4, 4)
    );
    assert!(mesh
        .selection
        .vertices
        .iter()
        .all(|v| near(mesh.model.vertices[v][1], 0.0)));
    assert!(closed(&mesh));
}

#[test]
fn proportional_move_falls_off_with_distance() {
    let mut mesh = grid4();
    mesh.set_select_mode(Mode::Vertex);
    pick_box(&mut mesh, [-0.1, -1.0, -0.1], [0.1, 1.0, 0.1]);
    assert_eq!(mesh.selection.vertices.len(), 1);
    let prop = Proportional {
        radius: 2.0,
        falloff: Falloff::Linear,
        connected: true,
    };
    assert!(mesh.move_selection([0.0, 1.0, 0.0], Some(prop)).is_ok());
    let height = |x: f64, z: f64| {
        mesh.model
            .vertices
            .values()
            .find(|p| near(p[0], x) && near(p[2], z))
            .map_or(f64::NAN, |p| p[1])
    };
    assert!(near(height(0.0, 0.0), 1.0));
    assert!(near(height(1.0, 0.0), 0.5));
    assert!(near(height(2.0, 0.0), 0.0));
}

#[test]
fn rotate_and_scale_about_the_pivot() {
    let mut mesh = cube();
    pick_normal(&mut mesh, [0.0, 1.0, 0.0]);
    assert!(mesh
        .rotate_selection([0.0, 1.0, 0.0], 45.0, Pivot::Median, None)
        .is_ok());
    let i = mesh.inspect_selection();
    assert!(near(i.centroid[1], 1.0) && near(i.centroid[0], 0.0));
    let (lo, hi) = i.bounds.unwrap_or_default();
    assert!(near(hi[0] - lo[0], 2.0 * 2.0_f64.sqrt()));
    assert!(mesh
        .scale_selection([0.5, 1.0, 0.5], Pivot::Point([0.0, 1.0, 0.0]), None)
        .is_ok());
    let (lo, hi) = mesh.inspect_selection().bounds.unwrap_or_default();
    assert!(near(hi[0] - lo[0], 2.0_f64.sqrt()));
}

#[test]
fn fill_closes_a_hole_facing_out() {
    let mut mesh = cube();
    pick_normal(&mut mesh, [0.0, 1.0, 0.0]);
    assert!(mesh.delete_selection().is_ok());
    let (v, e, f) = mesh.by_vertex(|_, _| true, false);
    mesh.apply_selection(SetOp::Set, v, e, f);
    mesh.set_select_mode(Mode::Edge);
    assert!(mesh.fill_selection().is_ok());
    assert!(closed(&mesh));
    assert!(near(mesh.inspect_selection().normal[1], 1.0));
}

#[test]
fn loop_bridge_joins_two_open_boxes_into_one_shell() {
    let mut mesh = cube();
    let mut upper = cube();
    let moved: Vec<u64> = upper.model.vertices.keys().copied().collect();
    assert!(upper.translate_vertices(&moved, [0.0, 4.0, 0.0]).is_ok());
    mesh.append(&upper);
    pick_box(&mut mesh, [-9.0, 0.9, -9.0], [9.0, 1.1, 9.0]);
    let lower_top = mesh.selection.faces.clone();
    pick_box(&mut mesh, [-9.0, 2.9, -9.0], [9.0, 3.1, 9.0]);
    let upper_bottom = mesh.selection.faces.clone();
    mesh.apply_selection(
        SetOp::Set,
        BTreeSet::new(),
        BTreeSet::new(),
        lower_top.union(&upper_bottom).copied().collect(),
    );
    assert!(mesh.delete_selection().is_ok());
    mesh.set_select_mode(Mode::Vertex);
    pick_box(&mut mesh, [-9.0, 0.9, -9.0], [9.0, 3.1, 9.0]);
    assert!(mesh.loop_bridge(1).is_ok());
    assert_eq!(mesh.model.faces.len(), 14);
    assert!(closed(&mesh));
}

#[test]
fn symmetrize_copies_the_kept_side() {
    let mut mesh = cube();
    let edge = mesh.all_edges().into_iter().find(|e| {
        let (a, b) = (mesh.model.vertices[&e[0]], mesh.model.vertices[&e[1]]);
        !near(a[0], b[0])
    });
    let edge = edge.unwrap_or_default();
    assert!(mesh.loop_cut(edge, 0.5).is_ok());
    mesh.set_select_mode(Mode::Vertex);
    pick_box(&mut mesh, [0.9, 0.9, -9.0], [9.0, 9.0, 9.0]);
    assert!(mesh.move_selection([0.0, 0.5, 0.0], None).is_ok());
    assert!(mesh.symmetrize(0, true, 1e-6).is_ok());
    assert!(closed(&mesh));
    let high = mesh
        .model
        .vertices
        .values()
        .filter(|p| near(p[1], 1.5))
        .count();
    assert_eq!(high, 4, "the raised +x corners now exist on -x too");
}

#[test]
fn the_document_journals_selection_and_writes_a_png() {
    let mut docs = Documents::new();
    let mesh = starting_mesh(&json(r#"{"primitive":{"kind":"cuboid","size":[2,2,2]}}"#))
        .unwrap_or_default();
    assert!(docs.open("m", mesh).is_ok());
    let run = |docs: &mut Documents, c: &str| docs.execute("m", "agent", &json(c), None);
    assert!(run(
        &mut docs,
        r#"{"command":"select","by":"normal","direction":[0,1,0],"angle":10}"#
    )
    .is_ok());
    assert!(run(&mut docs, r#"{"command":"select_extrude","distance":1}"#).is_ok());
    let path = common::unique_temp_dir().join("genos-select-test.png");
    let command = format!(
        r#"{{"command":"selection_inspect","png":"{}"}}"#,
        path.display()
    );
    let reply = run(&mut docs, &command).unwrap_or(Value::Null);
    assert_eq!(reply.get("faces").and_then(Value::as_u64), Some(1));
    let bytes = std::fs::read(&path).unwrap_or_default();
    assert_eq!(&bytes[..8.min(bytes.len())], b"\x89PNG\r\n\x1a\n");
    assert!(docs.undo("m", "agent").is_ok());
    let reply = run(&mut docs, r#"{"command":"selection_inspect"}"#).unwrap_or(Value::Null);
    assert_eq!(
        reply.get("faces").and_then(Value::as_u64),
        Some(1),
        "undo keeps the selection it had"
    );
}

#[test]
fn the_same_calls_give_the_same_mesh() {
    let build = || {
        let mut mesh = cube();
        pick_normal(&mut mesh, [1.0, 0.0, 0.0]);
        mesh.extrude_steps([2.0, 0.0, 0.0], 2, 0.8).ok();
        mesh.grow_selection();
        mesh.rotate_selection(
            [0.0, 0.0, 1.0],
            20.0,
            Pivot::Bounds,
            Some(Proportional {
                radius: 1.0,
                falloff: Falloff::Smooth,
                connected: true,
            }),
        )
        .ok();
        mesh
    };
    assert_eq!(build(), build());
}
