#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "tests abort on fixture failure")
)]

//! Phase 2 Nanite Cluster DAG cook and `.gcook` v3 format tests.

#[path = "../../../tests/scratch.rs"]
mod scratch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use genos_bake::{BakeMode, BakeSettings};
use genos_cook::{
    build_cluster_dag, cook_with, decode, encode, Cooked, CookedMesh, Input, Threads,
    FORMAT_VERSION, MAGIC,
};
use genos_load::{
    decode_geometry, import_file, sha256, AssemblyPartRef, ClusterDag, CookedError, CookedWindBone,
    GltfMesh, MeshInstance, MeshLod, Primitive, GCOOK_VERSION, LIMITS_128_128, LIMITS_64_128,
    LIMITS_64_64,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../load/fixtures")
        .join(name)
}

fn bake_settings(dir: &Path) -> BakeSettings {
    BakeSettings {
        mode: BakeMode::OnLoad,
        cache_dir: dir.join("bake"),
        ..BakeSettings::default()
    }
}

/// Build an `nx × ny` subdivided heightfield sheet (`2 * nx * ny` triangles).
fn grid_mesh(nx: u16, ny: u16, material: Option<usize>) -> GltfMesh {
    let cols = usize::from(nx) + 1;
    let rows = usize::from(ny) + 1;
    let mut positions = Vec::with_capacity(cols * rows);
    let mut normals = Vec::with_capacity(cols * rows);
    let mut texcoords = Vec::with_capacity(cols * rows);
    let width_f = f32::from(nx).max(1.0);
    let height_f = f32::from(ny).max(1.0);

    for y in 0..=ny {
        for x in 0..=nx {
            let u = f32::from(x) / width_f;
            let v = f32::from(y) / height_f;
            let px = (u - 0.5) * 8.0;
            let pz = (v - 0.5) * 8.0;
            let py = 0.35 * (px * 0.9).sin() * (pz * 0.7).cos();
            positions.push([px, py, pz]);
            normals.push([0.0, 1.0, 0.0]);
            texcoords.push([u, v]);
        }
    }

    let mut indices = Vec::with_capacity(usize::from(nx) * usize::from(ny) * 6);
    for y in 0..usize::from(ny) {
        for x in 0..usize::from(nx) {
            let i00 = u32::try_from(y * cols + x).unwrap();
            let i10 = u32::try_from(y * cols + x + 1).unwrap();
            let i01 = u32::try_from((y + 1) * cols + x).unwrap();
            let i11 = u32::try_from((y + 1) * cols + x + 1).unwrap();
            indices.extend_from_slice(&[i00, i01, i10, i10, i01, i11]);
        }
    }

    GltfMesh {
        name: Some("grid".to_string()),
        primitives: vec![Primitive {
            positions,
            normals,
            texcoords,
            texcoord_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices,
            material,
            joints: Vec::new(),
            weights: Vec::new(),
        }],
    }
}

/// Build a closed UV sphere (`2 * stacks * slices` triangles).
fn sphere_mesh(stacks: u16, slices: u16) -> GltfMesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut texcoords = Vec::new();
    let f_stacks = f32::from(stacks).max(1.0);
    let f_slices = f32::from(slices).max(1.0);

    for st in 0..=stacks {
        let v = f32::from(st) / f_stacks;
        let phi = v * std::f32::consts::PI;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();
        for sl in 0..=slices {
            let u = f32::from(sl) / f_slices;
            let theta = u * std::f32::consts::TAU;
            let nx = sin_phi * theta.cos();
            let ny = cos_phi;
            let nz = sin_phi * theta.sin();
            positions.push([nx * 2.0, ny * 2.0, nz * 2.0]);
            normals.push([nx, ny, nz]);
            texcoords.push([u, v]);
        }
    }

    let stride = usize::from(slices) + 1;
    let mut indices = Vec::new();
    for st in 0..usize::from(stacks) {
        for sl in 0..usize::from(slices) {
            let a = u32::try_from(st * stride + sl).unwrap();
            let b = u32::try_from((st + 1) * stride + sl).unwrap();
            let c = u32::try_from(st * stride + sl + 1).unwrap();
            let d = u32::try_from((st + 1) * stride + sl + 1).unwrap();
            indices.extend_from_slice(&[a, b, c, c, b, d]);
        }
    }

    GltfMesh {
        name: Some("sphere".to_string()),
        primitives: vec![Primitive {
            positions,
            normals,
            texcoords,
            texcoord_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices,
            material: Some(0),
            joints: Vec::new(),
            weights: Vec::new(),
        }],
    }
}

