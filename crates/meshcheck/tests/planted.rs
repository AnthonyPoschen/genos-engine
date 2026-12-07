//! Each check finds a bug planted in a small rigged box, and names where.

#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use genos_meshcheck::{parse, run, Model, Options, Report};

fn nth(i: usize) -> u64 {
    u64::try_from(i).unwrap_or(0)
}

fn frac(i: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap_or(0))
}

const FACES: [(u32, [u32; 4]); 6] = [
    (1, [1, 4, 3, 2]),
    (2, [5, 6, 7, 8]),
    (3, [1, 2, 6, 5]),
    (4, [2, 3, 7, 6]),
    (5, [3, 4, 8, 7]),
    (6, [4, 1, 5, 8]),
];

/// A box with three bones: root under the bottom, upper and tip over the top.
fn project(faces: &[(u32, [u32; 4])], weight_of_vertex_1: &str, uv_scale_face_1: f64) -> String {
    let points = [
        (1, [0, 0, 0]),
        (2, [1, 0, 0]),
        (3, [1, 1, 0]),
        (4, [0, 1, 0]),
        (5, [0, 0, 1]),
        (6, [1, 0, 1]),
        (7, [1, 1, 1]),
        (8, [0, 1, 1]),
    ];
    let vertices: Vec<String> = points
        .iter()
        .map(|(id, p)| format!("\"{id}\":[{},{},{}]", p[0], p[1], p[2]))
        .collect();
    let face_list: Vec<String> = faces
        .iter()
        .map(|(id, c)| format!("\"{id}\":{c:?}"))
        .collect();
    let uvs: Vec<String> = faces
        .iter()
        .map(|(id, c)| {
            let scale = if *id == 1 { uv_scale_face_1 } else { 1.0 };
            let corners = [(0.0, 0.0), (scale, 0.0), (scale, 1.0), (0.0, 1.0)];
            let each: Vec<String> = c
                .iter()
                .zip(corners)
                .map(|(v, (u, w))| format!("\"{v}\":[{},{}]", u * 0.2, w * 0.2))
                .collect();
            format!("\"{id}\":{{{}}}", each.join(","))
        })
        .collect();
    let mut weights = vec![format!("\"1\":{weight_of_vertex_1}")];
    weights
        .extend(["2", "3", "4"].map(|v| format!("\"{v}\":[{{\"bone\":\"root\",\"weight\":1.0}}]")));
    weights.extend(["5", "6", "7", "8"].map(|v| {
        format!(
            "\"{v}\":[{{\"bone\":\"upper\",\"weight\":0.5}},{{\"bone\":\"tip\",\"weight\":0.5}}]"
        )
    }));
    format!(
        "{{\"mesh\":{{\"vertices\":{{{}}},\"faces\":{{{}}},\"uvs\":{{{}}},\"objects\":{{\"1\":{{\"name\":\"box\",\"vertices\":[1,2,3,4,5,6,7,8]}}}},\
         \"rig\":{{\"bones\":[{{\"name\":\"root\",\"parent\":null,\"position\":[0.5,0.5,0.0],\"tail\":[0.5,0.5,0.5]}},\
         {{\"name\":\"upper\",\"parent\":\"root\",\"position\":[0.5,0.5,0.5],\"tail\":[0.5,0.5,1.0]}},\
         {{\"name\":\"tip\",\"parent\":\"upper\",\"position\":[0.5,0.5,1.0]}}],\"weights\":{{{}}}}}}}}}",
        vertices.join(","),
        face_list.join(","),
        uvs.join(","),
        weights.join(",")
    )
}

fn good_weight() -> String {
    "[{\"bone\":\"root\",\"weight\":1.0}]".into()
}

fn report(text: &str) -> Report {
    let options = Options {
        pose_stretch_limit: 10.0,
        pose_volume_limit: 0.0,
        pose_twist_limit: f64::INFINITY,
        ..Options::default()
    };
    run(&parse(text).expect("the fixture parses"), &options)
}

