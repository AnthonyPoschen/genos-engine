//! Starter parts for features: named, selected, with the right shape.

use genos_meshkernel::features::Feature;
use genos_meshkernel::Mesh;

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[test]
fn an_eyeball_and_its_lid_shell_are_separate_parts_with_an_opening() {
    let mut mesh = Mesh::new();
    let centre = [0.03, 0.0, 0.08];
    assert!(mesh
        .add_feature(Feature::Eyeball, "eye_r", centre, 0.012, 0.0)
        .is_ok());
    assert_eq!(mesh.selection.faces.len(), mesh.model.faces.len());
    let lid = mesh.add_feature(Feature::LidShell, "lid_r", centre, 0.012, 0.0);
    assert!(lid.is_ok());
    let eye = mesh.part_vertices("eye_r", false).unwrap_or_default();
    let shell = mesh.part_vertices("lid_r", false).unwrap_or_default();
    assert!(eye.is_disjoint(&shell));
    // The eyeball's poles are on the view axis: its front pole looks down +z.
    let front = eye
        .iter()
        .map(|v| mesh.model.vertices[v])
        .fold(f64::MIN, |a, p| a.max(p[2]));
    assert!((front - (centre[2] + 0.012)).abs() < 1e-9);
    // The shell sits outside the eye, in front of its centre, and has an
    // opening: no shell vertex lies straight in front of the eye.
    for v in &shell {
        let p = mesh.model.vertices[v];
        assert!(distance(p, centre) > 0.012);
        assert!(p[2] > centre[2] - 1e-9);
        let off = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
        assert!(off > 0.002, "the opening is open: {p:?}");
    }
    assert!(mesh
        .add_feature(Feature::Eyeball, "eye_r", centre, 0.01, 0.0)
        .is_err());
    assert!(mesh
        .add_feature(Feature::Eyeball, "eye_l", centre, 0.0, 0.0)
        .is_err());
}

#[test]
fn an_ear_faces_the_side_it_is_turned_to() {
    let mut mesh = Mesh::new();
    assert!(mesh
        .add_feature(Feature::Ear, "ear_r", [0.08, 0.0, 0.0], 0.03, 90.0)
        .is_ok());
    let points: Vec<[f64; 3]> = mesh.model.vertices.values().copied().collect();
    let span = |k: usize| {
        let lo = points.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
        let hi = points.iter().map(|p| p[k]).fold(f64::MIN, f64::max);
        hi - lo
    };
    // Thin across the view (now x), tall in y, narrower in z.
    assert!(
        span(0) < span(2) && span(2) < span(1),
        "{} {} {}",
        span(0),
        span(1),
        span(2)
    );
    assert!(mesh
        .add_feature(
            Feature::Nostril,
            "nostril_r",
            [0.01, -0.04, 0.1],
            0.006,
            0.0
        )
        .is_ok());
    assert!(Feature::parse("tail").is_err());
}