fn quantized_positions_of_cluster(dag: &ClusterDag, cluster_id: u32) -> Vec<[i32; 3]> {
    let header = dag.clusters.iter().find(|c| c.id == cluster_id).unwrap();
    let page = dag.page(header.page_id).unwrap();
    let start = usize::try_from(header.vertex_offset).unwrap();
    let count = usize::from(header.vertex_count);
    page.positions_q[start..start + count].to_vec()
}

#[test]
fn determinism_two_cooks_produce_identical_gcook_v3_bytes_and_sha256() {
    let dir = scratch::unique_temp_dir();
    let s = bake_settings(&dir);
    let doc = import_file(fixture("cube.gltf")).unwrap();

    let first = cook_with(&doc, &s, Threads::ONE).unwrap();
    let second = cook_with(&doc, &s, Threads::all()).unwrap();
    let bytes_a = encode(&first);
    let bytes_b = encode(&second);

    assert_eq!(bytes_a, bytes_b);
    assert_eq!(sha256(&bytes_a), sha256(&bytes_b));
    assert_eq!(first.cluster_dags.len(), first.meshes.len());

    let mesh = sphere_mesh(24, 32);
    let dag_a = build_cluster_dag(&mesh, LIMITS_64_64);
    let dag_b = build_cluster_dag(&mesh, LIMITS_64_64);
    assert_eq!(dag_a, dag_b);
    assert_eq!(dag_a.root_page.sha256, dag_b.root_page.sha256);
}

#[test]
fn exact_leaf_triangle_coverage_matches_source_mesh() {
    let grid = grid_mesh(24, 24, Some(0));
    let expected_grid_tris = grid.primitives[0].indices.len() / 3;
    let grid_dag = build_cluster_dag(&grid, LIMITS_64_64);
    let leaf_tris: usize = grid_dag
        .clusters
        .iter()
        .filter(|c| c.is_leaf)
        .map(|c| usize::from(c.triangle_count))
        .sum();
    assert_eq!(leaf_tris, expected_grid_tris);

    let sphere = sphere_mesh(20, 28);
    let expected_sphere_tris = sphere.primitives[0].indices.len() / 3;
    let sphere_dag = build_cluster_dag(&sphere, LIMITS_64_64);
    let sphere_leaf_tris: usize = sphere_dag
        .clusters
        .iter()
        .filter(|c| c.is_leaf)
        .map(|c| usize::from(c.triangle_count))
        .sum();
    assert_eq!(sphere_leaf_tris, expected_sphere_tris);
    assert!(
        sphere_dag.clusters.iter().any(|c| !c.is_leaf),
        "sphere should build multiple DAG mip levels"
    );
}

#[test]
fn monotonic_parent_error_holds_for_every_cluster_and_group() {
    let mesh = sphere_mesh(24, 32);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);

    assert!(!dag.groups.is_empty(), "expected multi-level DAG groups");
    let by_id: BTreeMap<u32, _> = dag.clusters.iter().map(|c| (c.id, c)).collect();

    for c in &dag.clusters {
        assert!(
            c.parent_error >= c.self_error,
            "cluster {} has parent_error {} < self_error {}",
            c.id,
            c.parent_error,
            c.self_error
        );
        if c.is_leaf {
            assert_eq!(c.self_error, 0.0);
        }
    }

    for group in &dag.groups {
        let mut max_child = 0.0_f32;
        for &cid in &group.cluster_indices {
            let child = by_id[&cid];
            max_child = max_child.max(child.self_error);
            assert_eq!(child.group_id, group.id);
            assert_eq!(child.parent_error, group.parent_error);
        }
        assert!(
            group.parent_error >= max_child && group.parent_error > 0.0,
            "group {} parent_error {} must be >= max child error {}",
            group.id,
            group.parent_error,
            max_child
        );
    }
}

