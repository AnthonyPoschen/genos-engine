//! Face landmarks: found in a drawn face, and the mesh's offset from the
//! reference's reported in figure heights and world units.

use std::collections::BTreeSet;

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::landmarks::face_rows;
use genos_meshkernel::primitives;
use genos_meshkernel::reference::{Extract, View, Window};
use genos_meshkernel::Mesh;

/// A bright oval with dark eyes at row 40, and dark middle rows at 70
/// (nose), 85 (mouth) and 100 (chin).
fn drawn_face() -> (Vec<f64>, Vec<bool>) {
    let (cols, rows) = (100usize, 120usize);
    let mut values = vec![0.0; cols * rows];
    let mut inside = vec![false; cols * rows];
    for r in 0..rows {
        for c in 0..cols {
            let (x, y) = (
                (f64::from(u32::try_from(c).unwrap_or(0)) - 50.0) / 40.0,
                (f64::from(u32::try_from(r).unwrap_or(0)) - 60.0) / 55.0,
            );
            if x * x + y * y > 1.0 {
                continue;
            }
            inside[r * cols + c] = true;
            let mut v = 0.9;
            let eye = (38..=42).contains(&r) && (12..=22).contains(&c.abs_diff(50));
            let line = |at: usize| r.abs_diff(at) <= 1 && c.abs_diff(50) <= 8;
            if eye {
                v = 0.3;
            }
            if line(70) {
                v = 0.5;
            }
            if line(85) {
                v = 0.4;
            }
            if line(100) {
                v = 0.6;
            }
            values[r * cols + c] = v;
        }
    }
    (values, inside)
}

#[test]
fn a_drawn_face_has_its_four_rows() {
    let (values, inside) = drawn_face();
    let rows = face_rows(&values, &inside, 100, 120, None);
    for ((name, found), want) in rows.named().into_iter().zip([40, 70, 85, 100]) {
        assert!(
            found.is_some_and(|f| f.row.abs_diff(want) <= 1),
            "{name} near row {want}: {found:?}"
        );
    }
    // Searched near a guide, the same image finds the same rows.
    assert_eq!(face_rows(&values, &inside, 100, 120, Some(&rows)), rows);
}

/// A sphere with eye sockets, a nose, a mouth line and a jaw crease, raised by
/// `lift` world units.
fn face(lift: f64) -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 96, 64).unwrap_or_default();
    for (centre, radius, kind, strength) in [
        ([0.35, 0.25 + lift, 0.88], 0.16, Brush::Draw, -0.08),
        ([-0.35, 0.25 + lift, 0.88], 0.16, Brush::Draw, -0.08),
        ([0.0, -0.1 + lift, 0.99], 0.12, Brush::Crease, 0.06),
        ([0.0, -0.35 + lift, 0.93], 0.12, Brush::Crease, 0.06),
        ([0.0, -0.6 + lift, 0.8], 0.14, Brush::Crease, 0.06),
    ] {
        let _ = mesh.brush(kind, centre, radius, strength, [0.0; 3]);
    }
    mesh
}

fn landmarks_of(mut mesh: Mesh, path: &str) -> Vec<(Option<f64>, f64)> {
    let _ = mesh.set_reference(
        "front",
        View::Front,
        path,
        ("test", "own"),
        Extract {
            tolerance: 6,
            open: 0,
            ..Extract::default()
        },
    );
    let window = Window {
        rows: 192,
        ..Window::default()
    };
    let Ok(score) = mesh.reference_detail("front", None, &window) else {
        return Vec::new();
    };
    score
        .landmarks
        .iter()
        .map(|l| (l.delta_world, l.reference_strength))
        .collect()
}

#[test]
fn a_lifted_face_reports_how_far_up_it_sits() {
    let reference = face(0.0);
    let png = reference
        .shade(&reference.frame(&BTreeSet::new(), 0.0, 0.0), 256, true)
        .png(false);
    let path = std::env::temp_dir().join(format!("genos-landmarks-{}.png", std::process::id()));
    let _ = std::fs::write(&path, png);
    let path = path.to_string_lossy().into_owned();

    let same = landmarks_of(face(0.0), &path);
    assert_eq!(same.len(), 4);
    for (delta, strength) in &same {
        assert!(*strength > 0.01, "found in the reference: {same:?}");
        assert!(
            delta.is_some_and(|d| d.abs() < 0.03),
            "the same face sits level: {same:?}"
        );
    }
    let lifted = landmarks_of(face(0.12), &path);
    assert_eq!(lifted.len(), 4);
    // The eyes and the nose move with the sculpt; lower down the sphere's own
    // shading (it has no real jaw) holds the mouth and chin rows back.
    for (delta, _) in &lifted[..2] {
        assert!(
            delta.is_some_and(|d| (d - 0.12).abs() < 0.04),
            "the eyes and nose sit 0.12 high: {lifted:?}"
        );
    }
}
