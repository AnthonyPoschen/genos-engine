//! How the unwrap's time grows with the island: spheres of 2k to 100k faces, plain and cutting, both from one meridian seam.
//! Ignored by default (it takes half a minute in release). Run it with
//! `cargo test --release -p genos-meshkernel --test scaling -- --ignored --nocapture`.

use genos_meshkernel::{primitives, Edge, Limits, Mesh};
use std::collections::BTreeSet;
use std::time::Instant;

/// One meridian seam, pole to pole, as the plain unwrap needs.
fn one_meridian(mesh: &Mesh) -> Vec<Edge> {
    let on = |v: &u64| {
        mesh.model
            .vertices
            .get(v)
            .is_some_and(|p| p[2].abs() < 1e-9 && p[0] > -1e-9)
    };
    let mut edges = BTreeSet::new();
    for corners in mesh.model.faces.values() {
        for (at, &a) in corners.iter().enumerate() {
            let b = corners[(at + 1) % corners.len()];
            if on(&a) && on(&b) {
                edges.insert([a.min(b), a.max(b)]);
            }
        }
    }
    edges.into_iter().collect()
}

#[test]
#[ignore = "a benchmark: half a minute in release"]
fn unwrap_time_by_island_size() -> Result<(), String> {
    for (segments, rings) in [(64, 32), (128, 64), (256, 128), (448, 224)] {
        let mut plain = primitives::uv_sphere(1.0, segments, rings)?;
        let seams = one_meridian(&plain);
        plain.mark_seams(&seams, true)?;
        let mut cutting = plain.clone();
        let faces = plain.model.faces.len();
        let start = Instant::now();
        plain.unwrap_uvs(&[])?;
        let plain_time = start.elapsed();
        let start = Instant::now();
        let done = cutting.unwrap_uvs_within(&[], Limits::default())?;
        eprintln!(
            "{faces} faces: plain {plain_time:?}, cutting {:?}, {} islands, {} unmet",
            start.elapsed(),
            done.islands,
            done.unmet
        );
    }
    Ok(())
}
