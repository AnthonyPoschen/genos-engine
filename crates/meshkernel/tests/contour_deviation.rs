//! `outline_deviation` says which part of the form is off, by how much and
//! which way, along the whole contour. Fault cases: a plain ellipsoid
//! against a profile with a nose, a brow and a chin (all three must come
//! back as the worst spans), a jaw built too low, a crown that is too wide,
//! and one known bump (size, sign and place). A matched mesh must pass, a
//! masked part of the outline must be reported as unscored, and a span must
//! map back to mesh vertices a select can target.

#![allow(
    clippy::panic,
    reason = "a test helper that cannot build its fixture has nothing to assert"
)]

use genos_meshkernel::contour_deviation::{Deviation, Options};
use genos_meshkernel::shade::Camera;
use genos_meshkernel::{primitives, Mesh};

const B: f64 = 0.12;
const C: f64 = 0.10;

/// A head-sized ellipsoid: `b` tall, `c` deep, 0.08 wide.
fn sphere() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 48, 32).unwrap_or_default();
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0] * 0.08, p[1] * B, p[2] * C];
    }
    mesh
}

fn camera() -> Camera {
    Camera {
        yaw: -90.0,
        pitch: 0.0,
        center: [0.0; 3],
        extent: 1.0,
    }
}

/// The side outline of the ellipsoid in `[right, up]` with radial bumps
/// `(angle degrees, height in metres, width degrees)` added.
fn reference(bumps: &[(f64, f64, f64)]) -> Vec<[f64; 2]> {
    (0..360)
        .map(|d| {
            let deg = f64::from(d);
            let theta = deg.to_radians();
            let extra: f64 = bumps
                .iter()
                .map(|(at, height, width)| {
                    let gap = (deg - at + 540.0).rem_euclid(360.0) - 180.0;
                    height * (-(gap * gap) / (2.0 * width * width)).exp()
                })
                .sum();
            let (x, y) = (C * theta.cos(), B * theta.sin());
            let len = x.hypot(y);
            [x + extra * x / len, y + extra * y / len]
        })
        .collect()
}

fn options(spans: bool) -> Options {
    let named = |n: &str, b: [f64; 4]| (n.to_owned(), b);
    Options {
        grid: 768,
        step: 0.002,
        reach: 0.04,
        ignore: Vec::new(),
        spans: if spans {
            vec![
                named("nose", [0.085, -0.06, 0.2, 0.0]),
                named("chin", [-0.05, -0.2, 0.05, -0.1]),
                named("brow", [0.05, 0.04, 0.12, 0.1]),
                named("crown", [-0.03, 0.1, 0.03, 0.2]),
            ]
        } else {
            Vec::new()
        },
        landmarks: Vec::new(),
        landmark_reach: 0.02,
        vertex_reach: 0.004,
        scale: 1000.0,
        unit: "mm".into(),
    }
}

fn run(mesh: &Mesh, outline: &[[f64; 2]], options: &Options) -> Deviation {
    let faces = mesh.model.faces.keys().copied().collect();
    mesh.contour_deviation(&camera(), 0.2, outline, &faces, options)
        .unwrap_or_else(|e| panic!("{e}"))
}

fn span<'a>(d: &'a Deviation, name: &str) -> &'a genos_meshkernel::contour_deviation::SpanReport {
    d.spans.iter().find(|s| s.name == name).unwrap_or_else(|| {
        panic!(
            "no span {name}: {:?}",
            d.spans.iter().map(|s| s.name.clone()).collect::<Vec<_>>()
        )
    })
}

#[test]
fn a_matched_mesh_passes() {
    let d = run(&sphere(), &reference(&[]), &options(true));
    assert!(
        d.p95 < 0.0015 && d.max < 0.003,
        "p95 {} max {}",
        d.p95,
        d.max
    );
    assert_eq!(d.ignored, 0);
}

