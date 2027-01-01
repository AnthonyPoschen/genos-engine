use super::*;
use crate::terrain::{TerrainPatch, TerrainSample, TerrainVertex};
use crate::world::{identity_pose, Surface};
use genos_scene::{Floor, Scene, Vec3};
#[test]
fn instances_sharing_a_mesh_keep_independent_pose_bounds() {
    let bounds = SkinnedClusterBounds::from_cluster_vertices(
        &[[-1., 0., 0.], [1., 0., 0.]],
        &[[0; 4]; 2],
        &[[1., 0., 0., 0.]; 2],
    );
    let mut meta = CachedSkinnedMeta {
        pose: None,
        slice: PoolSlice::default(),
        bind_spheres: vec![[0., 0., 0., 1.]],
        skin_bounds: vec![bounds],
    };
    let mut bone = BoneDualQuat::IDENTITY;
    bone.dual[0] = 2.;
    let first = pose_spheres(&mut meta, Some(&[bone]), None);
    assert_eq!(first, pose_spheres(&mut meta, Some(&[bone]), None));
    bone.dual[0] = -2.;
    let second = pose_spheres(&mut meta, Some(&[bone]), None);
    assert!(first[0][0] > 0. && second[0][0] < 0.);
    assert!(pose_spheres(&mut meta, Some(&[BoneDualQuat::IDENTITY]), None).is_empty());
    assert!(first[0][0] > 0.);
}


#[test]
fn warmup_follows_turns_and_travel_but_scans_behind_spawn() {
    let eye = [0.0; 3];
    let look = [0.0, 0.0, 1.0];
    let rear = [0.0, 0.0, -8.0];
    let front = [0.0, 0.0, 10.0];
    let spawn = Prediction::new(eye, look, None, 0.05, 100.0);
    assert!(spawn.score(rear, 1) < spawn.score(front, 1));
    let right = [10.0, 0.0, 0.0];
    let turn = Prediction::new(eye, look, Some((eye, [-0.6, 0.0, 0.8])), 0.05, 100.0);
    assert!(turn.score(right, 1) < turn.score(front, 1));
    assert!(turn.score(rear, 4) < turn.score(front, 4));
    let drive = Prediction::new(eye, look, Some(([-1.0, 0.0, 0.0], look)), 0.05, 100.0);
    assert!(drive.score(right, 1) < drive.score(front, 1));
    let teleport = Prediction::new(eye, look, Some(([-500.0, 0.0, 0.0], look)), 0.05, 100.0);
    assert!(teleport.score(rear, 1) < teleport.score(front, 1));
}

#[test]
fn geometry_admission_accounts_for_lighting_and_pending_mip_uploads() {
    let mut vram = genos_load::VramBudget {
        heap_budget: 6144 << 20,
        headroom: 512 << 20,
        heap_usage: 5120 << 20,
        non_texture: 4096 << 20,
        extension: true,
    };
    assert_eq!(geometry_growth(vram, 512 << 20), 0);
    assert!(geometry_growth(vram, 64 << 20) > 0);
    vram.non_texture = 5632 << 20;
    assert_eq!(geometry_growth(vram, 0), 0);
}

fn terrain_world() -> (World, usize, u64) {
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 4.0,
        color: [0.5; 3],
    }));
    let fine = TerrainSample {
        height: -2.5,
        normal: [0.0, 1.0, 0.0],
        color: [0.0, 1.0, 0.0],
    };
    let coarse = TerrainSample {
        height: -0.8,
        normal: [0.8, 0.6, 0.0],
        color: [1.0, 1.0, 1.0],
    };
    let corners = [[-2.0, -7.0], [-2.0, -3.0], [2.0, -7.0], [2.0, -3.0]];
    let verts = [0, 1, 2, 2, 1, 3].map(|i| TerrainVertex::new(corners[i], fine, coarse));
    let patch = TerrainPatch::new(verts.to_vec());
    let key = patch.key;
    let surface = world.surfaces.len();
    world.surfaces.push(Surface {
        material_flags: MAT_TERRAIN,
        ..Surface::default()
    });
    let obj_idx = world.objects.len();
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.0, -1.65, -5.0],
            half: [2.0, 1.0, 2.0],
        },
        kind: DrawKind::Terrain {
            patch,
            surface,
            blend: 0.0,
        },
    });
    (world, obj_idx, key)
}

