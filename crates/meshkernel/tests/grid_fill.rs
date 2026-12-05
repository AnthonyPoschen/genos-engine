#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::cast_precision_loss,
    clippy::as_conversions,
    clippy::many_single_char_names,
    clippy::bool_to_int_with_if,
    reason = "a fixture that cannot be built has nothing to assert, and the geometry reads as maths"
)]
//! Grid fill: a hole closes with a quad grid, wound with its neighbours.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshkernel::grid_fill::GridFill;
use genos_meshkernel::{primitives, Mesh};

fn key(a: u64, b: u64) -> [u64; 2] {
    [a.min(b), a.max(b)]
}

fn edge_uses(mesh: &Mesh) -> BTreeMap<[u64; 2], usize> {
    let mut uses = BTreeMap::new();
    for c in mesh.model.faces.values() {
        for i in 0..c.len() {
            *uses.entry(key(c[i], c[(i + 1) % c.len()])).or_insert(0) += 1;
        }
    }
    uses
}

/// Delete the faces whose centroid passes `cut`, and select the rim left.
fn open_hole(mesh: &mut Mesh, cut: impl Fn([f64; 3]) -> bool) {
    let gone: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| cut(centroid(mesh, c)))
        .map(|(id, _)| *id)
        .collect();
    assert!(!gone.is_empty(), "the cut removed nothing");
    mesh.delete_faces(&gone).expect("delete");
    mesh.selection.edges = edge_uses(mesh)
        .into_iter()
        .filter(|(_, n)| *n == 1)
        .map(|(k, _)| k)
        .collect();
}

fn centroid(mesh: &Mesh, c: &[u64]) -> [f64; 3] {
    let mut s = [0.0; 3];
    for v in c {
        let p = mesh.model.vertices[v];
        s = [s[0] + p[0], s[1] + p[1], s[2] + p[2]];
    }
    let n = c.len() as f64;
    [s[0] / n, s[1] / n, s[2] / n]
}