#[test]
fn watertight_cut_coverage_across_near_mid_far_distances() {
    let mesh = sphere_mesh(24, 32);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    let proj_scale = 1080.0 / (2.0 * (std::f32::consts::FRAC_PI_3 * 0.5).tan());

    let near_cut = dag.select_cut([0.0, 0.0, 2.5], 1.0, proj_scale, 1.0);
    let mid_cut = dag.select_cut([0.0, 0.0, 35.0], 1.0, proj_scale, 1.0);
    let far_cut = dag.select_cut([0.0, 0.0, 50_000.0], 1.0, proj_scale, 1.0);

    assert_ne!(near_cut.len(), 0);
    assert_ne!(mid_cut.len(), 0);
    assert_ne!(far_cut.len(), 0);

    let leaf_ids: BTreeSet<u32> = dag
        .clusters
        .iter()
        .filter(|c| c.is_leaf)
        .map(|c| c.id)
        .collect();
    let root_ids: BTreeSet<u32> = dag
        .clusters
        .iter()
        .filter(|c| !c.parent_error.is_finite())
        .map(|c| c.id)
        .collect();

    let near_set: BTreeSet<u32> = near_cut.iter().copied().collect();
    let far_set: BTreeSet<u32> = far_cut.iter().copied().collect();
    assert_eq!(near_set, leaf_ids, "near camera should select all leaves");
    assert_eq!(far_set, root_ids, "far camera should select root cluster(s)");
    assert!(
        far_cut.len() < near_cut.len(),
        "far cut ({}) should have fewer clusters than near cut ({})",
        far_cut.len(),
        near_cut.len()
    );

    // Verify shared border vertices across adjacent clusters in every cut match bit-identically.
    for cut in [&near_cut, &mid_cut, &far_cut] {
        let mut q_owners: BTreeMap<[i32; 3], Vec<(u32, [f32; 3])>> = BTreeMap::new();
        for &cid in cut {
            let header = dag.clusters.iter().find(|c| c.id == cid).unwrap();
            let page = dag.page(header.page_id).unwrap();
            for q in quantized_positions_of_cluster(&dag, cid) {
                let deq = page.dequantize(q);
                q_owners.entry(q).or_default().push((cid, deq));
            }
        }
        let mut shared_vertices = 0usize;
        for entries in q_owners.values() {
            let distinct_clusters: BTreeSet<u32> = entries.iter().map(|(c, _)| *c).collect();
            if distinct_clusters.len() >= 2 {
                shared_vertices += 1;
                let first_pos = entries[0].1;
                for &(_, pos) in entries {
                    assert_eq!(
                        pos, first_pos,
                        "shared quantized border vertex must dequantize bit-identically"
                    );
                }
            }
        }
        if cut.len() > 1 {
            assert!(
                shared_vertices > 0,
                "multi-cluster cut must share quantized border vertices"
            );
        }
    }
}

#[test]
fn all_cluster_limit_presets_satisfy_vertex_and_triangle_caps() {
    let mesh = sphere_mesh(24, 32);
    let expected_leaf_tris = mesh.primitives[0].indices.len() / 3;

    for limits in [LIMITS_64_64, LIMITS_64_128, LIMITS_128_128] {
        let dag = build_cluster_dag(&mesh, limits);
        assert_eq!(dag.limits, limits);
        assert_ne!(dag.clusters.len(), 0);
        assert!(dag.root_page.is_root);
        assert_eq!(dag.root_page.sha256, dag.root_page.content_hash());
        for page in &dag.stream_pages {
            assert!(!page.is_root);
            assert_eq!(page.sha256, page.content_hash());
        }

        let mut leaf_tris = 0usize;
        for c in &dag.clusters {
            assert!(
                u32::from(c.vertex_count) <= limits.max_vertices,
                "cluster {} vertex_count {} > max_vertices {}",
                c.id,
                c.vertex_count,
                limits.max_vertices
            );
            assert!(
                u32::from(c.triangle_count) <= limits.max_triangles,
                "cluster {} triangle_count {} > max_triangles {}",
                c.id,
                c.triangle_count,
                limits.max_triangles
            );
            if c.is_leaf {
                leaf_tris += usize::from(c.triangle_count);
            }
        }
        assert_eq!(leaf_tris, expected_leaf_tris);
    }
}

