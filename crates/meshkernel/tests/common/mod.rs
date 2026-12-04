//! Synthetic corpus entries: primitives and deliberate faults made through
//! the kernel's own editing calls, each labelled with what it is known to
//! have and to be clean of. Shared by the grading tests.
#![allow(dead_code)]

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::grade::corpus::Entry;
use genos_meshkernel::grade::Region;
use genos_meshkernel::reference::{extract_with_luma, Extract, Reference, View};
use genos_meshkernel::{primitives, Mesh};

pub const SURFACE: &[&str] = &["stroke_marks", "banding", "lumps"];

pub fn smooth_ball() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    let _ = mesh.subdivide(1, &[]);
    mesh
}

/// Move every vertex by `f(position)`.
pub fn displace(mesh: &mut Mesh, f: impl Fn([f64; 3]) -> [f64; 3]) {
    let moves: Vec<(u64, [f64; 3])> = mesh
        .model
        .vertices
        .iter()
        .map(|(id, p)| (*id, f(*p)))
        .collect();
    for (id, d) in moves {
        let _ = mesh.translate_vertices(&[id], d);
    }
}

/// Small pointed dabs in a row and a few stray ones.
pub fn stroked_ball() -> Mesh {
    let mut mesh = smooth_ball();
    for k in 0..9 {
        let x = -0.4 + 0.1 * f64::from(k);
        let z = (1.0 - x * x).sqrt();
        let _ = mesh.brush(Brush::Draw, [x, 0.0, z], 0.08, 0.02, [0.0; 3]);
    }
    for at in [[0.0, 0.6, 0.8], [0.6, -0.5, 0.62]] {
        let _ = mesh.brush(Brush::Inflate, at, 0.07, 0.02, [0.0; 3]);
    }
    mesh
}

/// Slow horizontal ripples across the whole ball, a few edges apart: the
/// banding parallel strokes leave.
pub fn banded_ball() -> Mesh {
    let mut mesh = smooth_ball();
    displace(&mut mesh, |p| {
        let a = 0.012 * (p[1] * 22.0).sin();
        [p[0] * a, p[1] * a, p[2] * a]
    });
    mesh
}

/// A box with every edge chamfered, subdivided into a rounded block.
pub fn rounded_block() -> Mesh {
    let mut mesh = primitives::cuboid([1.0, 0.6, 0.8]).unwrap_or_default();
    let edges: Vec<[u64; 2]> = mesh.all_edges().into_iter().collect();
    let _ = mesh.bevel_edges(&edges, 0.08);
    let _ = mesh.subdivide(4, &[]);
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}

/// The rounded block with dents pressed into its top.
pub fn dented_block() -> Mesh {
    let mut mesh = rounded_block();
    let top = mesh
        .model
        .vertices
        .values()
        .fold(f64::MIN, |m, p| m.max(p[1]));
    for at in [[-0.2, top, 0.0], [0.15, top, 0.2], [0.25, top, -0.2]] {
        let _ = mesh.brush(Brush::Draw, at, 0.1, -0.02, [0.0; 3]);
    }
    mesh
}

/// The rounded block with ripples milled across its front.
pub fn banded_block() -> Mesh {
    let mut mesh = rounded_block();
    displace(&mut mesh, |p| {
        if p[2] > 0.3 {
            [0.0, 0.0, 0.006 * (p[1] * 60.0).sin()]
        } else {
            [0.0; 3]
        }
    });
    mesh
}

/// A reference silhouette cut from the mesh's own render in `view`.
pub fn self_reference(mesh: &Mesh, view: View) -> Reference {
    let yaw = if view == View::Front { 0.0 } else { 90.0 };
    let camera = mesh.frame(&std::collections::BTreeSet::new(), yaw, 0.0);
    let png = mesh.shade(&camera, 384, false).png(false);
    let (width, height, cells, luma) =
        extract_with_luma(&png, Extract::default()).unwrap_or_default();
    Reference {
        view,
        path: String::new(),
        source: "generated: the control's own render".into(),
        licence: "own".into(),
        width,
        height,
        cells,
        luma,
    }
}

/// An egg with its own front and side as references, and the same
/// references on a stretched egg.
pub fn silhouette_pair() -> (Mesh, Mesh) {
    let mut egg = smooth_ball();
    displace(&mut egg, |p| [0.0, p[1] * 0.3, -p[2] * 0.2]);
    for (name, view) in [("front", View::Front), ("side", View::Side)] {
        let r = self_reference(&egg, view);
        egg.references.insert(name.into(), r);
    }
    let mut wide = egg.clone();
    displace(&mut wide, |p| [p[0] * 0.45, 0.0, p[2] * 0.3]);
    (egg, wide)
}

/// The generic synthetic set: organic and hard-surface surfaces, good and
/// faulted, and a silhouette control and miss.
pub fn generic() -> Vec<Entry> {
    let (egg, wide) = silhouette_pair();
    vec![
        Entry::synthetic(
            "ball-smooth",
            "primitive",
            "subdivided UV sphere",
            smooth_ball(),
        )
        .label("whole", &[], SURFACE),
        Entry::synthetic(
            "ball-stroked",
            "primitive",
            "sphere with a row of small draw dabs",
            stroked_ball(),
        )
        .label("whole", &["stroke_marks", "lumps"], &[]),
        Entry::synthetic(
            "ball-banded",
            "primitive",
            "sphere with horizontal ripples",
            banded_ball(),
        )
        .label("whole", &["banding"], &["stroke_marks"]),
        Entry::synthetic(
            "block-rounded",
            "hard_surface",
            "bevelled, subdivided box",
            rounded_block(),
        )
        .label("whole", &[], SURFACE),
        Entry::synthetic(
            "block-dented",
            "hard_surface",
            "rounded box with dents in the top",
            dented_block(),
        )
        .label("whole", &["lumps"], &["banding"]),
        Entry::synthetic(
            "block-banded",
            "hard_surface",
            "rounded box with ripples across the front",
            banded_block(),
        )
        .region("front", Region::ball([0.0, 0.0, 0.4], 0.35))
        .label("whole", &["banding"], &[])
        .label("front", &["banding"], &[]),
        Entry::synthetic(
            "egg-matched",
            "primitive",
            "egg scored against its own outline",
            egg,
        )
        .label("whole", &[], &["silhouette"]),
        Entry::synthetic(
            "egg-wide",
            "primitive",
            "egg stretched 45% wider than its reference",
            wide,
        )
        .label("whole", &["silhouette"], &[]),
    ]
}