#[test]
fn terrain_morph_reuses_single_pool_entry_across_blends() {
    let (mut world, obj_idx, key) = terrain_world();
    let mut compiler = NaniteWorldCompiler::default();
    let source = ShapeSource::MeshRef {
        object_index: obj_idx,
        shade: 1.0,
    };
    let mut initial_verts = 0_u32;
    let mut recycle = None;
    for step in 0..100_u32 {
        let blend = f32::from(u16::try_from(step).unwrap_or(0)) / 99.0;
        if let DrawKind::Terrain { blend: b, .. } = &mut world.objects[obj_idx].kind {
            *b = blend;
        }
        compiler.begin_frame();
        compiler.push_rigid_shape(
            &world,
            &NaniteRigidInput {
                key,
                model: identity_pose(),
                object_id: 1,
                color: [1.0; 3],
                emission: [0.0; 3],
                color_rect: [0.0; 4],
                normal_rect: [0.0, 0.0, 0.0, -blend],
                cutoff: 0.0,
                roughness: 1.0,
                metallic: 0.0,
                material_flags: MAT_TERRAIN,
                two_sided: false,
                tracked: false,
                grass_cover: 0,
                obj_index: Some(obj_idx),
                source: &source,
            },
        );
        let frame = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], recycle);
        if step == 0 {
            let delta = frame.pool_delta.as_ref().expect("first frame appends terrain");
            initial_verts = compiler.vertex_alloc.high_water();
            assert!(initial_verts > 0);
            // Bounds must cover both fine (-2.5) and coarse (-0.8) heights.
            let sphere = delta.clusters[0].bounds_center_radius;
            assert!(sphere[1] - sphere[3] <= -2.5 + 1.0e-3);
            assert!(sphere[1] + sphere[3] >= -0.8 - 1.0e-3);
        } else {
            assert!(
                frame.pool_delta.is_none(),
                "blend step {step} must not duplicate terrain geometry"
            );
        }
        assert!((frame.materials[0].normal_atlas_rect[3] + blend).abs() < 1.0e-6);
        recycle = Some(frame);
    }
    assert_eq!(compiler.pool_map.len(), 1);
    assert_eq!(compiler.vertex_alloc.high_water(), initial_verts);
}

#[test]
fn free_list_lru_eviction_reuses_slots_without_bumping_epoch() {
    let (world, _, _) = terrain_world();
    let mut compiler = NaniteWorldCompiler::default();
    let box_a = ShapeSource::Box {
        half: [1.0, 1.0, 1.0],
        top: true,
        bottom: true,
    };
    let box_b = ShapeSource::Box {
        half: [2.0, 1.5, 2.0],
        top: true,
        bottom: true,
    };
    let push = |c: &mut NaniteWorldCompiler, key: u64, src: &ShapeSource| {
        c.push_rigid_shape(
            &world,
            &NaniteRigidInput {
                key,
                model: identity_pose(),
                object_id: 1,
                color: [1.0; 3],
                emission: [0.0; 3],
                color_rect: [0.0; 4],
                normal_rect: [0.0; 4],
                cutoff: 0.0,
                roughness: 1.0,
                metallic: 0.0,
                material_flags: 0,
                two_sided: false,
                tracked: false,
                grass_cover: 0,
                obj_index: None,
                source: src,
            },
        );
    };

    compiler.begin_frame();
    push(&mut compiler, 101, &box_a);
    push(&mut compiler, 202, &box_b);
    let _ = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
    let epoch_before = compiler.pool_epoch;
    let single_box_bytes = compiler.pool_live_bytes() / 2;
    assert_eq!(compiler.pool_map.len(), 2);

    // Advance one frame touching only box 202, then enforce a strict budget that evicts box 101.
    compiler.begin_frame();
    push(&mut compiler, 202, &box_b);
    let _ = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);

    let freed = compiler.evict_lru_to_target(single_box_bytes);
    assert!(freed >= single_box_bytes);
    assert_eq!(compiler.pool_epoch, epoch_before, "LRU eviction must not bump pool_epoch");
    assert_eq!(compiler.pool_map.len(), 1);
    assert!(compiler.pool_map.contains_key(&PoolKey::Shape(202)));

    // Advance past POOL_COOLDOWN_FRAMES so slot 0 cools and becomes reusable!
    for _ in 0..crate::nanite_pool::POOL_COOLDOWN_FRAMES {
        compiler.begin_frame();
        push(&mut compiler, 202, &box_b);
        let _ = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
    }
    assert!(compiler.cluster_alloc.free_elems() > 0);
    let hw_before = compiler.vertex_alloc.high_water();

    compiler.begin_frame();
    push(&mut compiler, 202, &box_b);
    push(&mut compiler, 303, &box_a);
    let frame = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
    let delta = frame.pool_delta.as_ref().expect("reused slot delta");
    assert_eq!(delta.cluster_writes[0].dst_offset, 0, "must reuse cooled slot 0");
    assert_eq!(delta.vertex_writes[0].dst_offset, 0, "must reuse cooled vertex slot 0");
    assert_eq!(compiler.vertex_alloc.high_water(), hw_before, "reusing free hole must not grow high_water");
    assert_eq!(compiler.pool_epoch, epoch_before);
}

