//! Saving a document and loading it back, and raising a sculpt level.

mod common;

use std::collections::BTreeSet;

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::multires::{Level, Stroke};
use genos_meshkernel::primitives;
use genos_meshkernel::reference::{Extract, View};
use genos_meshkernel::Mesh;

fn stroke(seed: u64) -> Stroke {
    Stroke {
        kind: Brush::Draw,
        path: vec![[-0.4, 0.5, 0.8], [0.4, 0.5, 0.8]],
        radius: 0.2,
        strength: [0.02, 0.0],
        spacing: 0.25,
        jitter: 0.3,
        seed,
        on_surface: true,
        delta: [0.0; 3],
        mirror: None,
        project: None,
        tip: genos_meshkernel::tip::Tip::default(),
        value: None,
    }
}

/// A sphere with a part, a selection, a bone and weights, a reference and a
/// sculpted multires level, left on the low level.
fn busy() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 24, 16).unwrap_or_default();
    let front: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[2] > 0.3)
        .map(|(id, _)| *id)
        .collect();
    let _ = mesh.add_part("face", None, &front, &[]);
    let _ = mesh.add_bone("head", None, [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0]));
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let _ = mesh.auto_weights(&all, 1);
    let png = mesh
        .shade(&mesh.frame(&BTreeSet::new(), 0.0, 0.0), 64, true)
        .png(false);
    let path = common::unique_temp_dir().join(format!("genos-save-{}.png", std::process::id()));
    let _ = std::fs::write(&path, png);
    let _ = mesh.set_reference(
        "front",
        View::Front,
        &path.to_string_lossy(),
        ("test", "own"),
        Extract {
            tolerance: 6,
            open: 0,
            ..Extract::default()
        },
    );
    let _ = mesh.multires_add(1);
    let _ = mesh.brush_stroke(&stroke(7));
    let _ = mesh.multires_level(Level::Low);
    mesh.selection.vertices = front.into_iter().take(5).collect();
    mesh
}

#[test]
fn a_saved_document_loads_back_the_same() {
    let mesh = busy();
    assert!(mesh.multires.is_some() && !mesh.references.is_empty() && !mesh.parts.is_empty());
    assert!(!mesh.model.bones.is_empty() && !mesh.model.weights.is_empty());
    let loaded = Mesh::load_text(&mesh.save_text());
    assert_eq!(loaded.as_ref(), Ok(&mesh));

    // And it keeps working: back up to the sculpted level, same as before.
    let (Ok(mut loaded), mut original) = (loaded, mesh) else {
        return;
    };
    let _ = loaded.multires_level(Level::High);
    let _ = original.multires_level(Level::High);
    assert_eq!(loaded, original);
}

#[test]
fn other_files_are_refused() {
    assert!(Mesh::load_text("{}").is_err());
    assert!(
        Mesh::load_text(r#"{"format": "genos-mesh-document", "version": 99, "mesh": {}}"#).is_err()
    );
}

#[test]
fn raising_a_sculpt_level_keeps_the_low_mesh_and_the_detail() {
    let mut mesh = primitives::uv_sphere(1.0, 16, 12).unwrap_or_default();
    let low = mesh.clone();
    let _ = mesh.multires_add(1);
    let _ = mesh.brush_stroke(&stroke(3));
    let before = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    let raised = mesh.multires_add(1);
    let Ok(info) = raised else {
        assert_eq!("raise", "refused");
        return;
    };
    assert_eq!(info.levels, 2);
    assert_eq!(info.low_vertices, low.model.vertices.len());
    assert!(
        info.max_offset > before * 0.5,
        "detail kept: {} then {}",
        before,
        info.max_offset
    );

    // Down to the low level and back reproduces the raised mesh.
    let high = mesh.model.vertices.clone();
    let _ = mesh.multires_level(Level::Low);
    assert_eq!(mesh.model.vertices, low.model.vertices);
    let _ = mesh.multires_level(Level::High);
    let worst = high
        .iter()
        .map(|(id, p)| {
            let q = mesh.model.vertices.get(id).copied().unwrap_or([9.0; 3]);
            (0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f64::max)
        })
        .fold(0.0, f64::max);
    assert!(worst < 1e-9, "round trip moved a vertex {worst}");

    assert!(mesh.multires_add(3).is_err(), "5 levels is too many");
}
