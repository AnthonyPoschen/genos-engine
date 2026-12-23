//! Planted-defect tests for UE5 Nanite readiness (7 essential rules + UE 5.7 foliage checks).
//!
//! Each rule is verified to FAIL on a defective mesh (naming the offending rule and IDs)
//! and PASS on a clean mesh.

use std::collections::BTreeMap;

use genos_meshcheck::model::{Bone, CollisionMeta, Object};
use genos_meshcheck::nanite::{check, AssetRole};
use genos_meshcheck::{parse, run, Model, Options};

fn u64_id(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

fn f64_idx(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(0))
}

/// Build a clean 1 m cube with clean UVs and one render object.
fn clean_cube(scale: f64, origin: [f64; 3]) -> Model {
    let mut model = Model::default();
    let [ox, oy, oz] = origin;
    let pts = [
        [ox, oy, oz],
        [ox + scale, oy, oz],
        [ox + scale, oy + scale, oz],
        [ox, oy + scale, oz],
        [ox, oy, oz + scale],
        [ox + scale, oy, oz + scale],
        [ox + scale, oy + scale, oz + scale],
        [ox, oy + scale, oz + scale],
    ];
    for (i, p) in pts.into_iter().enumerate() {
        model.vertices.insert(u64_id(i + 1), p);
    }
    let faces: [(u64, [u64; 4]); 6] = [
        (1, [1, 4, 3, 2]),
        (2, [5, 6, 7, 8]),
        (3, [1, 2, 6, 5]),
        (4, [2, 3, 7, 6]),
        (5, [3, 4, 8, 7]),
        (6, [4, 1, 5, 8]),
    ];
    let uv_corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for (fid, corners) in faces {
        model.faces.insert(fid, corners.to_vec());
        let uv_map: BTreeMap<u64, [f64; 2]> = corners.into_iter().zip(uv_corners).collect();
        model.uvs.insert(fid, uv_map);
    }
    model.objects.insert(
        1,
        Object {
            name: "prop_body".into(),
            vertices: (1..=8).collect(),
        },
    );
    model
}

/// Build an `NxN` subdivided flat grid of size `size_m` x `size_m` (2 * N * N triangles) with clean UVs.
fn subdivided_grid(cells: usize, size_m: f64) -> Model {
    let mut model = Model::default();
    let stride = cells + 1;
    let step = size_m / f64_idx(cells);
    let mut all_verts = Vec::with_capacity(stride * stride);
    for y in 0..stride {
        for x in 0..stride {
            let vid = u64_id(y * stride + x + 1);
            model
                .vertices
                .insert(vid, [f64_idx(x) * step, f64_idx(y) * step, 0.0]);
            all_verts.push(vid);
        }
    }
    let mut fid = 1_u64;
    let inv_cells = 1.0 / f64_idx(cells);
    for y in 0..cells {
        for x in 0..cells {
            let v00 = u64_id(y * stride + x + 1);
            let v10 = u64_id(y * stride + x + 2);
            let v11 = u64_id((y + 1) * stride + x + 2);
            let v01 = u64_id((y + 1) * stride + x + 1);
            let u0 = f64_idx(x) * inv_cells;
            let u1 = f64_idx(x + 1) * inv_cells;
            let w0 = f64_idx(y) * inv_cells;
            let w1 = f64_idx(y + 1) * inv_cells;
            model.faces.insert(fid, vec![v00, v10, v11, v01]);
            model.uvs.insert(
                fid,
                BTreeMap::from([
                    (v00, [u0, w0]),
                    (v10, [u1, w0]),
                    (v11, [u1, w1]),
                    (v01, [u0, w1]),
                ]),
            );
            fid += 1;
        }
    }
    model.objects.insert(
        1,
        Object {
            name: "dense_panel".into(),
            vertices: all_verts,
        },
    );
    model
}

fn add_cube_part(model: &mut Model, obj_id: u64, name: &str, scale: f64, origin: [f64; 3]) {
    let base_v = model.vertices.keys().next_back().copied().unwrap_or(0);
    let base_f = model.faces.keys().next_back().copied().unwrap_or(0);
    let cube = clean_cube(scale, origin);
    let mut obj_verts = Vec::new();
    for (vid, pos) in cube.vertices {
        model.vertices.insert(base_v + vid, pos);
        obj_verts.push(base_v + vid);
    }
    for (fid, corners) in cube.faces {
        let shifted: Vec<u64> = corners.into_iter().map(|v| base_v + v).collect();
        model.faces.insert(base_f + fid, shifted);
    }
    for (fid, uv_map) in cube.uvs {
        let shifted: BTreeMap<u64, [f64; 2]> =
            uv_map.into_iter().map(|(v, uv)| (base_v + v, uv)).collect();
        model.uvs.insert(base_f + fid, shifted);
    }
    model.objects.insert(
        obj_id,
        Object {
            name: name.into(),
            vertices: obj_verts,
        },
    );
}