#[test]
fn gcook_v3_round_trip_in_cook_and_load_with_assemblies_and_wind_bones() {
    assert_eq!(GCOOK_VERSION, 3);
    assert_eq!(FORMAT_VERSION, 3);

    let mesh = grid_mesh(16, 16, Some(0));
    let mut dag = build_cluster_dag(&mesh, LIMITS_64_64);
    dag.assemblies.push(AssemblyPartRef {
        part_mesh_index: 1,
        transform: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 1.2, -0.3, 1.0,
        ],
        bone_index: 3,
        density_tag: 2,
    });
    dag.wind_bones.push(CookedWindBone {
        bone_index: 3,
        parent_bone: 2,
        mass: 1.75,
        center_of_mass: [0.0, 1.5, 0.0],
        center_of_pressure: [0.1, 2.0, 0.0],
        wind_area: 0.85,
    });

    let cooked = Cooked {
        asset_id: [0x11; 32],
        settings: [0x22; 32],
        inputs: vec![Input {
            uri: String::new(),
            hash: [0x11; 32],
        }],
        meshes: vec![CookedMesh {
            lods: vec![MeshLod {
                error_m: 0.0,
                primitives: mesh.primitives.clone(),
            }],
            mesh: mesh.clone(),
            bake_key: 42,
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            node_name: Some("root".to_string()),
            transform: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
            skin: None,
        }],
        unsupported: vec!["note".to_string()],
        cluster_dags: vec![dag.clone()],
    };

    let bytes = encode(&cooked);
    let from_cook = decode(&bytes).unwrap();
    assert_eq!(from_cook, cooked);

    let from_load = decode_geometry(&bytes).unwrap();
    assert_eq!(from_load.asset_id, cooked.asset_id);
    assert_eq!(from_load.meshes, vec![mesh]);
    assert_eq!(from_load.instances, cooked.instances);
    assert_eq!(from_load.cluster_dags, vec![dag]);
}

