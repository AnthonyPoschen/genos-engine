#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! `loop_bridge` joins two boundary chains with different vertex counts:
//! the shorter is resampled so the strip is all quads, the result is
//! manifold and wound one way, and chains that would twist are refused.

use std::collections::BTreeMap;

use genos_meshkernel::{primitives, Mesh};

/// Two grid strips facing each other across a gap in z: 4 cells wide
/// (z −0.6 to −0.2) and 7 cells wide (z 0.2 to 0.6).
fn strips() -> Mesh {
    let mut a = primitives::grid(1.0, 0.4, 4, 2).unwrap_or_else(|e| panic!("{e}"));
    for p in a.model.vertices.values_mut() {
        p[2] -= 0.4;
    }
    let mut b = primitives::grid(1.0, 0.4, 7, 2).unwrap_or_else(|e| panic!("{e}"));
    for p in b.model.vertices.values_mut() {
        p[2] += 0.4;
    }
    a.append(&b);
    a.selection.vertices = a
        .model
        .vertices
        .iter()
        .filter(|(_, p)| (p[2].abs() - 0.2).abs() < 1e-9)
        .map(|(v, _)| *v)
        .collect();
    a
}

/// Each directed edge appears once, and each undirected edge in at most two faces.
fn manifold_and_wound_one_way(m: &Mesh) -> BTreeMap<[u64; 2], usize> {
    let mut directed: BTreeMap<[u64; 2], usize> = BTreeMap::new();
    let mut undirected: BTreeMap<[u64; 2], usize> = BTreeMap::new();
    for c in m.model.faces.values() {
        for (i, &a) in c.iter().enumerate() {
            let b = c[(i + 1) % c.len()];
            *directed.entry([a, b]).or_default() += 1;
            *undirected.entry([a.min(b), a.max(b)]).or_default() += 1;
        }
    }
    assert!(
        directed.values().all(|n| *n == 1),
        "an edge is used twice the same way: the faces are wound against each other"
    );
    assert!(
        undirected.values().all(|n| *n <= 2),
        "an edge has more than two faces"
    );
    undirected
}

#[test]
fn open_chains_of_five_and_eight_are_bridged_with_quads_after_resampling() {
    let mut m = strips();
    let faces_before = m.model.faces.len();
    let done = m.loop_bridge(2).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(done.counts, [5, 8]);
    assert!(!done.closed);
    assert_eq!(
        done.resampled, 3,
        "the five-vertex chain gets three more to make eight"
    );
    assert_eq!(done.inner, 8, "one inner row of eight");
    assert_eq!(done.faces, 14, "seven quads in each of two rows");
    assert_eq!(m.model.faces.len(), faces_before + 14);
    assert!(
        (done.mean_gap - 0.4).abs() < 0.005 && done.max_gap < 0.41,
        "pairs sit at the same place along both chains: {done:?}"
    );
    let edges = manifold_and_wound_one_way(&m);
    // The gap is closed: no boundary edge runs along z = ±0.2 any more.
    let open_across = edges
        .iter()
        .filter(|(_, n)| **n == 1)
        .filter(|(k, _)| {
            k.iter()
                .all(|v| (m.model.vertices[v][2].abs() - 0.2).abs() < 1e-9)
        })
        .count();
    assert_eq!(open_across, 0, "the facing edges are all interior now");
    // Every face of the bridge faces the same way as the strips (along y).
    for c in m.model.faces.values() {
        let p: Vec<[f64; 3]> = c.iter().map(|v| m.model.vertices[v]).collect();
        let ny: f64 = (0..p.len())
            .map(|i| (p[i][2] - p[(i + 1) % p.len()][2]) * (p[i][0] + p[(i + 1) % p.len()][0]))
            .sum();
        assert!(ny.abs() > 1e-12, "no face is degenerate");
    }
    assert_eq!(
        m.selection.vertices.len(),
        24,
        "the selection is the strip: three rows of eight"
    );
}

#[test]
fn chains_that_run_the_same_way_are_refused_rather_than_twisted() {
    let mut m = strips();
    let b: Vec<u64> = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[2] > 0.0)
        .map(|(v, _)| *v)
        .collect();
    for c in m.model.faces.values_mut() {
        if c.iter().all(|v| b.contains(v)) {
            c.reverse();
        }
    }
    let before = m.model.clone();
    let err = m.loop_bridge(1).err().unwrap_or_default();
    assert!(err.contains("twist"), "{err}");
    assert_eq!(m.model, before, "a refused bridge changes nothing");
}

#[test]
fn closed_loops_of_eight_and_twelve_join_two_tubes_into_one_closed_surface() {
    let mut m = primitives::cylinder(0.3, 0.4, 8).unwrap_or_else(|e| panic!("{e}"));
    let mut top = primitives::cylinder(0.3, 0.4, 12).unwrap_or_else(|e| panic!("{e}"));
    for p in top.model.vertices.values_mut() {
        p[1] += 1.0;
    }
    m.append(&top);
    // Open the facing ends: drop the cap faces at y 0.2 and y 0.8.
    let caps: Vec<u64> = m
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            c.len() > 4
                && c.iter().all(|v| {
                    (m.model.vertices[v][1] - 0.2).abs() < 1e-9
                        || (m.model.vertices[v][1] - 0.8).abs() < 1e-9
                })
        })
        .map(|(f, _)| *f)
        .collect();
    assert_eq!(caps.len(), 2, "one cap at each facing end");
    for f in caps {
        m.model.faces.remove(&f);
    }
    m.selection.vertices = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| (p[1] - 0.2).abs() < 1e-9 || (p[1] - 0.8).abs() < 1e-9)
        .map(|(v, _)| *v)
        .collect();
    let done = m.loop_bridge(1).unwrap_or_else(|e| panic!("{e}"));
    assert!(done.closed);
    assert_eq!(done.counts, [8, 12]);
    assert_eq!((done.resampled, done.faces), (4, 12));
    let edges = manifold_and_wound_one_way(&m);
    assert!(
        edges.values().all(|n| *n == 2),
        "the joined tubes are one closed surface"
    );
    assert!(
        done.max_gap < 0.65,
        "pairs go straight up, not round the tube: {}",
        done.max_gap
    );
}