#[test]
fn a_plain_ellipsoid_fails_against_a_nose_brow_and_chin() {
    let d = run(
        &sphere(),
        &reference(&[(-12.0, 0.014, 5.0), (40.0, 0.006, 6.0), (-80.0, 0.014, 6.0)]),
        &options(true),
    );
    assert!(
        d.max > 0.012 && d.p95 > 0.003,
        "p95 {} max {}",
        d.p95,
        d.max
    );
    let top: Vec<&str> = d.spans.iter().take(3).map(|s| s.name.as_str()).collect();
    for want in ["nose", "chin", "brow"] {
        assert!(
            top.contains(&want),
            "{want} missing from the worst three {top:?}"
        );
    }
    for (name, size) in [("nose", 0.014), ("chin", 0.014), ("brow", 0.006)] {
        let s = span(&d, name);
        assert!(
            s.worst < 0.0 && (s.worst.abs() - size).abs() < 0.0025,
            "{name}: {}",
            s.says
        );
        assert!(s.says.contains("inside"), "{}", s.says);
    }
    assert!(
        span(&d, "chin").says.contains("high"),
        "the reference chin is lower than the mesh's: {}",
        span(&d, "chin").says
    );
}

#[test]
fn a_jaw_built_too_low_is_flagged_as_low_and_outside() {
    let mut mesh = sphere();
    let low: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] < -0.09)
        .map(|(v, _)| *v)
        .collect();
    mesh.translate_vertices(&low, [0.0, -0.015, 0.0])
        .unwrap_or_else(|e| panic!("{e}"));
    let d = run(&mesh, &reference(&[]), &options(false));
    let worst = &d.spans[0];
    assert!(worst.name.starts_with("bottom"), "{}", worst.says);
    assert!(
        worst.worst > 0.0 && (worst.worst - 0.015).abs() < 0.002,
        "{}",
        worst.says
    );
    assert!(
        worst.says.contains("low") && worst.says.contains("outside"),
        "{}",
        worst.says
    );
}

#[test]
fn a_crown_that_is_too_wide_is_flagged_as_high_and_outside() {
    let d = run(
        &sphere(),
        &reference(&[(90.0, -0.010, 12.0)]),
        &options(true),
    );
    let worst = &d.spans[0];
    assert_eq!(worst.name, "crown", "{}", worst.says);
    assert!(
        worst.worst > 0.0 && (worst.worst - 0.010).abs() < 0.002 && worst.says.contains("high"),
        "{}",
        worst.says
    );
}

#[test]
fn one_known_bump_is_found_in_its_span_with_its_size_and_sign() {
    let mut mesh = sphere();
    let top = mesh
        .model
        .vertices
        .iter()
        .max_by(|a, b| a.1[1].total_cmp(&b.1[1]))
        .map_or(0, |(v, _)| *v);
    mesh.translate_vertices(&[top], [0.0, 0.008, 0.0])
        .unwrap_or_else(|e| panic!("{e}"));
    let mut o = options(false);
    o.vertex_reach = 0.006;
    let d = run(&mesh, &reference(&[]), &o);
    let worst = &d.spans[0];
    assert_eq!(worst.name, "top", "{}", worst.says);
    assert!(
        worst.worst > 0.0 && (worst.worst - 0.008).abs() < 0.0015,
        "{}",
        worst.says
    );
    assert!(
        worst.vertices.contains(&top),
        "the span's vertices should include the bump's vertex"
    );
    assert!(
        d.spans.iter().skip(1).all(|s| s.worst.abs() < 0.003),
        "nothing else is off: {:?}",
        d.spans.iter().map(|s| s.says.clone()).collect::<Vec<_>>()
    );
}

#[test]
fn an_ignored_box_is_left_out_and_reported() {
    let mut o = options(false);
    o.ignore = vec![[-1.0, -1.0, 1.0, -0.09]];
    let d = run(&sphere(), &reference(&[(-80.0, 0.02, 6.0)]), &o);
    assert!(
        d.ignored > 0 && d.arc_ignored > 0.0,
        "ignored {} arc {}",
        d.ignored,
        d.arc_ignored
    );
    assert_eq!(d.scored + d.ignored, d.samples.len());
    assert!(
        d.max < 0.003,
        "the chin bump sits inside the ignored box: {}",
        d.max
    );
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12
}