#[test]
fn gcook_v2_backward_compatibility_decodes_in_genos_load() {
    let mut body = Vec::new();
    body.extend_from_slice(MAGIC);
    body.extend_from_slice(&2_u32.to_le_bytes()); // v2
    body.extend_from_slice(&[0xAB; 32]); // asset_id
    body.extend_from_slice(&[0xCD; 32]); // settings
    body.extend_from_slice(&0_u64.to_le_bytes()); // 0 inputs
    body.extend_from_slice(&1_u64.to_le_bytes()); // 1 mesh
    body.extend_from_slice(&99_u64.to_le_bytes()); // bake_key
    body.push(0); // opt_str: None
    body.extend_from_slice(&0_u64.to_le_bytes());
    body.extend_from_slice(&1_u64.to_le_bytes()); // 1 LOD
    body.extend_from_slice(&0.0_f32.to_bits().to_le_bytes()); // error_m = 0
    body.extend_from_slice(&1_u64.to_le_bytes()); // 1 primitive
    body.extend_from_slice(&u32::MAX.to_le_bytes()); // material = None
    // 3 positions
    body.extend_from_slice(&3_u64.to_le_bytes());
    for p in [[0.0_f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for c in p {
            body.extend_from_slice(&c.to_bits().to_le_bytes());
        }
    }
    body.extend_from_slice(&0_u64.to_le_bytes()); // normals
    body.extend_from_slice(&0_u64.to_le_bytes()); // texcoords
    body.extend_from_slice(&0_u64.to_le_bytes()); // texcoord_sets
    body.extend_from_slice(&0_u64.to_le_bytes()); // tangents
    body.extend_from_slice(&3_u64.to_le_bytes()); // indices
    for i in 0_u32..3 {
        body.extend_from_slice(&i.to_le_bytes());
    }
    body.extend_from_slice(&0_u64.to_le_bytes()); // 0 instances
    body.extend_from_slice(&0_u64.to_le_bytes()); // 0 notes

    let mut bytes = body.clone();
    bytes.extend_from_slice(&sha256(&body));

    let decoded = decode_geometry(&bytes).unwrap();
    assert_eq!(decoded.asset_id, [0xAB; 32]);
    assert_eq!(decoded.meshes.len(), 1);
    assert_eq!(decoded.meshes[0].primitives[0].indices, vec![0, 1, 2]);
    assert_eq!(decoded.cluster_dags.len(), 0);

    // Unsupported version 4 is rejected.
    let mut bad_body = body;
    bad_body[4..8].copy_from_slice(&4_u32.to_le_bytes());
    let mut bad_bytes = bad_body.clone();
    bad_bytes.extend_from_slice(&sha256(&bad_body));
    assert!(matches!(
        decode_geometry(&bad_bytes),
        Err(CookedError::Corrupt("gcook version"))
    ));
}

fn collect_and_verify_group_parents(
    dag: &ClusterDag,
    by_id: &BTreeMap<u32, &genos_load::ClusterHeader>,
) -> BTreeMap<u32, Vec<u32>> {
    let mut group_parents: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for g in &dag.groups {
        for &cid in &g.cluster_indices {
            let child = by_id[&cid];
            assert_eq!(
                child.parent_bounds.center.map(f32::to_bits),
                g.bounds.center.map(f32::to_bits),
                "child {cid} parent_bounds center must match group {} bit-identically",
                g.id
            );
            assert_eq!(
                child.parent_bounds.radius.to_bits(),
                g.bounds.radius.to_bits(),
                "child {cid} parent_bounds radius must match group {} bit-identically",
                g.id
            );
            assert_eq!(
                child.parent_error.to_bits(),
                g.parent_error.to_bits(),
                "child {cid} parent_error must match group {} bit-identically",
                g.id
            );
        }

        let parents: Vec<u32> = dag
            .clusters
            .iter()
            .filter(|p| {
                !p.is_leaf
                    && p.mip_level == g.mip_level.saturating_add(1)
                    && p.self_group_bounds.center.map(f32::to_bits)
                        == g.bounds.center.map(f32::to_bits)
                    && p.self_group_bounds.radius.to_bits() == g.bounds.radius.to_bits()
                    && p.self_error.to_bits() == g.parent_error.to_bits()
            })
            .map(|p| p.id)
            .collect();
        assert_ne!(
            parents.len(),
            0,
            "group {} must have at least one parent cluster with bit-identical self_group_bounds and self_error",
            g.id
        );
        for &pid in &parents {
            let p = by_id[&pid];
            for &cid in &g.cluster_indices {
                let c = by_id[&cid];
                assert_eq!(
                    p.self_group_bounds.center.map(f32::to_bits),
                    c.parent_bounds.center.map(f32::to_bits)
                );
                assert_eq!(
                    p.self_group_bounds.radius.to_bits(),
                    c.parent_bounds.radius.to_bits()
                );
                assert_eq!(p.self_error.to_bits(), c.parent_error.to_bits());
            }
        }
        group_parents.insert(g.id, parents);
    }
    group_parents
}

#[test]
fn crack_free_self_group_bounds_invariant_and_zero_holes_or_duplicates_across_50_distances() {
    let mesh = sphere_mesh(24, 32);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    assert_ne!(dag.groups.len(), 0);

    let by_id: BTreeMap<u32, _> = dag.clusters.iter().map(|c| (c.id, c)).collect();
    let group_parents = collect_and_verify_group_parents(&dag, &by_id);

    let proj_scale = 1080.0 / (2.0 * (std::f32::consts::FRAC_PI_3 * 0.5).tan());
    let group_by_id: BTreeMap<u32, _> = dag.groups.iter().map(|g| (g.id, g)).collect();
    let mut parent_to_child_group: BTreeMap<u32, u32> = BTreeMap::new();
    for (&gid, parents) in &group_parents {
        for &pid in parents {
            parent_to_child_group.insert(pid, gid);
        }
    }
    let root_ids: Vec<u32> = dag
        .clusters
        .iter()
        .filter(|c| !c.parent_error.is_finite())
        .map(|c| c.id)
        .collect();
    assert_ne!(root_ids.len(), 0);

    for step in 0_u16..50 {
        let t = f32::from(step) / 49.0;
        let dist = 2.2_f32 * (20_000.0_f32 / 2.2_f32).powf(t);
        let cut = dag.select_cut([0.0, 0.0, dist], 1.0, proj_scale, 1.0);
        assert_ne!(cut.len(), 0, "cut at dist {dist} must be non-empty");

        let cut_set: BTreeSet<u32> = cut.iter().copied().collect();
        assert_eq!(
            cut_set.len(),
            cut.len(),
            "cut at dist {dist} must not contain duplicate cluster IDs"
        );

        let mut visited_cut = BTreeSet::new();
        let mut verified = BTreeSet::new();
        for &rid in &root_ids {
            verify_dag_cut_cover(
                rid,
                dist,
                &cut_set,
                &by_id,
                &group_by_id,
                &parent_to_child_group,
                &mut visited_cut,
                &mut verified,
            );
        }
        assert_eq!(
            visited_cut, cut_set,
            "stray cluster in cut at dist {dist} not reachable from roots"
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_dag_cut_cover(
    cid: u32,
    dist: f32,
    cut_set: &BTreeSet<u32>,
    by_id: &BTreeMap<u32, &genos_load::ClusterHeader>,
    group_by_id: &BTreeMap<u32, &genos_load::ClusterGroup>,
    parent_to_child_group: &BTreeMap<u32, u32>,
    visited_cut: &mut BTreeSet<u32>,
    verified: &mut BTreeSet<u32>,
) {
    if !verified.insert(cid) {
        return;
    }
    if cut_set.contains(&cid) {
        visited_cut.insert(cid);
        if let Some(&child_gid) = parent_to_child_group.get(&cid) {
            let mut stack = vec![child_gid];
            let mut seen_groups = BTreeSet::new();
            while let Some(gid) = stack.pop() {
                if !seen_groups.insert(gid) {
                    continue;
                }
                for &child_id in &group_by_id[&gid].cluster_indices {
                    assert!(
                        !cut_set.contains(&child_id),
                        "duplicate/overlap at dist {dist}: both ancestor {cid} and descendant {child_id} are in cut"
                    );
                    if let Some(&next_gid) = parent_to_child_group.get(&child_id) {
                        stack.push(next_gid);
                    }
                }
            }
        }
        return;
    }
    let c = by_id[&cid];
    assert!(
        !c.is_leaf,
        "hole detected at dist {dist}: leaf cluster {cid} is neither selected nor covered by an ancestor"
    );
    let child_gid = parent_to_child_group[&cid];
    for &child_id in &group_by_id[&child_gid].cluster_indices {
        verify_dag_cut_cover(
            child_id,
            dist,
            cut_set,
            by_id,
            group_by_id,
            parent_to_child_group,
            visited_cut,
            verified,
        );
    }
}

#[test]
fn whole_group_page_packing_keeps_every_normal_group_on_one_page() {
    let mesh = sphere_mesh(24, 48);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    assert_ne!(dag.groups.len(), 0);

    let by_id: BTreeMap<u32, _> = dag.clusters.iter().map(|c| (c.id, c)).collect();
    for group in &dag.groups {
        assert_eq!(
            group.page_count, 1,
            "normal group {} should fit on a single page, got page_count {}",
            group.id, group.page_count
        );
        for &cid in &group.cluster_indices {
            let c = by_id[&cid];
            assert_eq!(
                c.page_id, group.page_id,
                "cluster {} in group {} was split onto page {} instead of group page {}",
                cid, group.id, c.page_id, group.page_id
            );
        }
    }
}

#[test]
fn compact_encoding_achieves_target_bytes_per_triangle_and_bit_exact_borders() {
    let mesh = sphere_mesh(24, 48);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);

    let mut total_encoded_bytes = dag.root_page.encoded_byte_size();
    let mut total_raw_bytes =
        dag.root_page.positions_q.len() * (12 + 12 + 8) + dag.root_page.indices.len() * 4;
    let mut total_tris = dag.root_page.indices.len() / 3;
    for page in &dag.stream_pages {
        total_encoded_bytes += page.encoded_byte_size();
        total_raw_bytes += page.positions_q.len() * (12 + 12 + 8) + page.indices.len() * 4;
        total_tris += page.indices.len() / 3;
    }
    assert!(total_tris > 0);
    let tris_f = f64::from(u32::try_from(total_tris).unwrap());
    let raw_b_per_tri = f64::from(u32::try_from(total_raw_bytes).unwrap()) / tris_f;
    let bytes_per_tri = f64::from(u32::try_from(total_encoded_bytes).unwrap()) / tris_f;
    println!(
        "24x48 sphere: raw={raw_b_per_tri:.2} B/tri ({total_raw_bytes} B), compact={bytes_per_tri:.2} B/tri ({total_encoded_bytes} B) across {total_tris} tris"
    );
    assert!(
        bytes_per_tri <= 18.0,
        "compact encoding should be <= 18.0 B/tri, got {bytes_per_tri:.2} B/tri ({total_encoded_bytes} B / {total_tris} tris)"
    );

    let cooked = Cooked {
        asset_id: [0x33; 32],
        settings: [0x44; 32],
        inputs: vec![],
        meshes: vec![CookedMesh {
            lods: vec![MeshLod {
                error_m: 0.0,
                primitives: mesh.primitives.clone(),
            }],
            mesh,
            bake_key: 7,
        }],
        instances: vec![],
        unsupported: vec![],
        cluster_dags: vec![dag.clone()],
    };
    let bytes = encode(&cooked);
    let decoded_cook = decode(&bytes).unwrap();
    let decoded_load = decode_geometry(&bytes).unwrap();
    assert_eq!(decoded_cook.cluster_dags[0], dag);
    assert_eq!(decoded_load.cluster_dags[0], dag);

    let rt_dag = &decoded_load.cluster_dags[0];
    assert_eq!(rt_dag.root_page.positions_q, dag.root_page.positions_q);
    for (a, b) in rt_dag.stream_pages.iter().zip(&dag.stream_pages) {
        assert_eq!(a.positions_q, b.positions_q);
    }
}

#[test]
fn bvh_nodes_enclose_every_group_bounding_sphere() {
    let mesh = sphere_mesh(24, 32);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    assert_ne!(dag.groups.len(), 0);
    assert_ne!(dag.bvh_nodes.len(), 0);

    let root = dag.bvh_nodes[0];
    for g in &dag.groups {
        let dx = g.bounds.center[0] - root.bounds.center[0];
        let dy = g.bounds.center[1] - root.bounds.center[1];
        let dz = g.bounds.center[2] - root.bounds.center[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        assert!(
            dist + g.bounds.radius <= root.bounds.radius + 1.0e-3,
            "BVH root sphere (r={}) does not enclose group {} (dist={}, r={})",
            root.bounds.radius,
            g.id,
            dist,
            g.bounds.radius
        );
        assert!(
            root.max_parent_error >= g.parent_error,
            "BVH root max_parent_error {} < group {} parent_error {}",
            root.max_parent_error,
            g.id,
            g.parent_error
        );
    }
}

#[test]
fn fast_n_log_n_cook_on_ten_thousand_triangle_grid_is_fast_and_deterministic() {
    let mesh = grid_mesh(71, 71, Some(0));
    let expected_tris = mesh.primitives[0].indices.len() / 3;
    assert!(expected_tris >= 10_000);

    let t0 = Instant::now();
    let dag_a = build_cluster_dag(&mesh, LIMITS_64_64);
    let elapsed = t0.elapsed();
    let dag_b = build_cluster_dag(&mesh, LIMITS_64_64);

    println!(
        "10k-tri grid ({expected_tris} tris): cooked in {:.3}s ({} clusters, {} groups, {} bvh_nodes, {} stream_pages)",
        elapsed.as_secs_f64(),
        dag_a.clusters.len(),
        dag_a.groups.len(),
        dag_a.bvh_nodes.len(),
        dag_a.stream_pages.len(),
    );
    assert_eq!(dag_a, dag_b);
    assert_ne!(dag_a.bvh_nodes.len(), 0);
    assert!(
        elapsed.as_secs_f64() < 15.0,
        "10k-tri cook took too long: {:.3}s",
        elapsed.as_secs_f64()
    );
}