#[test]
fn clean_prop_passes_all_nanite_rules_and_serializes_json() {
    let model = clean_cube(1.0, [0.0, 0.0, 0.0]);
    let options = Options {
        nanite: true,
        asset_role: AssetRole::Prop,
        ..Options::default()
    };
    let report = run(&model, &options);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let nanite = report.nanite.as_ref();
    assert!(nanite.is_some());
    let json = report.to_json();
    assert!(json.get("nanite").is_some());
    assert!(report.summary().contains("nanite (prop):"));
}

#[test]
fn rule_1_density_flags_degenerate_zero_area_and_wasteful_prop_density() {
    let empty = Model::default();
    let r_empty = check(&empty, AssetRole::Prop, 2.0);
    assert!(r_empty.degenerate_area);
    assert!(
        r_empty.failures().iter().any(|f| f.contains("rule 1")),
        "{:?}",
        r_empty.failures()
    );

    // 16x16 grid = 512 tris on a 0.08m x 0.08m patch (0.0064 m^2) => 80,000 tris/m^2.
    // Exceeds Prop (50,000) but passes Hero (500,000).
    let mut dense = subdivided_grid(16, 0.08);
    dense.collision = Some(CollisionMeta {
        shapes: 1,
        triangles: 12,
    });
    let r_prop = check(&dense, AssetRole::Prop, 2.0);
    assert!(
        r_prop.failures().iter().any(|f| f.contains("rule 1")),
        "{:?}",
        r_prop.failures()
    );
    let r_hero = check(&dense, AssetRole::Hero, 2.0);
    assert!(
        !r_hero.failures().iter().any(|f| f.contains("rule 1")),
        "{:?}",
        r_hero.failures()
    );
}

#[test]
fn rule_2_sliver_triangles_flagged_with_face_id() {
    let mut model = clean_cube(1.0, [0.0, 0.0, 0.0]);
    model.vertices.insert(101, [2.0, 0.0, 0.0]);
    model.vertices.insert(102, [4.0, 0.0, 0.0]);
    model.vertices.insert(103, [3.0, 0.01, 0.0]);
    model.faces.insert(99, vec![101, 102, 103]);
    model.uvs.insert(
        99,
        BTreeMap::from([(101, [0.0, 0.0]), (102, [1.0, 0.0]), (103, [0.5, 0.01])]),
    );

    let report = check(&model, AssetRole::Prop, 2.0);
    assert!(
        report.sliver_faces.iter().any(|s| s.face == 99),
        "{:?}",
        report.sliver_faces
    );
    assert!(
        report.failures().iter().any(|f| f.contains("rule 2")),
        "{:?}",
        report.failures()
    );
}

#[test]
fn rule_3_overlapping_coplanar_faces_flagged_with_pair_ids() {
    let mut model = clean_cube(1.0, [0.0, 0.0, 0.0]);
    // Duplicate face 1 with reversed (anti-parallel) winding at the same plane.
    model.vertices.insert(201, [0.0, 0.0, 0.0002]);
    model.vertices.insert(202, [1.0, 0.0, 0.0002]);
    model.vertices.insert(203, [1.0, 1.0, 0.0002]);
    model.vertices.insert(204, [0.0, 1.0, 0.0002]);
    model.faces.insert(42, vec![201, 202, 203, 204]);
    model.uvs.insert(
        42,
        BTreeMap::from([
            (201, [0.0, 0.0]),
            (202, [1.0, 0.0]),
            (203, [1.0, 1.0]),
            (204, [0.0, 1.0]),
        ]),
    );

    let report = check(&model, AssetRole::Prop, 2.0);
    assert!(
        report.overlapping_faces.contains(&[1, 42]),
        "{:?}",
        report.overlapping_faces
    );
    assert!(
        report.failures().iter().any(|f| f.contains("rule 3")),
        "{:?}",
        report.failures()
    );
}