#[test]
fn a_clean_box_has_no_failures() {
    let r = report(&project(&FACES, &good_weight(), 1.0));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(
        (
            r.topology.faces,
            r.topology.triangles,
            r.topology.boundary_edges
        ),
        (6, 12, 0)
    );
    assert_eq!(r.skin.weighted_vertices, 8);
    assert!(r.uv.stretch_p95 < 1.0 + 1e-9, "{}", r.uv.stretch_p95);
    assert_eq!(r.pose.poses, 12);
}

#[test]
fn a_flipped_face_is_named_by_its_edges() {
    let mut faces = FACES;
    faces[1].1 = [5, 8, 7, 6];
    let r = report(&project(&faces, &good_weight(), 1.0));
    assert_eq!(
        r.topology.inconsistent_winding.len(),
        4,
        "{:?}",
        r.topology.inconsistent_winding
    );
    assert!(
        r.failures
            .iter()
            .any(|f| f.starts_with("topology:") && f.contains("winding")),
        "{:?}",
        r.failures
    );
}

#[test]
fn a_bad_weight_is_named_by_vertex_and_bone() {
    let r = report(&project(&FACES, "[{\"bone\":\"tip\",\"weight\":1.0}]", 1.0));
    assert_eq!(r.skin.mismatches.len(), 1);
    let m = &r.skin.mismatches[0];
    assert_eq!((m.vertex, m.dominant.as_str()), (1, "tip"));
    assert!(
        r.failures.iter().any(|f| f.starts_with("skin:")),
        "{:?}",
        r.failures
    );
}

#[test]
fn weights_that_do_not_sum_to_one_and_vertices_without_weights_are_listed() {
    let r = report(&project(
        &FACES,
        "[{\"bone\":\"root\",\"weight\":0.4}]",
        1.0,
    ));
    assert_eq!(r.skin.off_sum_vertices, vec![1]);
    let r = report(&project(&FACES, "[]", 1.0));
    assert_eq!(r.skin.unweighted_vertices, vec![1]);
}

#[test]
fn a_stretched_face_is_the_worst_uv_face() {
    let r = report(&project(&FACES, &good_weight(), 4.0));
    let worst = r.uv.worst.first().expect("a worst face");
    assert_eq!(worst.face, 1);
    assert!(worst.stretch > 3.0, "{}", worst.stretch);
}

#[test]
fn the_triangle_budget_is_graded() {
    let model = parse(&project(&FACES, &good_weight(), 1.0)).expect("parses");
    let r = run(
        &model,
        &Options {
            triangle_budget: Some(10),
            pose_stretch_limit: 10.0,
            ..Options::default()
        },
    );
    assert!(
        r.failures
            .iter()
            .any(|f| f.contains("12 triangles over the budget of 10")),
        "{:?}",
        r.failures
    );
}

#[test]
fn a_hard_skinned_joint_stretches_in_the_stress_poses() {
    let model = parse(&project(&FACES, &good_weight(), 1.0)).expect("parses");
    let r = run(&model, &Options::default());
    let worst = r.pose.worst_per_bone.first().expect("a bone stretches");
    assert!(
        worst.bone == "upper" || worst.bone == "tip",
        "{}",
        worst.bone
    );
    assert!(worst.ratio > 1.0);
    let fails = r.pose.failures();
    assert!(
        fails.iter().any(|f| f.contains("run auto_weights")),
        "{fails:?}"
    );
    assert!(
        r.pose
            .over_limit_vertices
            .iter()
            .any(|v| fails.iter().any(|f| f.contains(&v.to_string()))),
        "failures {fails:?} vertices {:?}",
        r.pose.over_limit_vertices
    );
    let json = genos_json::encode(&r.to_json());
    assert!(json.contains("auto_weights"), "{json}");
}

#[test]
fn the_report_is_json_and_text() {
    let r = report(&project(&FACES, "[]", 1.0));
    let text = genos_json::encode(&r.to_json());
    assert!(text.contains("\"ok\":false"), "{text}");
    assert!(
        r.summary()
            .contains("FAIL skin: 1 vertices with no weights"),
        "{}",
        r.summary()
    );
}

