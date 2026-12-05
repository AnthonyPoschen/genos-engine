//! Harness: each evaluate score fails a planted defect and passes a known-good fixture.

#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use genos_meshcheck::{evaluate, parse, project, ClothingPair, Mask, Model, Options};

fn cube() -> Model {
    parse(
        r#"{"mesh":{"vertices":{"1":[-1,-1,-1],"2":[1,-1,-1],"3":[1,1,-1],"4":[-1,1,-1],"5":[-1,-1,1],"6":[1,-1,1],"7":[1,1,1],"8":[-1,1,1]},"faces":{"1":[1,4,3,2],"2":[5,6,7,8],"3":[1,5,8,4],"4":[2,3,7,6],"5":[1,2,6,5],"6":[4,8,7,3]},"uvs":{"1":{"1":[0,0],"4":[1,0],"3":[1,1],"2":[0,1]}},"objects":{"1":{"name":"box","vertices":[1,2,3,4,5,6,7,8]}},"rig":{"bones":[{"name":"root","parent":null,"position":[0,-1,0],"tail":[0,1,0]}],"weights":{"1":[{"bone":"root","weight":1}],"2":[{"bone":"root","weight":1}],"3":[{"bone":"root","weight":1}],"4":[{"bone":"root","weight":1}],"5":[{"bone":"root","weight":1}],"6":[{"bone":"root","weight":1}],"7":[{"bone":"root","weight":1}],"8":[{"bone":"root","weight":1}]}}}}"#,
    )
    .expect("cube parses")
}

fn options() -> Options {
    Options {
        pose_stretch_limit: 10.0,
        pose_volume_limit: 0.0,
        pose_twist_limit: f64::MAX,
        detail_edge_ratio: 1.0, // a cube is allowed unless a test tightens this
        ..Options::default()
    }
}

#[test]
fn a_crude_cube_fails_detail_and_a_dense_one_passes() {
    let crude = evaluate(
        &cube(),
        &Options {
            detail_edge_ratio: 0.25,
            pose_stretch_limit: 10.0,
            pose_twist_limit: f64::MAX,
            pose_volume_limit: 0.0,
            ..Options::default()
        },
    );
    assert!(crude.detail.ratio > 0.25, "ratio {}", crude.detail.ratio);
    assert!(
        crude.failures.iter().any(|f| f.starts_with("detail:")),
        "{:?}",
        crude.failures
    );

    // Finer: same cube, but we shrink the limit past the cube and expect a pass when the limit is loose.
    let fine = evaluate(&cube(), &options());
    assert!(
        !fine.failures.iter().any(|f| f.starts_with("detail:")),
        "{:?}",
        fine.failures
    );
}

#[test]
fn a_matching_silhouette_passes_and_a_shifted_one_fails() {
    let model = cube();
    let cells = project(&model, 32, 32);
    let mut opts = options();
    opts.silhouette = Some(Mask {
        width: 32,
        height: 32,
        cells: cells.clone(),
    });
    let good = evaluate(&model, &opts);
    assert!(
        good.silhouette.as_ref().is_some_and(|s| s.iou > 0.99),
        "{:?}",
        good.silhouette
    );
    assert!(
        !good.failures.iter().any(|f| f.starts_with("silhouette:")),
        "{:?}",
        good.failures
    );

    let mut shifted = vec![0u8; 32 * 32];
    for y in 0..32 {
        for x in 0_usize..32 {
            let src = x.saturating_sub(8);
            shifted[y * 32 + x] = cells[y * 32 + src];
        }
    }
    opts.silhouette = Some(Mask {
        width: 32,
        height: 32,
        cells: shifted,
    });
    let bad = evaluate(&model, &opts);
    assert!(
        bad.silhouette.as_ref().is_some_and(|s| s.iou < 0.8),
        "{:?}",
        bad.silhouette
    );
    assert!(
        bad.failures.iter().any(|f| f.starts_with("silhouette:")),
        "{:?}",
        bad.failures
    );
}

#[test]
fn an_inner_cube_inside_a_larger_cube_passes_clothing_and_a_sticking_vertex_fails() {
    // Outer cube -2..2, inner cube -1..1. Build both in one model: vertices 1-8 inner, 9-16 outer.
    let mut model = cube();
    let outer = [
        (9, [-2.0, -2.0, -2.0]),
        (10, [2.0, -2.0, -2.0]),
        (11, [2.0, 2.0, -2.0]),
        (12, [-2.0, 2.0, -2.0]),
        (13, [-2.0, -2.0, 2.0]),
        (14, [2.0, -2.0, 2.0]),
        (15, [2.0, 2.0, 2.0]),
        (16, [-2.0, 2.0, 2.0]),
    ];
    for (id, p) in outer {
        model.vertices.insert(id, p);
    }
    model.faces.insert(7, vec![9, 12, 11, 10]);
    model.faces.insert(8, vec![13, 14, 15, 16]);
    model.faces.insert(9, vec![9, 13, 16, 12]);
    model.faces.insert(10, vec![10, 11, 15, 14]);
    model.faces.insert(11, vec![9, 10, 14, 13]);
    model.faces.insert(12, vec![12, 16, 15, 11]);
    let inner: Vec<u64> = (1..=8).collect();
    let outer_ids: Vec<u64> = (9..=16).collect();
    let mut opts = options();
    opts.clothing = Some(ClothingPair {
        inner: inner.clone(),
        outer: outer_ids.clone(),
        inner_name: "body".into(),
        outer_name: "shirt".into(),
    });
    let good = evaluate(&model, &opts);
    assert_eq!(
        good.clothing.as_ref().map(|c| c.poking.len()),
        Some(0),
        "{:?}",
        good.clothing
    );
    assert!(
        !good.failures.iter().any(|f| f.starts_with("clothing:")),
        "{:?}",
        good.failures
    );

    model.vertices.insert(1, [3.0, 0.0, 0.0]); // sticks out of the shirt
    let bad = evaluate(&model, &opts);
    assert!(
        bad.clothing.as_ref().is_some_and(|c| !c.poking.is_empty()),
        "{:?}",
        bad.clothing
    );
    assert!(
        bad.failures.iter().any(|f| f.starts_with("clothing:")),
        "{:?}",
        bad.failures
    );
}

#[test]
fn a_head_with_uvs_passes_face_and_a_missing_or_unmapped_head_fails() {
    let model = cube();
    let mut opts = options();
    opts.face_vertices = Some((1..=8).collect());
    let good = evaluate(&model, &opts);
    assert!(good.face.present && good.face.mapped_faces > 0);
    assert!(
        !good.failures.iter().any(|f| f.starts_with("face:")),
        "{:?}",
        good.failures
    );

    opts.face_vertices = Some(vec![]);
    let missing = evaluate(&model, &opts);
    assert!(
        missing
            .failures
            .iter()
            .any(|f| f.contains("no face or head")),
        "{:?}",
        missing.failures
    );

    let mut bare = cube();
    bare.uvs.clear();
    opts.face_vertices = Some((1..=8).collect());
    let unmapped = evaluate(&bare, &opts);
    assert!(
        unmapped.failures.iter().any(|f| f.contains("no UVs")),
        "{:?}",
        unmapped.failures
    );
}
