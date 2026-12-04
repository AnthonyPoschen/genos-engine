//! Multires sculpt levels and seeded strokes.

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::multires::{Level, Stroke};
use genos_meshkernel::primitives;

fn stroke(seed: u64) -> Stroke {
    Stroke {
        kind: Brush::Draw,
        path: vec![[-0.4, 0.5, 0.5], [0.4, 0.5, 0.5]],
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
    }
}

#[test]
fn a_level_subdivides_and_reports_both_levels() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let info = mesh.multires_add(2);
    let Ok(info) = info else {
        assert_eq!(format!("{info:?}"), "ok");
        return;
    };
    assert_eq!((info.low_faces, info.high_faces), (6, 96));
    assert_eq!(info.active, Level::High);
    assert_eq!(mesh.model.faces.len(), 96);
    assert!(mesh.multires_add(4).is_err(), "4 levels at most");
    assert!(mesh.multires_level(Level::Low).is_ok());
    assert!(mesh.multires_add(1).is_err(), "raise from the high level");
}

#[test]
fn sculpted_detail_follows_a_low_level_edit() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(mesh.multires_add(3).is_ok());
    assert!(mesh
        .brush(Brush::Inflate, [0.0, 0.5, 0.0], 0.3, 0.05, [0.0; 3])
        .is_ok());
    let sculpted = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    assert!(sculpted > 0.04, "{sculpted}");
    assert!(mesh.multires_level(Level::Low).is_ok());
    assert_eq!(mesh.model.faces.len(), 6);
    let ids: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.translate_vertices(&ids, [2.0, 0.0, 0.0]).is_ok());
    assert!(mesh.multires_level(Level::High).is_ok());
    let min_x = mesh
        .model
        .vertices
        .values()
        .map(|p| p[0])
        .fold(f64::MAX, f64::min);
    assert!(min_x > 1.0, "the high level moved with the low: {min_x}");
    let kept = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    assert!((kept - sculpted).abs() < 1e-9, "{kept} vs {sculpted}");
}

#[test]
fn a_low_topology_edit_is_refused_on_the_way_back_up() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(mesh.multires_add(1).is_ok());
    assert!(mesh.multires_level(Level::Low).is_ok());
    let first = mesh.model.faces.keys().next().copied().unwrap_or_default();
    assert!(mesh.extrude_faces(&[first], 0.2).is_ok());
    assert!(mesh.multires_level(Level::High).is_err());
    assert_eq!(mesh.multires_info().map(|i| i.active), Some(Level::Low));
}

#[test]
fn apply_keeps_the_high_level() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(mesh.multires_add(1).is_ok());
    assert!(mesh.multires_level(Level::Low).is_ok());
    assert!(mesh.multires_apply().is_ok());
    assert_eq!(mesh.model.faces.len(), 24);
    assert!(mesh.multires.is_none());
}

#[test]
fn strokes_repeat_for_a_seed_and_differ_between_seeds() {
    let run = |seed: u64| {
        let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
        let _ = mesh.multires_add(3);
        let dabs = mesh.brush_stroke(&stroke(seed)).map_or(0, |(d, _)| d);
        (dabs, mesh.model.vertices)
    };
    let (dabs, a) = run(7);
    let (_, b) = run(7);
    let (_, c) = run(8);
    assert_eq!(
        dabs, 17,
        "0.8 long at 0.05 spacing is 16 steps and the start"
    );
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn a_mirrored_stroke_matches_the_same_stroke_drawn_on_both_sides() {
    let base = || primitives::uv_sphere(1.0, 48, 32).unwrap_or_default();
    let one_side = Stroke {
        path: vec![[0.3, 0.4, 0.8], [0.5, 0.2, 0.8]],
        kind: Brush::Grab,
        delta: [0.05, 0.0, 0.05],
        jitter: 0.0,
        mirror: None,
        ..stroke(3)
    };
    let mut by_hand = base();
    let _ = by_hand.brush_stroke(&one_side);
    let _ = by_hand.brush_stroke(&Stroke {
        path: vec![[-0.3, 0.4, 0.8], [-0.5, 0.2, 0.8]],
        delta: [-0.05, 0.0, 0.05],
        ..one_side.clone()
    });
    let mut mirrored = base();
    let applied = mirrored.brush_stroke(&Stroke {
        mirror: Some(0),
        ..one_side.clone()
    });
    let worst = by_hand
        .model
        .vertices
        .iter()
        .filter_map(|(id, p)| {
            let q = mirrored.model.vertices.get(id)?;
            Some((0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f64::max))
        })
        .fold(0.0, f64::max);
    assert!(worst < 1e-9, "mirror matches two strokes: {worst}");
    // Jittered too, the result stays symmetric about x: each vertex has a
    // partner at -x. (Off the surface: snapping to the nearest triangle
    // follows each quad's diagonal, which isn't mirrored.)
    let mut mirrored = base();
    let _ = mirrored.brush_stroke(&Stroke {
        mirror: Some(0),
        jitter: 0.3,
        on_surface: false,
        ..one_side.clone()
    });
    let moved: Vec<[f64; 3]> = mirrored.model.vertices.values().copied().collect();
    for p in &moved {
        assert!(
            moved.iter().any(|q| (q[0] + p[0]).abs() < 1e-9
                && (q[1] - p[1]).abs() < 1e-9
                && (q[2] - p[2]).abs() < 1e-9),
            "no mirror partner for {p:?}"
        );
    }
    assert!(matches!(applied, Ok((dabs, _)) if dabs > 2));
    let refused = base().brush_stroke(&Stroke {
        mirror: Some(3),
        ..one_side
    });
    assert!(refused.is_err());
}