fn tube_rings(mid_blend: bool, dqs_blend: f64) -> Model {
    // 8-sided tube along Y, three rings at y = -1, 0, 1, radius 1.
    let mut model = Model::default();
    let mut id = 1u64;
    let mut rings = [[0u64; 8]; 3];
    for (r, y) in [-1.0, 0.0, 1.0].into_iter().enumerate() {
        for (i, slot) in rings[r].iter_mut().enumerate() {
            let a = std::f64::consts::TAU * frac(i) / 8.0;
            model.vertices.insert(id, [a.cos(), y, a.sin()]);
            *slot = id;
            id += 1;
        }
    }
    let mut face = 1u64;
    for r in 0..2 {
        for i in 0..8 {
            let j = (i + 1) % 8;
            model.faces.insert(
                face,
                vec![rings[r][i], rings[r + 1][i], rings[r + 1][j], rings[r][j]],
            );
            face += 1;
        }
    }
    // caps
    model
        .faces
        .insert(face, rings[2].into_iter().rev().collect());
    face += 1;
    model.faces.insert(face, rings[0].into_iter().collect());
    model.bones = vec![
        genos_meshcheck::model::Bone {
            name: "root".into(),
            parent: None,
            position: [0.0, -1.0, 0.0],
            tail: Some([0.0, 0.0, 0.0]),
            dqs_blend,
        },
        genos_meshcheck::model::Bone {
            name: "upper".into(),
            parent: Some("root".into()),
            position: [0.0, 0.0, 0.0],
            tail: Some([0.0, 1.0, 0.0]),
            dqs_blend,
        },
    ];
    let w = |bone: &str, weight: f64| genos_meshcheck::model::Influence {
        bone: bone.into(),
        weight,
    };
    for &v in &rings[0] {
        model.weights.insert(v, vec![w("root", 1.0)]);
    }
    for &v in &rings[2] {
        model.weights.insert(v, vec![w("upper", 1.0)]);
    }
    for &v in &rings[1] {
        if mid_blend {
            model
                .weights
                .insert(v, vec![w("root", 0.5), w("upper", 0.5)]);
        } else {
            model.weights.insert(v, vec![w("root", 1.0)]);
        }
    }
    model
}

