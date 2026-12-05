//! Reference silhouettes: extraction, alignment by figure height, and scoring.

mod common;

use genos_meshkernel::primitives;
use genos_meshkernel::raster;
use genos_meshkernel::reference::{extract, Extract, View, Window};

/// A dark image with a light `w` by `h` rectangle at `x`, `y`, and a stray
/// one-pixel line that opening should drop.
fn picture(width: usize, height: usize, rect: [usize; 4]) -> Vec<u8> {
    let mut rgb = vec![40u8; width * height * 3];
    for y in 0..height {
        for x in 0..width {
            let inside =
                x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3];
            let line = x == 2 && y > 2;
            if inside || line {
                let i = (y * width + x) * 3;
                rgb[i..i + 3].copy_from_slice(&[200, 200, 205]);
            }
        }
    }
    raster::png(&rgb, width, height)
}

fn write(name: &str, bytes: &[u8]) -> String {
    let path = common::unique_temp_dir()
        .join(format!("genos-reference-{}-{name}.png", std::process::id()));
    let _ = std::fs::write(&path, bytes);
    path.to_string_lossy().into_owned()
}

#[test]
fn extract_crops_to_the_figure_and_drops_thin_lines() {
    let (w, h, cells) =
        extract(&picture(64, 64, [20, 10, 10, 40]), Extract::default()).unwrap_or_default();
    assert_eq!((w, h), (10, 40));
    assert_eq!(cells.iter().filter(|c| **c > 0).count(), 400);
}

#[test]
fn a_matching_box_scores_near_one_at_any_scale() {
    let mut mesh = primitives::cuboid([1.0, 4.0, 1.0]).unwrap_or_default();
    let path = write("match", &picture(80, 100, [30, 10, 15, 60]));
    assert!(mesh
        .set_reference(
            "front",
            View::Front,
            &path,
            ("user", "user-supplied"),
            Extract::default()
        )
        .is_ok());
    let score = mesh.reference_score("front", None, &Window::default());
    let iou = score.map_or(0.0, |s| s.iou);
    assert!(iou > 0.95, "iou {iou}");
}

#[test]
fn a_thin_box_reports_missing_pixels_in_every_band() {
    let mut mesh = primitives::cuboid([0.5, 4.0, 0.5]).unwrap_or_default();
    let path = write("thin", &picture(80, 100, [30, 10, 15, 60]));
    assert!(mesh
        .set_reference(
            "front",
            View::Front,
            &path,
            ("user", "user-supplied"),
            Extract::default()
        )
        .is_ok());
    let Ok(score) = mesh.reference_score("front", None, &Window::default()) else {
        assert_eq!("score", "failed");
        return;
    };
    assert!(score.iou < 0.6 && score.iou > 0.4, "iou {}", score.iou);
    let figure: Vec<_> = score.bands.iter().filter(|b| b.reference > 0).collect();
    assert!(figure.len() >= 14);
    assert!(figure.iter().all(|b| b.missing > 0 && b.excess == 0));
    assert_eq!(score.png().get(1..4), Some(&b"PNG"[..]));
}

#[test]
fn a_zoomed_window_scores_only_its_region() {
    // A head on a stick: the reference has a wide top, the mesh doesn't.
    let mut mesh = primitives::cuboid([0.5, 4.0, 0.5]).unwrap_or_default();
    let mut rgb = vec![40u8; 100 * 100 * 3];
    for y in 10..90 {
        let half = if y < 30 { 10 } else { 5 };
        for x in 50 - half..50 + half {
            let i = (y * 100 + x) * 3;
            rgb[i..i + 3].copy_from_slice(&[200, 200, 205]);
        }
    }
    let path = write("head", &raster::png(&rgb, 100, 100));
    assert!(mesh
        .set_reference(
            "front",
            View::Front,
            &path,
            ("user", "user-supplied"),
            Extract::default()
        )
        .is_ok());
    let low = Window {
        rect: [-0.3, 0.0, 0.3, 0.7],
        ..Window::default()
    };
    let high = Window {
        rect: [-0.3, 0.76, 0.3, 1.0],
        ..Window::default()
    };
    let at = |w: &Window| {
        mesh.reference_score("front", None, w)
            .map_or(0.0, |s| s.iou)
    };
    assert!(at(&low) > 0.9, "body {}", at(&low));
    assert!(at(&high) < 0.6, "head {}", at(&high));
}

#[test]
fn side_view_reads_depth() {
    let mut mesh = primitives::cuboid([0.5, 4.0, 1.0]).unwrap_or_default();
    let path = write("side", &picture(80, 100, [30, 10, 15, 60]));
    assert!(mesh
        .set_reference(
            "side",
            View::Side,
            &path,
            ("user", "user-supplied"),
            Extract::default()
        )
        .is_ok());
    let iou = mesh
        .reference_score("side", None, &Window::default())
        .map_or(0.0, |s| s.iou);
    assert!(iou > 0.95, "iou {iou}");
}

#[test]
fn enclosed_background_is_filled() {
    let mut rgb = vec![40u8; 32 * 32 * 3];
    for y in 4..28 {
        for x in 4..28 {
            if !(10..20).contains(&x) || !(10..20).contains(&y) {
                let i = (y * 32 + x) * 3;
                rgb[i..i + 3].copy_from_slice(&[200, 200, 205]);
            }
        }
    }
    let (w, h, cells) = extract(&raster::png(&rgb, 32, 32), Extract::default()).unwrap_or_default();
    assert_eq!((w, h), (24, 24));
    assert_eq!(cells.iter().filter(|c| **c > 0).count(), 576);
}

#[test]
fn landmarks_find_the_neck_of_a_head_on_a_body() {
    let mut rgb = vec![40u8; 100 * 100 * 3];
    for y in 0..100 {
        let half = match y {
            0..=14 => 8,
            15..=19 => 3,
            _ => 15,
        };
        for x in 50 - half..50 + half {
            let i = (y * 100 + x) * 3;
            rgb[i..i + 3].copy_from_slice(&[200, 200, 205]);
        }
    }
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let path = write("neck", &raster::png(&rgb, 100, 100));
    let marks = mesh
        .set_reference(
            "front",
            View::Front,
            &path,
            ("generated: test", "own"),
            Extract {
                open: 0,
                ..Extract::default()
            },
        )
        .map(|r| (r.landmarks(), r.licence.clone()));
    let Ok((marks, licence)) = marks else {
        assert_eq!("reference", "failed");
        return;
    };
    assert_eq!(licence, "own");
    assert!((marks.neck - 0.825).abs() < 0.03, "neck {}", marks.neck);
}
