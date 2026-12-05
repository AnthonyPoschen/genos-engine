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
