//! Surface probes, and strokes projected along a view.

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::multires::Stroke;
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

fn sphere() -> Mesh {
    primitives::uv_sphere(1.0, 64, 48).unwrap_or_default()
}

#[test]
fn a_probe_finds_the_skin_facing_the_view() {
    let mesh = sphere();
    let front = mesh.probe([0.0, 0.0], 0.0, 0.0, [0.0; 3]);
    let Some(front) = front else {
        assert_eq!("front probe", "missed");
        return;
    };
    assert!((front.point[2] - 1.0).abs() < 0.01, "{front:?}");
    assert!(front.normal[2] > 0.99 && front.front, "{front:?}");

    // From the right side (yaw 90), 0.3 toward the back and 0.2 up.
    let side = mesh.probe([0.3, 0.2], 90.0, 0.0, [0.0; 3]);
    let Some(side) = side else {
        assert_eq!("side probe", "missed");
        return;
    };
    let want_x = (1.0f64 - 0.13).sqrt();
    assert!((side.point[0] - want_x).abs() < 0.01, "{side:?}");
    assert!(
        (side.point[1] - 0.2).abs() < 1e-9 && (side.point[2] + 0.3).abs() < 1e-9,
        "{side:?}"
    );
    assert!(mesh.probe([1.5, 0.0], 0.0, 0.0, [0.0; 3]).is_none());
}

#[test]
fn a_probe_names_the_part_it_hit() {
    let mut mesh = sphere();
    let front: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[2] > 0.5)
        .map(|(id, _)| *id)
        .collect();
    let _ = mesh.add_part("face", None, &front, &[]);
    let hit = mesh.probe([0.0, 0.0], 0.0, 0.0, [0.0; 3]);
    assert_eq!(hit.and_then(|h| h.part), Some("face".to_owned()));
    let back = mesh.probe([0.0, 0.0], 180.0, 0.0, [0.0; 3]);
    assert_eq!(back.map(|h| h.part), Some(None));
}

/// Grab with a point in front of the sphere at x 0.5: projected from the
/// front, the dab lands at x 0.5; snapped to the nearest point, it lands
/// where the line to the centre meets the skin, nearer the middle.
#[test]
fn a_projected_stroke_lands_behind_the_point_not_nearest_it() {
    let moved_most = |project: Option<[f64; 3]>| {
        let mut mesh = sphere();
        let before = mesh.model.vertices.clone();
        let _ = mesh.brush_stroke(&Stroke {
            kind: Brush::Grab,
            path: vec![[0.5, 0.0, 1.5]],
            radius: 0.1,
            strength: [0.0, 0.0],
            spacing: 0.25,
            jitter: 0.0,
            seed: 0,
            on_surface: true,
            delta: [0.0, 0.0, 0.05],
            mirror: None,
            project,
            tip: genos_meshkernel::tip::Tip::default(),
            value: None,
        });
        mesh.model
            .vertices
            .iter()
            .map(|(id, p)| ((p[2] - before[id][2]).abs(), p[0]))
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
            .1
    };
    let projected = moved_most(Some([0.0, 0.0, 1.0]));
    let nearest = moved_most(None);
    assert!(
        (projected - 0.5).abs() < 0.05,
        "projected lands at x {projected}"
    );
    assert!(nearest < 0.4, "nearest lands at x {nearest}");
}
