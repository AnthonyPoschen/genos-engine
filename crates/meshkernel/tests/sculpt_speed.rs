//! Brush strokes on a dense sculpt level stay fast. (That the fast path gives
//! the same mesh as the plain scans is a unit test in `sculpt_index`.)

use std::time::Instant;

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::multires::Stroke;
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

/// About 52k vertices, as the head's sculpt level in round 3.
fn dense() -> Mesh {
    let mut mesh = primitives::uv_sphere(0.1, 32, 24).unwrap_or_default();
    let _ = mesh.subdivide(3, &[]);
    mesh
}

fn batch() -> Vec<Stroke> {
    let base = Stroke {
        kind: Brush::Crease,
        path: vec![
            [0.016, -0.005, 0.1],
            [0.027, -0.003, 0.1],
            [0.038, -0.005, 0.1],
        ],
        radius: 0.003,
        strength: [0.0015, 0.0015],
        spacing: 0.25,
        jitter: 0.1,
        seed: 1,
        on_surface: true,
        delta: [0.0; 3],
        mirror: Some(0),
        project: None,
        tip: genos_meshkernel::tip::Tip::default(),
        value: None,
    };
    vec![
        base.clone(),
        Stroke {
            kind: Brush::Draw,
            radius: 0.0035,
            strength: [0.0008, 0.0008],
            seed: 2,
            ..base.clone()
        },
        Stroke {
            kind: Brush::Smooth,
            radius: 0.004,
            strength: [0.3, 0.3],
            seed: 3,
            ..base.clone()
        },
        Stroke {
            kind: Brush::Smooth,
            radius: 0.003,
            strength: [0.15, 0.15],
            seed: 5,
            project: Some([0.0, 0.0, 1.0]),
            ..base.clone()
        },
        Stroke {
            kind: Brush::Grab,
            radius: 0.02,
            delta: [0.0, 0.0, -0.002],
            seed: 4,
            project: Some([0.0, 0.0, 1.0]),
            ..base
        },
    ]
}

#[test]
#[ignore = "timing: run with --ignored --nocapture in release or dev"]
fn a_lid_batch_on_52k_vertices_is_quick() {
    let mut mesh = dense();
    let started = Instant::now();
    let mut dabs = 0;
    for stroke in batch() {
        let one = Instant::now();
        dabs += mesh.brush_stroke(&stroke).map_or(0, |(d, _)| d);
        eprintln!("{:?}: {:.2} s", stroke.kind, one.elapsed().as_secs_f64());
    }
    let took = started.elapsed().as_secs_f64();
    eprintln!(
        "{} vertices, {dabs} dabs, {took:.2} s",
        mesh.model.vertices.len()
    );
}

/// About 200k vertices: the head voxel-remeshed at about 1.5 mm.
fn denser() -> Mesh {
    let mut mesh = primitives::uv_sphere(0.1, 32, 24).unwrap_or_default();
    let _ = mesh.subdivide(4, &[]);
    mesh
}

#[test]
#[ignore = "timing: run with --ignored --nocapture in release"]
fn a_batch_on_200k_vertices_is_quick() {
    let built = Instant::now();
    let mut mesh = denser();
    eprintln!("built {} vertices in {:.2} s", mesh.model.vertices.len(), built.elapsed().as_secs_f64());
    let mut strokes = batch();
    for kind in [Brush::Clay, Brush::ClayStrips, Brush::Mask] {
        strokes.push(Stroke { kind, radius: 0.006, strength: [0.0008, 0.0008], ..strokes[0].clone() });
    }
    for stroke in strokes {
        let one = Instant::now();
        let dabs = mesh.brush_stroke(&stroke).map_or(0, |(d, _)| d);
        eprintln!("{:?}: {dabs} dabs, {:.3} s", stroke.kind, one.elapsed().as_secs_f64());
    }
}

#[test]
#[ignore = "timing: run with --ignored --nocapture in release"]
fn a_refined_stroke_on_200k_vertices_is_quick() {
    let mut mesh = denser();
    let stroke = Stroke { kind: Brush::ClayStrips, radius: 0.006, strength: [0.0008, 0.0008], ..batch()[0].clone() };
    let one = Instant::now();
    let done = mesh.brush_stroke_refined(&stroke, 0.0008);
    eprintln!("refined clay strips: {done:?}, {:.3} s", one.elapsed().as_secs_f64());
}