#[test]
fn every_span_label_anchor_lies_on_its_own_arc() {
    let d = run(
        &sphere(),
        &reference(&[(-12.0, 0.014, 5.0), (40.0, 0.006, 6.0), (-80.0, 0.014, 6.0)]),
        &options(true),
    );
    assert!(d.spans.len() >= 5);
    for s in &d.spans {
        assert!(
            d.samples.iter().any(|x| x.span == s.name
                && x.deviation.is_some()
                && near(x.point, s.anchor)
                && near(x.normal, s.anchor_normal)),
            "{}: its label anchor {:?} is not one of its own samples",
            s.name,
            s.anchor
        );
    }
}

#[test]
fn landmarks_name_spans_so_the_nose_is_not_blamed_for_the_bridge() {
    let outline = reference(&[(-12.0, 0.014, 5.0)]);
    let mut o = options(false);
    // The tip of the bump (the outline point at -12 degrees), and a point on
    // the upper bridge where the mesh and the reference agree.
    o.landmarks = vec![
        ("nose-tip".into(), outline[348]),
        ("bridge".into(), outline[20]),
    ];
    o.landmark_reach = 0.03;
    let d = run(&sphere(), &outline, &o);
    assert_eq!(d.spans[0].name, "nose-tip", "{}", d.spans[0].says);
    assert!(
        (d.spans[0].worst.abs() - 0.014).abs() < 0.0025,
        "{}",
        d.spans[0].says
    );
    let bridge = span(&d, "bridge");
    assert!(
        bridge.worst.abs() < 0.003,
        "the bridge is right and must not carry the nose error: {}",
        bridge.says
    );
}

#[test]
fn a_label_is_written_on_both_halves_in_its_colour() {
    let mesh = sphere();
    let spec = genos_meshkernel::regions::Focus {
        center: [0.0; 3],
        radius: 0.2,
        yaw: 0.0,
        pitch: 0.0,
        size: 128,
        isolate: false,
        reference: None,
        crop: [0.0, 0.0, 1.0, 1.0],
    };
    let label = genos_meshkernel::regions::Label {
        text: "A".into(),
        at: [-0.1, 0.1],
        colour: [255, 230, 0],
        scale: 2,
    };
    let png = mesh
        .focus_png_annotated(&spec, &[], 1, &[label])
        .unwrap_or_default();
    let image = genos_load::decode_image(&png).unwrap_or_else(|e| panic!("{e:?}"));
    // View (-0.1, 0.1) is pixel (32, 32); the top bar of an A is lit from its second column.
    for half in [0_u32, 128] {
        assert_eq!(
            image.pixel(32 + half + 4, 32).map(|p| [p[0], p[1], p[2]]),
            Some([255, 230, 0]),
            "half {half}"
        );
    }
}

#[test]
fn a_slot_in_the_outline_is_measured_by_straight_distance_not_along_its_walls() {
    // A square seen side on, against the same square with a slot 30 mm deep
    // and 20 mm wide cut down into its top. Along the slot's walls the
    // normal runs across the slot and on through the mesh; the true gap is
    // never more than the slot's depth.
    let mesh = primitives::cuboid([0.2, 0.2, 0.2]).unwrap_or_else(|e| panic!("{e}"));
    let (h, w, depth) = (0.1, 0.01, 0.03);
    let outline = vec![
        [-h, -h],
        [h, -h],
        [h, h],
        [w, h],
        [w, h - depth],
        [-w, h - depth],
        [-w, h],
        [-h, h],
    ];
    let d = run(&mesh, &outline, &options(false));
    assert!(
        d.grazing > 0,
        "the slot walls should be measured by straight distance"
    );
    assert!(
        d.max <= depth + 0.001,
        "max {} over the slot depth {depth}",
        d.max
    );
    assert!(
        d.max >= depth - 0.002,
        "the slot floor is {depth} off: max {}",
        d.max
    );
}