#[test]
fn reclaim_unconsumed_frame_preserves_pending_pool_delta() {
    let (world, _, _) = terrain_world();
    let mut compiler = NaniteWorldCompiler::default();
    let box_a = ShapeSource::Box {
        half: [1.0, 1.0, 1.0],
        top: true,
        bottom: true,
    };
    let box_b = ShapeSource::Box {
        half: [2.0, 1.5, 2.0],
        top: true,
        bottom: true,
    };
    let push = |c: &mut NaniteWorldCompiler, key: u64, src: &ShapeSource| {
        c.push_rigid_shape(
            &world,
            &NaniteRigidInput {
                key,
                model: identity_pose(),
                object_id: 1,
                color: [1.0; 3],
                emission: [0.0; 3],
                color_rect: [0.0; 4],
                normal_rect: [0.0; 4],
                cutoff: 0.0,
                roughness: 1.0,
                metallic: 0.0,
                material_flags: 0,
                two_sided: false,
                tracked: false,
                grass_cover: 0,
                obj_index: None,
                source: src,
            },
        );
    };

    compiler.begin_frame();
    push(&mut compiler, 101, &box_a);
    let skipped = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
    let verts_a = skipped.pool_delta.as_ref().expect("delta A").vertices.len();

    let recycled = compiler.reclaim_unconsumed_frame(skipped);
    compiler.begin_frame();
    push(&mut compiler, 101, &box_a);
    push(&mut compiler, 202, &box_b);
    let frame2 =
        compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], Some(recycled));
    let delta2 = frame2.pool_delta.as_ref().expect("merged delta A+B");
    assert_eq!(delta2.cluster_writes[0].dst_offset, 0);
    assert_eq!(delta2.vertex_writes[0].dst_offset, 0);
    assert_eq!(delta2.index_writes[0].dst_offset, 0);
    assert!(delta2.vertices.len() > verts_a);
    assert_eq!(
        u32::try_from(delta2.vertices.len()).unwrap_or(0),
        compiler.vertex_alloc.high_water()
    );
}

#[test]
fn wind_bound_contains_the_moving_cluster_centres() {
    use crate::foliage::plants::PlantWind;
    let wind = PlantWind {
        strength: 1.,
        direction: [0.6, 0.8],
        wave: (0., 1.),
        ripple: (1., 0.),
    };
    let bones = build_wind_bone_palettes(wind);
    for chain in bones.chunks_exact(WIND_BONES_PER_CHAIN) {
        let [motion, shift] = wind_bounds(chain).map(f32::from_bits);
        for p in [[0., 0., 0.], [0.25, 0.8, -0.5], [-0.7, 1.2, 0.1]] {
            let bound = motion * Vec3::new(p[0], p[1] - 0.5, p[2]).length() + shift;
            for m in chain {
                let delta: [f32; 3] = std::array::from_fn(|i| {
                    m[i] * p[0] + m[i + 4] * p[1] + m[i + 8] * p[2] + m[i + 12] - p[i]
                });
                assert!(Vec3::new(delta[0], delta[1], delta[2]).length() <= bound + 1e-6);
            }
        }
    }
}

#[test]
fn changing_effect_mesh_recycles_geometry_after_flights_retire() {
    let (mut world, index, _) = terrain_world();
    let mut compiler = NaniteWorldCompiler::default();
    let source = ShapeSource::MeshRef { object_index: index, shade: 1.0 };
    let mut recycle = None;
    let mut slots = Vec::new();
    for step in 0..102_u16 {
        let transient = step < 100;
        let id = step.min(100);
        let x = f32::from(id) / 100.;
        world.objects[index].kind = DrawKind::Mesh {
            vertices: vec![[x, 0., -5.], [x + 1., 0., -5.], [x, 1., -5.]].into(),
            colors: vec![[1.; 3]; 3].into(),
            normals: Default::default(),
            texcoords: Default::default(),
            color: [1.; 3],
            pose: identity_pose(),
            emission: [0.; 3],
            surface: None,
        };
        if transient {
            world.mark_transient_mesh(index);
        }
        compiler.begin_frame();
        compiler.push_rigid_shape(&world, &NaniteRigidInput {
            key: u64::from(id),
            model: identity_pose(),
            object_id: 1,
            color: [1.; 3],
            emission: [0.; 3],
            color_rect: [0.; 4],
            normal_rect: [0.; 4],
            cutoff: 0.,
            roughness: 1.,
            metallic: 0.,
            material_flags: 0,
            two_sided: true,
            tracked: false,
            grass_cover: 0,
            obj_index: Some(index),
            source: &source,
        });
        let slice = compiler.frame_shapes[0].slice;
        assert_eq!(slice.cluster_count, 1);
        let frame = compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., -1.], recycle);
        if step <= 100 {
            let delta = frame.pool_delta.as_ref().expect("fresh geometry");
            assert_eq!(delta.clusters.len(), 1);
            assert!(!slots.iter().rev().take(2).any(|&prior| prior == slice.cluster_base));
            slots.push(slice.cluster_base);
        } else {
            // A persistent replacement in the same object slot remains cached.
            assert!(frame.pool_delta.is_none());
        }
        recycle = Some(frame);
    }
    assert_eq!(compiler.pool_map.len(), 1);
    assert!(compiler.cluster_alloc.high_water() <= 3);
    assert!(compiler.vertex_alloc.high_water() <= 9);
    assert!(compiler.index_alloc.high_water() <= 9);
}