fn normal(mesh: &Mesh, c: &[u64]) -> [f64; 3] {
    let mut n = [0.0; 3];
    for i in 0..c.len() {
        let (p, q) = (
            mesh.model.vertices[&c[i]],
            mesh.model.vertices[&c[(i + 1) % c.len()]],
        );
        n[0] += (p[1] - q[1]) * (p[2] + q[2]);
        n[1] += (p[2] - q[2]) * (p[0] + q[0]);
        n[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    n
}

/// Closed, one winding, and no corner of 170 degrees or more in the new faces.
fn faults(mesh: &Mesh, new: &[u64]) -> Vec<String> {
    let mut out = Vec::new();
    if !edge_uses(mesh).values().all(|n| *n == 2) {
        out.push("not closed".to_string());
    }
    let mut directed = BTreeSet::new();
    for c in mesh.model.faces.values() {
        for i in 0..c.len() {
            if !directed.insert((c[i], c[(i + 1) % c.len()])) {
                out.push("winding disagrees".to_string());
            }
        }
    }
    for f in new {
        let c = &mesh.model.faces[f];
        if c.len() != 4 {
            out.push(format!("face {f} has {} corners", c.len()));
        }
        for i in 0..c.len() {
            let (a, p, b) = (
                mesh.model.vertices[&c[(i + c.len() - 1) % c.len()]],
                mesh.model.vertices[&c[i]],
                mesh.model.vertices[&c[(i + 1) % c.len()]],
            );
            let u = [a[0] - p[0], a[1] - p[1], a[2] - p[2]];
            let v = [b[0] - p[0], b[1] - p[1], b[2] - p[2]];
            let d = (u[0] * v[0] + u[1] * v[1] + u[2] * v[2])
                / ((u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt()
                    * (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
                .max(1e-18);
            if d < -0.985 {
                out.push("a corner of 170 degrees or more".to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[test]
fn a_cylinder_top_closes_as_a_flat_outward_quad_grid() {
    let mut mesh = primitives::cylinder(0.5, 1.0, 16).expect("cylinder");
    open_hole(&mut mesh, |c| c[1] > 0.49);
    let change = mesh.grid_fill_selection(GridFill::default()).expect("fill");
    assert_eq!(
        change.added_faces.len(),
        16,
        "16 rim edges give a 4 x 4 grid"
    );
    assert_eq!(
        change.added_vertices.len(),
        9,
        "a 4 x 4 grid has 3 x 3 inside points"
    );
    assert_eq!(faults(&mesh, &change.added_faces), Vec::<String>::new());
    for v in &change.added_vertices {
        assert!(
            (mesh.model.vertices[v][1] - 0.5).abs() < 1e-9,
            "a flat rim gives a flat grid"
        );
    }
    for f in &change.added_faces {
        assert!(
            normal(&mesh, &mesh.model.faces[f])[1] > 0.0,
            "the cap faces outward (+y)"
        );
    }
}

#[test]
fn span_and_offset_are_honoured() {
    let mut mesh = primitives::cylinder(0.5, 1.0, 16).expect("cylinder");
    open_hole(&mut mesh, |c| c[1] > 0.49);
    let change = mesh
        .grid_fill_selection(GridFill {
            span: Some(2),
            offset: Some(3),
            smooth: 2,
        })
        .expect("fill");
    assert_eq!(change.added_faces.len(), 12, "span 2 on 16 gives 2 x 6");
    assert_eq!(faults(&mesh, &change.added_faces), Vec::<String>::new());
    let mut bad = primitives::cylinder(0.5, 1.0, 16).expect("cylinder");
    open_hole(&mut bad, |c| c[1] > 0.49);
    let err = bad
        .grid_fill_selection(GridFill {
            span: Some(8),
            ..GridFill::default()
        })
        .unwrap_err();
    assert!(err.contains("span 8"), "{err}");
}

#[test]
fn an_odd_rim_is_refused_with_the_fix_named_and_nothing_changed() {
    let mut mesh = primitives::cylinder(0.5, 1.0, 15).expect("cylinder");
    open_hole(&mut mesh, |c| c[1] > 0.49);
    let before = (mesh.model.faces.len(), mesh.model.vertices.len());
    let err = mesh.grid_fill_selection(GridFill::default()).unwrap_err();
    assert!(
        err.contains("even") && err.contains("15") && err.contains("split one rim edge"),
        "{err}"
    );
    assert_eq!((mesh.model.faces.len(), mesh.model.vertices.len()), before);
}

#[test]
fn curved_holes_on_spheres_close_clean_and_face_out() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).expect("cube");
    for _ in 0..2 {
        cube.selection.faces = cube.model.faces.keys().copied().collect();
        cube.subdivide_selection().expect("subdivide");
    }
    for p in cube.model.vertices.values_mut() {
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        *p = [p[0] / r * 0.5, p[1] / r * 0.5, p[2] / r * 0.5];
    }
    let uv = primitives::uv_sphere(0.5, 20, 12).expect("sphere");
    for (name, mut mesh, cut) in [
        ("cube-sphere", cube, 0.3),
        ("uv sphere cap", uv.clone(), 0.42),
        ("uv sphere side", uv, 0.3),
    ] {
        let axis = if name == "uv sphere side" { 0 } else { 1 };
        open_hole(&mut mesh, |c| c[axis] > cut);
        let change = mesh.grid_fill_selection(GridFill::default()).expect(name);
        assert_eq!(
            faults(&mesh, &change.added_faces),
            Vec::<String>::new(),
            "{name}"
        );
        for f in &change.added_faces {
            let c = &mesh.model.faces[f];
            let (n, at) = (normal(&mesh, c), centroid(&mesh, c));
            assert!(
                n[0] * at[0] + n[1] * at[1] + n[2] * at[2] > 0.0,
                "{name}: face {f} points inward"
            );
        }
    }
}