#[test]
fn rule_4_scale_flags_tiny_huge_and_non_finite_bounds() {
    let tiny = clean_cube(0.001, [0.0, 0.0, 0.0]);
    let r_tiny = check(&tiny, AssetRole::Prop, 2.0);
    assert!(
        r_tiny.failures().iter().any(|f| f.contains("rule 4")),
        "{:?}",
        r_tiny.failures()
    );

    let huge = clean_cube(400.0, [0.0, 0.0, 0.0]);
    let r_huge = check(&huge, AssetRole::Prop, 2.0);
    assert!(
        r_huge.failures().iter().any(|f| f.contains("rule 4")),
        "{:?}",
        r_huge.failures()
    );

    let mut bad = clean_cube(1.0, [0.0, 0.0, 0.0]);
    bad.vertices.insert(1, [f64::NAN, 0.0, 0.0]);
    let r_nan = check(&bad, AssetRole::Prop, 2.0);
    assert!(r_nan.non_finite_bounds);
    assert!(
        r_nan.failures().iter().any(|f| f.contains("rule 4")),
        "{:?}",
        r_nan.failures()
    );
}

#[test]
fn rule_5_modular_part_extent_flags_monolith_and_passes_split_parts() {
    // 12 m cube has diagonal ~20.78 m > 16.0 m limit.
    let monolith = clean_cube(12.0, [0.0, 0.0, 0.0]);
    let r_bad = check(&monolith, AssetRole::Architecture, 2.0);
    assert!(
        r_bad
            .oversized_parts
            .iter()
            .any(|p| p.name == "prop_body"),
        "{:?}",
        r_bad.oversized_parts
    );
    assert!(
        r_bad.failures().iter().any(|f| f.contains("rule 5")),
        "{:?}",
        r_bad.failures()
    );

    // Two 6 m modular parts (each diagonal ~10.39 m <= 16.0 m) pass Rule 5.
    let mut modular = Model::default();
    add_cube_part(&mut modular, 1, "wall_left", 6.0, [0.0, 0.0, 0.0]);
    add_cube_part(&mut modular, 2, "wall_right", 6.0, [7.0, 0.0, 0.0]);
    let r_ok = check(&modular, AssetRole::Architecture, 2.0);
    assert!(r_ok.failures().is_empty(), "{:?}", r_ok.failures());
}

#[test]
fn rule_6_uv_flags_missing_zero_area_and_stretched_uvs() {
    let mut unmapped = clean_cube(1.0, [0.0, 0.0, 0.0]);
    unmapped.uvs.clear();
    let r_unmapped = check(&unmapped, AssetRole::Prop, 2.0);
    assert!(
        r_unmapped.failures().iter().any(|f| f.contains("rule 6")),
        "{:?}",
        r_unmapped.failures()
    );

    let mut zero_uv = clean_cube(1.0, [0.0, 0.0, 0.0]);
    zero_uv.uvs.insert(
        1,
        BTreeMap::from([
            (1, [0.5, 0.5]),
            (4, [0.5, 0.5]),
            (3, [0.5, 0.5]),
            (2, [0.5, 0.5]),
        ]),
    );
    let r_zero = check(&zero_uv, AssetRole::Prop, 2.0);
    assert!(r_zero.uv_degenerate_faces.contains(&1));
    assert!(
        r_zero.failures().iter().any(|f| f.contains("rule 6")),
        "{:?}",
        r_zero.failures()
    );

    let mut stretched = clean_cube(1.0, [0.0, 0.0, 0.0]);
    for uv_map in stretched.uvs.values_mut() {
        for uv in uv_map.values_mut() {
            uv[0] *= 10.0;
        }
    }
    let r_stretch = check(&stretched, AssetRole::Prop, 2.0);
    assert!(
        r_stretch.failures().iter().any(|f| f.contains("rule 6")),
        "{:?}",
        r_stretch.failures()
    );
}

