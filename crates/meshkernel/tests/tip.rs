//! Brush falloff curves and feathering.

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::primitives;
use genos_meshkernel::tip::{Falloff, Tip};

fn every() -> Vec<Falloff> {
    vec![
        Falloff::Smooth,
        Falloff::Sphere,
        Falloff::Sharp,
        Falloff::Linear,
        Falloff::Custom(vec![1.0, 0.8, 0.0]),
    ]
}

#[test]
fn each_falloff_is_full_at_the_centre_and_fades_to_the_rim() {
    for falloff in every() {
        let tip = Tip::new(falloff.clone(), 1.0).unwrap_or_default();
        assert_eq!(tip.weight(0.0, 1.0), Some(1.0), "{}", falloff.name());
        assert!(
            tip.weight(0.9999, 1.0).unwrap_or(1.0) < 0.05,
            "{}",
            falloff.name()
        );
        assert_eq!(tip.weight(1.0, 1.0), None);
        let mut last = 1.0;
        for k in 0..=100 {
            let w = tip.weight(f64::from(k) / 101.0, 1.0).unwrap_or(0.0);
            assert!(w <= last + 1e-12, "{} rises at {k}", falloff.name());
            last = w;
        }
    }
    let constant = Tip::new(Falloff::Constant, 1.0).unwrap_or_default();
    assert_eq!(constant.weight(0.99, 1.0), Some(1.0));
}

#[test]
fn the_shapes_differ_half_way_out() {
    let half = |f: Falloff| {
        Tip::new(f, 1.0)
            .unwrap_or_default()
            .weight(0.5, 1.0)
            .unwrap_or(0.0)
    };
    assert!((half(Falloff::Smooth) - 0.5).abs() < 1e-12);
    assert!((half(Falloff::Sharp) - 0.25).abs() < 1e-12);
    assert!(half(Falloff::Sphere) > 0.85);
    // Custom [1, 1, 0]: full to half way, then a straight fade.
    let custom = Tip::new(Falloff::Custom(vec![1.0, 1.0, 0.0]), 1.0).unwrap_or_default();
    assert!((custom.weight(0.5, 1.0).unwrap_or(0.0) - 1.0).abs() < 1e-12);
    assert!((custom.weight(0.75, 1.0).unwrap_or(0.0) - 0.5).abs() < 1e-12);
}

#[test]
fn a_feathered_tip_keeps_a_solid_core_and_fades_only_its_rim() {
    let tip = Tip::new(Falloff::Smooth, 0.25).unwrap_or_default();
    for d in [0.0, 0.3, 0.6, 0.75] {
        assert_eq!(tip.weight(d, 1.0), Some(1.0), "core at {d}");
    }
    let mid = tip.weight(0.875, 1.0).unwrap_or(0.0);
    assert!(
        (mid - 0.5).abs() < 1e-12,
        "half way through the band: {mid}"
    );
    assert!(Tip::new(Falloff::Smooth, 0.0).is_err());
    assert!(Tip::new(Falloff::Smooth, 1.5).is_err());
    assert!(Falloff::parse("custom", Some(&[1.0])).is_err());
    assert!(Falloff::parse("custom", Some(&[1.0, 2.0])).is_err());
    assert!(Falloff::parse("spiky", None).is_err());
}

/// A sharp tip moves the rim of a dab less than the default; the default
/// tip is the brush's old smoothstep, bit for bit.
#[test]
fn brushes_follow_the_tip() {
    let sphere = || primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    let moved = |tip: &Tip| {
        let mut mesh = sphere();
        let before = mesh.model.vertices.clone();
        let _ = mesh.brush_tip(Brush::Inflate, [0.0, 1.0, 0.0], 0.6, 0.1, [0.0; 3], tip);
        mesh.model
            .vertices
            .iter()
            .map(|(id, p)| {
                let q = before[id];
                let d =
                    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                (before[id][1], d)
            })
            .collect::<Vec<_>>()
    };
    let mut plain = sphere();
    let _ = plain.brush(Brush::Inflate, [0.0, 1.0, 0.0], 0.6, 0.1, [0.0; 3]);
    let mut default = sphere();
    let _ = default.brush_tip(
        Brush::Inflate,
        [0.0, 1.0, 0.0],
        0.6,
        0.1,
        [0.0; 3],
        &Tip::default(),
    );
    assert_eq!(plain.model.vertices, default.model.vertices);
    // Rim: vertices about 0.4 to 0.55 from the pole.
    let rim = |m: &[(f64, f64)]| {
        m.iter()
            .filter(|(y, _)| (0.85..0.92).contains(y))
            .map(|(_, d)| d)
            .sum::<f64>()
    };
    let smooth = moved(&Tip::default());
    let sharp = moved(&Tip::new(Falloff::Sharp, 1.0).unwrap_or_default());
    let solid = moved(&Tip::new(Falloff::Smooth, 0.3).unwrap_or_default());
    assert!(
        rim(&sharp) < rim(&smooth) * 0.8,
        "sharp {} smooth {}",
        rim(&sharp),
        rim(&smooth)
    );
    assert!(
        rim(&solid) > rim(&smooth) * 1.2,
        "feathered {} smooth {}",
        rim(&solid),
        rim(&smooth)
    );
}
