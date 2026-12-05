#![allow(clippy::panic, reason = "a fixture that cannot be built has nothing to assert")]
//! `select_weld`: merge by distance among the selected vertices only.

use std::collections::BTreeSet;

use genos_meshcheck::topology::check;
use genos_meshkernel::{primitives, Mesh};

/// A 3 × 3 grid whose middle vertex has a twin 0.001 away, joined into the
/// surface by splitting nothing: the twin is simply appended and the four
/// middle faces are rewired to it on one side.
fn grid_with_twin() -> (Mesh, u64, u64) {
    let mut mesh = primitives::grid(2.0, 2.0, 2, 2).unwrap_or_default();
    let centre = mesh
        .model
        .vertices
        .iter()
        .find(|(_, p)| p[0].abs() < 1e-9 && p[2].abs() < 1e-9)
        .map_or(0, |(id, _)| *id);
    let at = mesh.model.vertices[&centre];
    let twin = mesh.add_vertex([at[0] + 0.001, at[1], at[2]]);
    let rewire: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| c.contains(&centre))
        .map(|(f, _)| *f)
        .take(2)
        .collect();
    for f in rewire {
        if let Some(corners) = mesh.model.faces.get_mut(&f) {
            for c in corners.iter_mut() {
                if *c == centre {
                    *c = twin;
                }
            }
        }
    }
    (mesh, centre, twin)
}

fn select(mesh: &mut Mesh, ids: &[u64]) {
    mesh.selection.mode = genos_meshkernel::select::Mode::Vertex;
    mesh.selection.vertices = ids.iter().copied().collect::<BTreeSet<_>>();
}

#[test]
fn the_selected_twins_join_at_their_centre() {
    let (mut mesh, centre, twin) = grid_with_twin();
    let before = mesh.model.vertices.len();
    select(&mut mesh, &[centre, twin]);
    let change = mesh.weld_selection(0.002).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(change.removed_vertices, vec![twin.max(centre)]);
    assert_eq!(mesh.model.vertices.len(), before - 1);
    let kept = centre.min(twin);
    assert!((mesh.model.vertices[&kept][0] - 0.0005).abs() < 1e-9, "moved to the centre of the pair");
    assert_eq!(mesh.selection.vertices, BTreeSet::from([kept]));
    assert!(check(&mesh.model).failures().iter().all(|f| f.contains("boundary")));
}

#[test]
fn unselected_vertices_never_join() {
    let (mut mesh, centre, twin) = grid_with_twin();
    let before = mesh.model.vertices.len();
    // The twin is not selected, so nothing is near enough to weld.
    select(&mut mesh, &[centre]);
    let change = mesh.weld_selection(0.002).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(change.removed_vertices.len(), 0);
    assert_eq!(mesh.model.vertices.len(), before);
    assert!(mesh.model.vertices.contains_key(&twin));
}

#[test]
fn a_far_pair_stays_apart_and_an_empty_selection_is_refused() {
    let (mut mesh, centre, twin) = grid_with_twin();
    select(&mut mesh, &[centre, twin]);
    let change = mesh.weld_selection(0.0005).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(change.removed_vertices.len(), 0, "0.001 apart is outside 0.0005");
    select(&mut mesh, &[]);
    assert!(mesh.weld_selection(0.01).is_err());
    assert!(mesh.weld_selection(-1.0).is_err());
}
