//! Interior detail against a reference: shading inside the silhouette.

mod common;

use std::collections::BTreeSet;

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::primitives;
use genos_meshkernel::reference::{Extract, View, Window};
use genos_meshkernel::Mesh;

fn bumped() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 96, 64).unwrap_or_default();
    let _ = mesh.brush(Brush::Inflate, [0.35, 0.3, 0.9], 0.3, 0.12, [0.0; 3]);
    mesh
}

fn reference_of(mesh: &Mesh, name: &str) -> String {
    let camera = mesh.frame(&BTreeSet::new(), 0.0, 0.0);
    let png = mesh.shade(&camera, 256, true).png(false);
    let path =
        common::unique_temp_dir().join(format!("genos-detail-{}-{name}.png", std::process::id()));
    let _ = std::fs::write(&path, png);
    path.to_string_lossy().into_owned()
}

#[test]
fn the_same_shape_matches_and_a_missing_bump_is_named() {
    let path = reference_of(&bumped(), "bump");
    let window = Window {
        rows: 128,
        bands: 4,
        ..Window::default()
    };
    let score = |mut mesh: Mesh| {
        let _ = mesh.set_reference(
            "front",
            View::Front,
            &path,
            ("test", "own"),
            Extract {
                tolerance: 6,
                open: 0,
                ..Extract::default()
            },
        );
        mesh.reference_detail("front", None, &window)
    };
    let (Ok(same), Ok(plain)) = (
        score(bumped()),
        score(primitives::uv_sphere(1.0, 96, 64).unwrap_or_default()),
    ) else {
        assert_eq!("detail", "failed");
        return;
    };
    assert!(same.gradient_ncc > 0.9, "same shape {}", same.gradient_ncc);
    assert!(
        plain.gradient_ncc < same.gradient_ncc - 0.1,
        "plain {} same {}",
        plain.gradient_ncc,
        same.gradient_ncc
    );
    assert!(same.pixels > 1000);
    let upper = &plain.bands[1];
    assert!(
        upper.detail_ratio < 0.9,
        "the plain sphere is smoother where the bump is: {}",
        upper.detail_ratio
    );
    assert_eq!(same.png().get(1..4), Some(&b"PNG"[..]));
}
