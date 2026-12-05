#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! `region_remesh` rebuilds a spiky region into clean triangles: the folds
//! go, the region's border and anything protected stay exactly where they
//! were, and the result is manifold and wound one way.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshkernel::region_remesh::RemeshAsk;
use genos_meshkernel::{primitives, Mesh};

/// A 20 × 20 sheet with a zipper of spikes along x = 0: every other vertex
/// on that line pushed up and across so its faces fold.
fn zipper() -> Mesh {
    let mut m = primitives::grid(0.02, 0.02, 20, 20).unwrap_or_else(|e| panic!("{e}"));
    let mut flip = false;
    let mut line: Vec<(u64, [f64; 3])> = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() < 1e-9 && p[2].abs() < 0.007)
        .map(|(v, p)| (*v, *p))
        .collect();
    line.sort_by(|a, b| a.1[2].total_cmp(&b.1[2]));
    for (v, _) in line {
        if flip {
            if let Some(p) = m.model.vertices.get_mut(&v) {
                p[0] += 0.0018;
                p[1] -= 0.0012;
            }
        }
        flip = !flip;
    }
    m
}

fn folds(m: &Mesh) -> usize {
    let found = m
        .junk_report(&BTreeSet::new(), 10.0, 100.0, 5, false)
        .unwrap_or_else(|e| panic!("{e}"));
    found.folds + found.degenerate
}

fn manifold(m: &Mesh) {
    let mut directed: BTreeMap<[u64; 2], usize> = BTreeMap::new();
    for c in m.model.faces.values() {
        for (i, &a) in c.iter().enumerate() {
            *directed.entry([a, c[(i + 1) % c.len()]]).or_default() += 1;
        }
    }
    assert!(
        directed.values().all(|n| *n == 1),
        "an edge is used twice the same way"
    );
}

fn region(m: &mut Mesh) {
    m.selection.vertices = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() < 0.004 && p[2].abs() < 0.008)
        .map(|(v, _)| *v)
        .collect();
}

#[test]
fn a_zipper_of_folds_is_rebuilt_clean_with_its_border_held() {
    let mut m = zipper();
    assert!(folds(&m) > 0, "the fixture folds");
    // Folds and degenerate faces are counted together below.
    region(&mut m);
    let outside: BTreeMap<u64, [f64; 3]> = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() > 0.0041 || p[2].abs() > 0.0081)
        .map(|(v, p)| (*v, *p))
        .collect();
    let done = m
        .region_remesh(&RemeshAsk {
            length: 0.0,
            iterations: 6,
            project: false,
            protect: BTreeSet::new(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(done.faces_after > 0 && done.held_vertices > 0, "{done:?}");
    assert_eq!(folds(&m), 0, "{done:?}");
    for (v, p) in &outside {
        assert_eq!(
            m.model.vertices.get(v),
            Some(p),
            "vertex {v} outside the region moved or went"
        );
    }
    manifold(&m);
}

#[test]
fn faces_on_a_protected_loop_stay_untouched() {
    let mut m = zipper();
    region(&mut m);
    // Protect the column at x = -0.002: its faces stay as they were.
    let column: BTreeSet<u64> = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| (p[0] + 0.002).abs() < 1e-9 && p[2].abs() < 0.008)
        .map(|(v, _)| *v)
        .collect();
    let kept: Vec<(u64, Vec<u64>)> = m
        .model
        .faces
        .iter()
        .filter(|(_, c)| c.iter().any(|v| column.contains(v)))
        .map(|(f, c)| (*f, c.clone()))
        .collect();
    let before: BTreeMap<u64, [f64; 3]> =
        column.iter().map(|v| (*v, m.model.vertices[v])).collect();
    let done = m
        .region_remesh(&RemeshAsk {
            length: 0.0,
            iterations: 4,
            project: true,
            protect: column.clone(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(done.protected_faces > 0, "{done:?}");
    for (f, c) in kept {
        assert_eq!(
            m.model.faces.get(&f),
            Some(&c),
            "protected face {f} changed"
        );
    }
    for (v, p) in before {
        assert_eq!(m.model.vertices.get(&v), Some(&p));
    }
    manifold(&m);
}

#[test]
fn faces_with_corners_in_a_straight_run_give_no_flat_triangles() {
    // Split one interior edge of a sheet into four in both of its faces, so
    // each face has five corners with three on a line.
    let mut m = primitives::grid(0.02, 0.02, 10, 10).unwrap_or_else(|e| panic!("{e}"));
    let (face, corners) = m
        .model
        .faces
        .iter()
        .find(|(_, c)| {
            c.iter().all(|v| {
                m.model.vertices[v][0].abs() < 0.0035 && m.model.vertices[v][2].abs() < 0.0035
            })
        })
        .map_or_else(|| panic!("no centre face"), |(f, c)| (*f, c.clone()));
    let (a, b) = (corners[0], corners[1]);
    let (pa, pb) = (m.model.vertices[&a], m.model.vertices[&b]);
    let mids: Vec<u64> = (1..4)
        .map(|k| {
            m.add_vertex([
                pa[0] + (pb[0] - pa[0]) * f64::from(k) / 4.0,
                0.0,
                pa[2] + (pb[2] - pa[2]) * f64::from(k) / 4.0,
            ])
        })
        .collect();
    for c in m.model.faces.values_mut() {
        let n = c.len();
        if let Some(i) = (0..n).find(|i| c[*i] == a && c[(i + 1) % n] == b) {
            for (k, v) in mids.iter().enumerate() {
                c.insert(i + 1 + k, *v);
            }
        } else if let Some(i) = (0..n).find(|i| c[*i] == b && c[(i + 1) % n] == a) {
            for (k, v) in mids.iter().rev().enumerate() {
                c.insert(i + 1 + k, *v);
            }
        }
    }
    assert_eq!(m.model.faces[&face].len(), 7);
    m.selection.vertices = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() < 0.006 && p[2].abs() < 0.006)
        .map(|(v, _)| *v)
        .collect();
    let done = m
        .region_remesh(&RemeshAsk {
            length: 0.0,
            iterations: 4,
            project: true,
            protect: BTreeSet::new(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folds(&m), 0, "{done:?}");
    assert!(
        done.faces_after < done.faces_before * 4,
        "the remesh settles rather than splitting on: {done:?}"
    );
    manifold(&m);
}
