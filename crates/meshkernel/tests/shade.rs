//! Shaded renders: framing, coverage, and light that reads the form.

use std::collections::BTreeSet;

use genos_meshkernel::primitives;

#[test]
fn a_framed_sphere_fills_the_middle_and_is_lit_from_the_upper_left() {
    let mesh = primitives::uv_sphere(1.0, 48, 32).unwrap_or_default();
    let camera = mesh.frame(&BTreeSet::new(), 0.0, 0.0);
    let image = mesh.shade(&camera, 128, false);
    let covered = image.covered.iter().filter(|c| **c).count();
    // A disc of radius 1 / 1.08 of the half height: about 67% of the square.
    let share = f64::from(u32::try_from(covered).unwrap_or(0)) / 16384.0;
    assert!((0.6..0.72).contains(&share), "{share}");
    let at = |x: usize, y: usize| image.shade[y * 128 + x];
    assert!(
        at(40, 40) > at(88, 88),
        "upper left {} lower right {}",
        at(40, 40),
        at(88, 88)
    );
    assert_eq!(image.backfacing, 0);
}

#[test]
fn a_zoomed_camera_sees_only_its_region() {
    let mesh = primitives::uv_sphere(1.0, 48, 32).unwrap_or_default();
    let mut camera = mesh.frame(&BTreeSet::new(), 0.0, 0.0);
    camera.center = [0.0, 0.0, 1.0];
    camera.extent = 0.25;
    let image = mesh.shade(&camera, 64, false);
    assert!(image.covered.iter().all(|c| *c), "the zoom is all surface");
    let side = mesh.shade(&mesh.frame(&BTreeSet::new(), 90.0, 0.0), 64, false);
    let front = mesh.shade(&mesh.frame(&BTreeSet::new(), 0.0, 0.0), 64, false);
    assert_eq!(
        side.covered, front.covered,
        "a sphere looks the same from the side"
    );
    assert!(image.png(false).len() > 64 * 64 * 3);
}

#[test]
fn a_closed_silhouette_on_pixel_centres_faces_out_from_both_sides() -> Result<(), String> {
    let mesh = primitives::cylinder(0.5, 1.0, 4)?;
    for yaw in [-90.0, 90.0] {
        let camera = genos_meshkernel::shade::Camera {
            yaw,
            pitch: 0.0,
            center: [0.0; 3],
            extent: 1.0,
        };
        for size in [17, 18, 19] {
            let image = mesh.shade(&camera, size, false);
            assert!(image.covered[size * (size / 2) + size / 2]);
            assert_eq!(image.backfacing, 0, "yaw {yaw}, size {size}");
        }
    }
    Ok(())
}

#[test]
fn a_reversed_near_face_is_still_reported() -> Result<(), String> {
    let mut mesh = primitives::cuboid([1.0; 3])?;
    for face in mesh.model.faces.values_mut() {
        face.reverse();
    }
    let camera = mesh.frame(&BTreeSet::new(), 0.0, 0.0);
    let image = mesh.shade(&camera, 32, false);
    let covered = image.covered.iter().filter(|&&hit| hit).count();
    assert!(covered > 0);
    assert_eq!(image.backfacing, covered);
    Ok(())
}
