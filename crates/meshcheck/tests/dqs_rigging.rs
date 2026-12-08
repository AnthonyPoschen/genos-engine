//! Deterministic tests for P3.1 (DQS), P3.4 (3-loop joint check), and P3.5 (correctives).

#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;

use genos_meshcheck::model::{Bone, BoneDriver, CorrectiveShape, Driver, Influence, Model};
use genos_meshcheck::skin::{check_joint_loops, skin_pose};
use genos_meshcheck::{evaluate, parse, run, Options};

fn frac(i: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap_or(0))
}

fn signed_volume(model: &Model, verts: &BTreeMap<u64, [f64; 3]>) -> f64 {
    let mut total = 0.0;
    for corners in model.faces.values() {
        let p: Vec<[f64; 3]> = corners
            .iter()
            .filter_map(|c| verts.get(c).copied())
            .collect();
        for k in 1..p.len().saturating_sub(1) {
            let (a, b, c) = (p[0], p[k], p[k + 1]);
            let cross = [
                b[1] * c[2] - b[2] * c[1],
                b[2] * c[0] - b[0] * c[2],
                b[0] * c[1] - b[1] * c[0],
            ];
            total += (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0;
        }
    }
    total
}

fn ring_mean_radius(ring: &[u64], verts: &BTreeMap<u64, [f64; 3]>) -> f64 {
    let n = frac(ring.len());
    let mut c = [0.0; 3];
    for id in ring {
        let p = verts[id];
        for k in 0..3 {
            c[k] += p[k] / n;
        }
    }
    let sum: f64 = ring
        .iter()
        .map(|id| {
            let p = verts[id];
            ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt()
        })
        .sum();
    sum / n
}

/// Closed cylinder along Y (`y in [-1, 1]`, radius `radius`) with explicit ring heights.
fn cylinder_model(ys: &[f64], segments: usize, radius: f64, dqs_blend: f64) -> (Model, Vec<Vec<u64>>) {
    let mut model = Model::default();
    let mut id = 1_u64;
    let mut rings = Vec::with_capacity(ys.len());
    for &y in ys {
        let mut ring = Vec::with_capacity(segments);
        for i in 0..segments {
            let angle = std::f64::consts::TAU * frac(i) / frac(segments);
            model
                .vertices
                .insert(id, [radius * angle.cos(), y, radius * angle.sin()]);
            ring.push(id);
            id += 1;
        }
        rings.push(ring);
    }
    let mut face = 1_u64;
    for r in 0..rings.len() - 1 {
        for i in 0..segments {
            let j = (i + 1) % segments;
            model.faces.insert(
                face,
                vec![rings[r][i], rings[r + 1][i], rings[r + 1][j], rings[r][j]],
            );
            face += 1;
        }
    }
    model
        .faces
        .insert(face, rings[rings.len() - 1].iter().rev().copied().collect());
    face += 1;
    model.faces.insert(face, rings[0].clone());
    model.bones = vec![
        Bone {
            name: "lower".into(),
            parent: None,
            position: [0.0, -1.0, 0.0],
            tail: Some([0.0, 0.0, 0.0]),
            dqs_blend,
        },
        Bone {
            name: "upper".into(),
            parent: Some("lower".into()),
            position: [0.0, 0.0, 0.0],
            tail: Some([0.0, 1.0, 0.0]),
            dqs_blend,
        },
    ];
    for (ring, &y) in rings.iter().zip(ys) {
        let t = ((y + 0.25) / 0.5).clamp(0.0, 1.0);
        let list = if t <= 1e-9 {
            vec![Influence {
                bone: "lower".into(),
                weight: 1.0,
            }]
        } else if t >= 1.0 - 1e-9 {
            vec![Influence {
                bone: "upper".into(),
                weight: 1.0,
            }]
        } else {
            vec![
                Influence {
                    bone: "lower".into(),
                    weight: 1.0 - t,
                },
                Influence {
                    bone: "upper".into(),
                    weight: t,
                },
            ]
        };
        for &v in ring {
            model.weights.insert(v, list.clone());
        }
    }
    (model, rings)
}

#[test]
fn dqs_preserves_cylinder_volume_and_radius_under_90_twist_and_120_bend_while_lbs_collapses() {
    let ys = [-1.0, -0.6, -0.25, -0.1, 0.0, 0.1, 0.25, 0.6, 1.0];
    let mid_idx = 4;
    let (dqs_model, rings) = cylinder_model(&ys, 16, 0.12, 1.0);
    let (lbs_model, _) = cylinder_model(&ys, 16, 0.12, 0.0);
    let mid_ring = &rings[mid_idx];
    let rest_vol = signed_volume(&dqs_model, &dqs_model.vertices);
    let rest_rad = ring_mean_radius(mid_ring, &dqs_model.vertices);

    // 90 degree twist about Y
    let twist_rot = BTreeMap::from([("upper", [0.0, 90.0, 0.0])]);
    let dqs_twist = skin_pose(&dqs_model, &twist_rot);
    let lbs_twist = skin_pose(&lbs_model, &twist_rot);
    let dqs_twist_rad = ring_mean_radius(mid_ring, &dqs_twist.vertices) / rest_rad;
    let lbs_twist_rad = ring_mean_radius(mid_ring, &lbs_twist.vertices) / rest_rad;
    let dqs_twist_vol = signed_volume(&dqs_model, &dqs_twist.vertices) / rest_vol;
    assert!(
        dqs_twist_rad > 0.99,
        "DQS 90° twist radius retention should be >99%, got {dqs_twist_rad:.4}"
    );
    assert!(
        dqs_twist_vol > 0.95,
        "DQS 90° twist volume retention should be >95%, got {dqs_twist_vol:.4}"
    );
    assert!(
        lbs_twist_rad < 0.75,
        "LBS 90° twist should collapse mid-ring radius (<75%), got {lbs_twist_rad:.4}"
    );

    // 120 degree bend about Z
    let bend_rot = BTreeMap::from([("upper", [0.0, 0.0, 120.0])]);
    let dqs_bend = skin_pose(&dqs_model, &bend_rot);
    let lbs_bend = skin_pose(&lbs_model, &bend_rot);
    let dqs_bend_rad = ring_mean_radius(mid_ring, &dqs_bend.vertices) / rest_rad;
    let lbs_bend_rad = ring_mean_radius(mid_ring, &lbs_bend.vertices) / rest_rad;
    let dqs_bend_vol = signed_volume(&dqs_model, &dqs_bend.vertices) / rest_vol;
    let lbs_bend_vol = signed_volume(&lbs_model, &lbs_bend.vertices) / rest_vol;
    assert!(
        dqs_bend_rad > 0.95,
        "DQS 120° bend cross-section radius retention should be >95%, got {dqs_bend_rad:.4}"
    );
    assert!(
        dqs_bend_vol > 0.95,
        "DQS 120° bend volume retention should be >95%, got {dqs_bend_vol:.4}"
    );
    assert!(
        lbs_bend_rad < 0.80 && lbs_bend_vol < 0.95,
        "LBS 120° bend should collapse radius ({lbs_bend_rad:.4}) and volume ({lbs_bend_vol:.4})"
    );

    // Combined 90° twist + 120° bend
    let combo_rot = BTreeMap::from([("upper", [0.0, 90.0, 120.0])]);
    let dqs_combo = skin_pose(&dqs_model, &combo_rot);
    let lbs_combo = skin_pose(&lbs_model, &combo_rot);
    let dqs_combo_rad = ring_mean_radius(mid_ring, &dqs_combo.vertices) / rest_rad;
    let lbs_combo_rad = ring_mean_radius(mid_ring, &lbs_combo.vertices) / rest_rad;
    let dqs_combo_vol = signed_volume(&dqs_model, &dqs_combo.vertices) / rest_vol;
    assert!(
        dqs_combo_rad > 0.95 && dqs_combo_vol > 0.95,
        "DQS 90° twist + 120° bend should preserve >95% radius ({dqs_combo_rad:.4}) and volume ({dqs_combo_vol:.4})"
    );
    assert!(
        lbs_combo_rad < 0.70,
        "LBS 90° twist + 120° bend should collapse mid-ring radius, got {lbs_combo_rad:.4}"
    );
}

#[test]
fn pose_and_evaluate_report_joint_volume_retention_and_three_loop_diagnostics() {
    let (one_loop, _) = cylinder_model(&[-1.0, 0.0, 1.0], 12, 0.15, 1.0);
    let loops_1 = check_joint_loops(&one_loop);
    assert_eq!(loops_1.len(), 1);
    assert_eq!(loops_1[0].bone, "upper");
    assert_eq!(loops_1[0].loops, 1);
    assert!(!loops_1[0].adequate);

    let (three_loop, _) = cylinder_model(&[-1.0, -0.5, -0.1, 0.0, 0.1, 0.5, 1.0], 12, 0.15, 1.0);
    let opts = Options {
        pose_stretch_limit: 10.0,
        detail_edge_ratio: 1.0,
        ..Options::default()
    };
    let rep = run(&three_loop, &opts);
    assert_eq!(rep.pose.joint_loops.len(), 1);
    assert_eq!(rep.pose.joint_loops[0].loops, 3);
    assert!(rep.pose.joint_loops[0].adequate);
    assert_eq!(rep.pose.joint_volume.len(), 1);
    let jv = &rep.pose.joint_volume[0];
    assert_eq!(jv.bone, "upper");
    assert!(
        jv.volume_retention > 0.95,
        "DQS volume retention should be >0.95, got {}",
        jv.volume_retention
    );
    assert!(
        jv.twist_retention.is_some_and(|r| r > 0.99),
        "DQS twist retention should be >0.99, got {:?}",
        jv.twist_retention
    );

    let eval = evaluate(&three_loop, &opts);
    let json_text = genos_json::encode(&eval.to_json());
    assert!(json_text.contains("\"joint_volume\""), "{json_text}");
    assert!(json_text.contains("\"joint_loops\""), "{json_text}");
    assert!(json_text.contains("\"adequate\":true"), "{json_text}");
    // Non-breaking: a 1-loop joint does not add a failure to evaluate.
    let eval_1 = evaluate(&one_loop, &opts);
    assert!(
        !eval_1.failures.iter().any(|f| f.contains("loop")),
        "joint_loops must be non-breaking: {:?}",
        eval_1.failures
    );
}

#[test]
fn corrective_shape_gives_zero_at_rest_smooth_midpoint_and_exact_delta_at_trigger() {
    let (mut base, rings) = cylinder_model(&[-1.0, -0.1, 0.0, 0.1, 1.0], 8, 0.15, 1.0);
    let target_v = rings[2][0];
    let delta = [0.05, 0.12, -0.03];
    let base_rest = skin_pose(&base, &BTreeMap::new()).vertices[&target_v];
    let base_mid = skin_pose(&base, &BTreeMap::from([("upper", [0.0, 0.0, 60.0])])).vertices[&target_v];
    let base_full = skin_pose(&base, &BTreeMap::from([("upper", [0.0, 0.0, 90.0])])).vertices[&target_v];

    base.correctives.push(CorrectiveShape {
        name: "elbow_bulge".into(),
        driver: Driver::Bone(BoneDriver { bone: "upper".into(), axis: [0.0, 0.0, 1.0], trigger_deg: 90.0, falloff_deg: 60.0 }),
        deltas: BTreeMap::from([(target_v, delta)]),
    });

    let corr_rest = skin_pose(&base, &BTreeMap::new()).vertices[&target_v];
    let corr_mid = skin_pose(&base, &BTreeMap::from([("upper", [0.0, 0.0, 60.0])])).vertices[&target_v];
    let corr_full = skin_pose(&base, &BTreeMap::from([("upper", [0.0, 0.0, 90.0])])).vertices[&target_v];

    for k in 0..3 {
        assert!(
            (corr_rest[k] - base_rest[k]).abs() < 1e-12,
            "rest pose must have 0 delta"
        );
        // Midpoint of [30, 90] is 60° -> smoothstep(0.5) = 0.5
        assert!(
            ((corr_mid[k] - base_mid[k]) - 0.5 * delta[k]).abs() < 1e-9,
            "midpoint should apply 0.5x delta"
        );
        assert!(
            ((corr_full[k] - base_full[k]) - delta[k]).abs() < 1e-9,
            "full trigger angle should apply exact delta"
        );
    }

    // Verify JSON parsing backward compatibility and corrective loading.
    let legacy_json = r#"{"mesh":{"vertices":{"1":[0,0,0],"2":[1,0,0],"3":[0,1,0]},"faces":{"1":[1,2,3]},"rig":{"bones":[{"name":"root","parent":null,"position":[0,0,0],"tail":[0,1,0]}],"weights":{"1":[{"bone":"root","weight":1}]}}}}"#;
    let legacy = parse(legacy_json).expect("legacy json parses");
    assert!((legacy.bones[0].dqs_blend - 1.0).abs() < 1e-12);
    assert_eq!(legacy.correctives.len(), 0);

    let corr_json = r#"{"mesh":{"vertices":{"1":[0,0,0],"2":[1,0,0],"3":[0,1,0]},"faces":{"1":[1,2,3]},"rig":{"bones":[{"name":"root","parent":null,"position":[0,0,0],"tail":[0,1,0],"dqs_blend":0.5}],"weights":{"1":[{"bone":"root","weight":1}]},"correctives":[{"name":"c1","bone":"root","axis_index":2,"trigger_deg":90,"falloff_deg":45,"deltas":{"1":[0.1,0.2,0.3]}}]}}}"#;
    let parsed = parse(corr_json).expect("corrective json parses");
    assert!((parsed.bones[0].dqs_blend - 0.5).abs() < 1e-12);
    assert_eq!(parsed.correctives.len(), 1);
    assert_eq!(parsed.correctives[0].bone().map(|d| d.axis), Some([0.0, 0.0, 1.0]));
    assert_eq!(parsed.correctives[0].deltas[&1], [0.1, 0.2, 0.3]);
}