#[test]
fn rule_7_decoupled_collision_required_above_256_tris() {
    // 12x12 grid = 288 triangles (> 256) on 2m x 2m surface.
    let no_col = subdivided_grid(12, 2.0);
    let r_missing = check(&no_col, AssetRole::Prop, 2.0);
    assert!(
        r_missing.failures().iter().any(|f| f.contains("rule 7")),
        "{:?}",
        r_missing.failures()
    );

    // Adding a low-poly UCX_ collision object makes it pass.
    let mut with_ucx = subdivided_grid(12, 2.0);
    add_cube_part(&mut with_ucx, 2, "UCX_panel", 2.0, [0.0, 0.0, -0.5]);
    let r_ucx = check(&with_ucx, AssetRole::Prop, 2.0);
    assert!(r_ucx.failures().is_empty(), "{:?}", r_ucx.failures());
    assert_eq!(r_ucx.collision_shapes, 1);
    assert_eq!(r_ucx.collision_proxy_triangles, 12);

    // Too-dense collision proxy (> 256 tris) fails Rule 7.
    let mut dense_col = subdivided_grid(12, 2.0);
    dense_col.collision = Some(CollisionMeta {
        shapes: 1,
        triangles: 512,
    });
    let r_dense_col = check(&dense_col, AssetRole::Prop, 2.0);
    assert!(
        r_dense_col.failures().iter().any(|f| f.contains("rule 7")),
        "{:?}",
        r_dense_col.failures()
    );

    // project.json collision metadata parses cleanly.
    let json_text = r#"{"mesh":{"vertices":{"1":[0,0,0],"2":[1,0,0],"3":[1,1,0]},"faces":{"1":[1,2,3]},"collision":{"shapes":[{"type":"box"}],"triangles":12}}}"#;
    let parsed = parse(json_text);
    assert!(parsed.is_ok());
    if let Ok(m) = parsed {
        assert_eq!(
            m.collision,
            Some(CollisionMeta {
                shapes: 1,
                triangles: 12,
            })
        );
    }
}

#[test]
fn foliage_checks_flag_alpha_cards_and_monolithic_meshes_and_pass_modular_assembly() {
    // Clean modular foliage: 2 opaque 3D parts (trunk + branch_cluster) and a skeleton.
    let mut clean_tree = Model::default();
    add_cube_part(&mut clean_tree, 1, "trunk", 0.5, [0.0, 0.0, 0.0]);
    add_cube_part(&mut clean_tree, 2, "branch_cluster", 0.4, [0.0, 0.0, 0.6]);
    clean_tree.bones.push(Bone {
        name: "trunk_root".into(),
        position: [0.25, 0.25, 0.0],
        tail: Some([0.25, 0.25, 1.0]),
        ..Bone::default()
    });
    let r_clean = check(&clean_tree, AssetRole::Foliage, 2.0);
    assert!(r_clean.failures().is_empty(), "{:?}", r_clean.failures());
    if let Some(f) = &r_clean.foliage {
        assert!(f.assembly_ready);
        assert!(f.has_skeleton);
        assert_eq!(f.alpha_card_faces, Vec::<u64>::new());
    } else {
        assert!(r_clean.foliage.is_some());
    }

    // Planted alpha-card quad (isolated flat 2-triangle 0.5m x 0.5m card = 0.25 m^2).
    let mut with_card = clean_tree.clone();
    with_card.vertices.insert(501, [1.0, 0.0, 0.5]);
    with_card.vertices.insert(502, [1.5, 0.0, 0.5]);
    with_card.vertices.insert(503, [1.5, 0.5, 0.5]);
    with_card.vertices.insert(504, [1.0, 0.5, 0.5]);
    with_card.faces.insert(500, vec![501, 502, 503, 504]);
    with_card.uvs.insert(
        500,
        BTreeMap::from([
            (501, [0.0, 0.0]),
            (502, [1.0, 0.0]),
            (503, [1.0, 1.0]),
            (504, [0.0, 1.0]),
        ]),
    );
    let r_card = check(&with_card, AssetRole::Foliage, 2.0);
    assert!(
        r_card
            .failures()
            .iter()
            .any(|f| f.contains("alpha-cards")),
        "{:?}",
        r_card.failures()
    );

    // Monolithic single-part foliage fails assembly readiness.
    let single_part = clean_cube(1.0, [0.0, 0.0, 0.0]);
    let r_mono = check(&single_part, AssetRole::Foliage, 2.0);
    assert!(
        r_mono.failures().iter().any(|f| f.contains("assembly")),
        "{:?}",
        r_mono.failures()
    );
}

#[test]
fn asset_role_parses_all_variants_and_rejects_unknown() {
    assert_eq!("hero".parse::<AssetRole>(), Ok(AssetRole::Hero));
    assert_eq!("PROP".parse::<AssetRole>(), Ok(AssetRole::Prop));
    assert_eq!(
        "architecture".parse::<AssetRole>(),
        Ok(AssetRole::Architecture)
    );
    assert_eq!("foliage".parse::<AssetRole>(), Ok(AssetRole::Foliage));
    assert!("invalid".parse::<AssetRole>().is_err());
}