fn box_model(bone_from: [f64; 3], bone_to: [f64; 3]) -> Model {
    let mut model = Model::default();
    let points = [
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    for (i, p) in points.iter().enumerate() {
        model.vertices.insert(nth(i + 1), *p);
    }
    let faces = [
        [1, 4, 3, 2],
        [5, 6, 7, 8],
        [1, 5, 8, 4],
        [2, 3, 7, 6],
        [1, 2, 6, 5],
        [4, 8, 7, 3],
    ];
    for (i, c) in faces.iter().enumerate() {
        model.faces.insert(nth(i + 1), c.to_vec());
    }
    model.bones = vec![genos_meshcheck::model::Bone {
        name: "root".into(),
        parent: None,
        position: bone_from,
        tail: Some(bone_to),
        ..genos_meshcheck::model::Bone::default()
    }];
    for id in 1..=8 {
        model.weights.insert(
            id,
            vec![genos_meshcheck::model::Influence {
                bone: "root".into(),
                weight: 1.0,
            }],
        );
    }
    model
}

#[test]
fn a_blended_joint_fails_the_candy_wrapper_and_a_hard_joint_passes() {
    let bad = run(
        &tube_rings(true, 0.0),
        &Options {
            pose_stretch_limit: 10.0,
            pose_volume_limit: 0.0,
            pose_twist_limit: 2.0,
            ..Options::default()
        },
    );
    assert!(
        bad.pose.worst_twist.as_ref().is_some_and(|t| t.ratio > 2.0),
        "LBS blended mid-ring should collapse, got {:?}",
        bad.pose.worst_twist
    );
    assert!(
        bad.failures.iter().any(|f| f.contains("candy-wrapper")),
        "{:?}",
        bad.failures
    );
    let good = run(
        &tube_rings(false, 0.0),
        &Options {
            pose_stretch_limit: 10.0,
            pose_volume_limit: 0.0,
            pose_twist_limit: 2.0,
            ..Options::default()
        },
    );
    assert!(
        good.pose
            .worst_twist
            .as_ref()
            .is_none_or(|t| t.ratio <= 2.0),
        "hard weights should keep the radius, got {:?}",
        good.pose.worst_twist
    );
    assert!(
        !good.failures.iter().any(|f| f.contains("candy-wrapper")),
        "{:?}",
        good.failures
    );
    let dqs = run(
        &tube_rings(true, 1.0),
        &Options {
            pose_stretch_limit: 10.0,
            pose_volume_limit: 0.0,
            pose_twist_limit: 2.0,
            ..Options::default()
        },
    );
    assert!(
        dqs.pose
            .worst_twist
            .as_ref()
            .is_none_or(|t| t.ratio <= 1.01),
        "DQS blended mid-ring should preserve radius, got {:?}",
        dqs.pose.worst_twist
    );
    assert!(
        !dqs.failures.iter().any(|f| f.contains("candy-wrapper")),
        "{:?}",
        dqs.failures
    );
}

#[test]
fn an_aligned_bone_passes_fit_and_an_offset_bone_fails() {
    let aligned = run(
        &box_model([0.0, -1.0, 0.0], [0.0, 1.0, 0.0]),
        &Options::default(),
    );
    let bone = aligned.fit.bones.first().expect("a bone");
    assert!(aligned.fit.closed);
    assert!(
        bone.outside_fraction < 0.05,
        "outside {}",
        bone.outside_fraction
    );
    assert!(
        !aligned.failures.iter().any(|f| f.starts_with("fit:")),
        "{:?}",
        aligned.failures
    );
    let offset = run(
        &box_model([3.0, -1.0, 0.0], [3.0, 1.0, 0.0]),
        &Options::default(),
    );
    let bone = offset.fit.bones.first().expect("a bone");
    assert!(
        bone.outside_fraction > 0.9,
        "outside {}",
        bone.outside_fraction
    );
    assert!(
        offset
            .failures
            .iter()
            .any(|f| f.starts_with("fit:") && f.contains("outside")),
        "{:?}",
        offset.failures
    );
}

#[test]
fn a_pose_failure_names_vertices_far_from_the_bones() {
    use genos_meshcheck::model::{Bone, Influence, Model};
    use std::collections::BTreeMap;
    let influence = |bone: &str| {
        vec![Influence {
            bone: bone.into(),
            weight: 1.0,
        }]
    };
    let model = Model {
        vertices: BTreeMap::from([
            (1, [0.0, 0.0, 0.0]),
            (2, [0.0, 1.0, 0.0]),
            (3, [4.0, 0.0, 0.0]),
            (4, [4.0, 1.0, 0.0]),
        ]),
        faces: BTreeMap::from([(1, vec![1, 2, 4, 3])]),
        bones: vec![
            Bone {
                name: "hip".into(),
                parent: None,
                position: [0.0, 0.0, 0.0],
                tail: Some([0.0, 1.0, 0.0]),
                ..Bone::default()
            },
            Bone {
                name: "spine".into(),
                parent: Some("hip".into()),
                position: [0.0, 1.0, 0.0],
                tail: Some([0.0, 2.0, 0.0]),
                ..Bone::default()
            },
        ],
        weights: BTreeMap::from([
            (1, influence("hip")),
            (2, influence("spine")),
            (3, influence("hip")),
            (4, influence("spine")),
        ]),
        ..Model::default()
    };
    let r = run(&model, &Options::default());
    assert!(
        r.pose.over_limit_vertices.contains(&3) && r.pose.over_limit_vertices.contains(&4),
        "{:?}",
        r.pose.over_limit_vertices
    );
    let hint = r.pose.hint.as_deref().unwrap_or("");
    assert!(hint.contains("add a bone"), "{hint}");
    assert!(hint.contains('3') && hint.contains('4'), "{hint}");
    assert!(
        r.failures.iter().any(|f| f.contains("add a bone")),
        "{:?}",
        r.failures
    );
}
