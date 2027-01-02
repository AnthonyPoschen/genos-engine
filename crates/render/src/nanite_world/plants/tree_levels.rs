use super::*;
use crate::{
    foliage::{Plant, PlantLods},
    pack::CopyRanges,
};
use genos_foliage::procedural::PlantGeometry;
use genos_math::Vec3;

fn fork(side: f32) -> PlantGeometry {
    let mut vertices = Vec::new();
    for y in 0..24_u16 {
        for x in 0..48_u16 {
            let point = |i, j| {
                [
                    side * (0.1 + f32::from(x + i) / 96.),
                    f32::from(y + j) / 24.,
                    0.,
                ]
            };
            let [a, b, c, d] = [point(0, 0), point(1, 0), point(1, 1), point(0, 1)];
            vertices.extend([a, b, c, a, c, d]);
        }
    }
    PlantGeometry {
        normals: vec![[0., 0., 1.]; vertices.len()],
        colors: vec![[0.5, 0.2, 0.]; vertices.len()],
        vertices,
    }
}

#[test]
fn streaming_both_levels_retains_the_correct_fork_and_scope_detail() {
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let levels = std::array::from_fn(|_| {
        [
            PlantGeometry {
                vertices: vec![[0., 0., 0.], [0., 0., 0.1], [0., 1., 0.]],
                colors: vec![[0.3, 0.1, 0.]; 3],
                normals: vec![[1., 0., 0.]; 3],
            },
            fork(-1.),
            fork(1.),
        ]
    });
    let length = u32::try_from(levels[0][1].vertices.len()).unwrap();
    let roots = [(-1., 100.), (-1., 300.), (1., 100.), (1., 300.)].map(|(x, z)| Plant {
        root: Vec3::new(x, 0., z),
        height: 10.,
        yaw: 0.,
    });
    let lods = PlantLods::add_branched(
        &mut world,
        levels,
        &roots,
        &[false, false, true, true],
        [0., 1., 2., 3.],
    )
    .unwrap();
    let index = lods.objects()[0];
    let DrawKind::Mesh {
        surface: Some(slot),
        ..
    } = world.objects[index].kind
    else {
        panic!("missing planted mesh");
    };
    let placements = world.plants[&slot]
        .iter()
        .map(|p| p.record)
        .collect::<Vec<_>>();
    let mut compiler = NaniteWorldCompiler::default();
    let draw = |world: &World, compiler: &mut NaniteWorldCompiler, focal_px| {
        compiler.begin_frame();
        compiler.push_plant_batch(
            world,
            &NanitePlantInput {
                forward: [0., 0., 1.],
                focal_px,
                key: 1,
                object_id: 1,
                color: [1.; 3],
                emission: [0.; 3],
                roughness: 0.9,
                metallic: 0.,
                material_flags: 0,
                obj_index: Some(index),
                placements: &placements,
                branches: CopyRanges {
                    head: length,
                    tail: length,
                    alternate: 2,
                    ..Default::default()
                },
                eye: [0.; 3],
            },
        );
        compiler.finish_frame(world, [0.; 3], 0., 0., [0., 0., 1.], None)
    };
    let mut clusters = Vec::new();
    let mut vertices = Vec::new();
    let timeout = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut full = None;
    loop {
        let frame = draw(&world, &mut compiler, 1000.);
        if let Some(delta) = frame.pool_delta {
            clusters.extend(delta.clusters);
            vertices.extend(delta.vertices);
        }
        assert_eq!(frame.instances.len(), 4);
        let mut seen = [false; 4];
        for i in 0..frame.candidates.len() {
            let [instance, cluster] = frame.candidates.decoded(i);
            let id = usize::try_from(instance).unwrap();
            let root = frame.instances[id].col3[0];
            let c = clusters[usize::try_from(cluster).unwrap()];
            let start = usize::try_from(c.vertex_offset).unwrap();
            for v in &vertices[start..start + usize::try_from(c.vertex_count()).unwrap()] {
                assert!(v.pos_u[0] * root >= 0., "a level used the opposite fork");
                seen[id] |= v.pos_u[0] != 0.;
            }
        }
        assert!(seen.into_iter().all(|v| v));
        let baseline = *full.get_or_insert(frame.candidates.len());
        if frame.plant_work.trees == [0, 2, 2] {
            assert!(frame.candidates.len() < baseline);
            break;
        }
        assert!(
            std::time::Instant::now() < timeout,
            "tree preparation stalled"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let budget = compiler.runtime_budget_bytes;
    compiler.runtime_budget_bytes = compiler.pool_live_bytes() + 128 * 1024;
    let limited = draw(&world, &mut compiler, 40.);
    assert_eq!(limited.instances.len(), roots.len());
    assert_eq!(limited.plant_work.trees, [0, 0, 4]);
    assert!(limited.voxel_bricks.is_empty());
    assert!(compiler.view_jobs.is_empty());
    compiler.runtime_budget_bytes = budget;

    let zoom = draw(&world, &mut compiler, 8000.);
    assert_eq!(zoom.plant_work.trees, [4, 0, 0]);
    assert_eq!(zoom.candidates.len(), full.unwrap());

    world.set_lod_scale(index, 0.125).unwrap();
    let reduced = draw(&world, &mut compiler, 8000.);
    assert_eq!(reduced.plant_work.trees, [0, 2, 2]);
    assert!(reduced.candidates.len() < zoom.candidates.len());
    world.set_lod_scale(index, 8.).unwrap();
    let detailed = draw(&world, &mut compiler, 1000.);
    assert_eq!(detailed.plant_work.trees, [4, 0, 0]);
    assert_eq!(detailed.candidates.len(), zoom.candidates.len());
}

#[test]
fn plant_wind_fades_with_projected_size_and_returns_on_zoom() {
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    world.set_plant_wind(0., 1.);
    let depth = 100.;
    let index = world
        .add_plants(
            vec![[-0.25, 0., 0.], [0.25, 0., 0.], [0., 1., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[0., 1., 0.]; 3],
            &[Plant {
                root: Vec3::new(0., 0., depth),
                height: 1.,
                yaw: 0.,
            }],
        )
        .unwrap();
    let DrawKind::Mesh {
        surface: Some(slot),
        ..
    } = world.objects[index].kind
    else {
        panic!("missing planted mesh");
    };
    let placement = world.plants[&slot].iter().next().unwrap().record;
    let mut compiler = NaniteWorldCompiler::default();
    let mut draw = |world: &World, span_px: f32, zoom: f32| {
        compiler.begin_frame();
        compiler.push_plant_batch(
            world,
            &NanitePlantInput {
                forward: [0., 0., 1.],
                focal_px: span_px * depth * zoom,
                key: 1,
                object_id: 1,
                color: [1.; 3],
                emission: [0.; 3],
                roughness: 0.9,
                metallic: 0.,
                material_flags: 0,
                obj_index: Some(index),
                placements: &[placement],
                branches: CopyRanges::default(),
                eye: [0.; 3],
            },
        );
        let frame = compiler.finish_frame(world, [0.; 3], 0., 0., [0., 0., 1.], None);
        let instance = frame.instances[0];
        let base = usize::try_from(instance.skin_base()).unwrap();
        let count = instance.skin_count();
        assert_eq!(frame.bone_matrices[base], crate::identity_pose());
        let tip = frame.bone_matrices[base + usize::try_from(count - 1).unwrap()];
        (
            count,
            genos_math::Mat4::from_cols(tip).transform_point(Vec3::Y) - Vec3::Y,
        )
    };

    let full = draw(&world, 40., 1.);
    assert_eq!(full.0, 4);
    let high = draw(&world, 32., 1.);
    let low = draw(&world, 20., 1.);
    assert_eq!((high.0, low.0), (4, 4));
    assert!(low.1.length() < high.1.length() && high.1.length() < full.1.length());
    for sway in [low.1, high.1] {
        assert!(sway.normalize().dot(full.1.normalize()) > 0.99);
    }
    assert_eq!(draw(&world, 8., 1.), (1, Vec3::ZERO));
    assert_eq!(draw(&world, 8., 6.), full);
    world.set_lod_scale(index, 0.125).unwrap();
    assert_eq!(draw(&world, 20., 1.), low);
    world.set_lod_scale(index, 8.).unwrap();
    assert_eq!(draw(&world, 8., 1.), (1, Vec3::ZERO));
}

#[test]
fn shrubs_share_the_directional_bake_and_recover_geometry_on_zoom() {
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let roots = [0., std::f32::consts::FRAC_PI_2].map(|yaw| Plant {
        root: Vec3::new(0., 0., 100.),
        height: 1.,
        yaw,
    });
    let plant = fork(1.);
    let index = world
        .add_plants(plant.vertices, plant.normals, plant.colors, &roots)
        .unwrap();
    let DrawKind::Mesh {
        surface: Some(slot),
        ..
    } = world.objects[index].kind
    else {
        panic!("missing planted mesh");
    };
    let batch = world.plants.get_mut(&slot).unwrap();
    batch.kind = BatchKind::Shrub;
    let placements = batch.iter().map(|r| r.record).collect::<Vec<_>>();
    let mut compiler = NaniteWorldCompiler::default();
    let draw = |compiler: &mut NaniteWorldCompiler, focal_px| {
        compiler.begin_frame();
        compiler.push_plant_batch(
            &world,
            &NanitePlantInput {
                forward: [0., 0., 1.],
                focal_px,
                key: 1,
                object_id: 1,
                color: [1.; 3],
                emission: [0.; 3],
                roughness: 0.9,
                metallic: 0.,
                material_flags: 0,
                obj_index: Some(index),
                placements: &placements,
                branches: CopyRanges::default(),
                eye: [0.; 3],
            },
        );
        compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., 1.], None)
    };
    let initial = draw(&mut compiler, 600.);
    assert_eq!(initial.instances.len(), 2);
    assert!(initial.voxel_bricks.is_empty());
    assert!(initial.candidates.len() > 0);
    assert_eq!(compiler.view_jobs.len(), 1);
    let frame = await_views(roots.len(), || draw(&mut compiler, 600.));
    assert_eq!(frame.instances.len(), 2);
    let [a, b] = [frame.instances[0], frame.instances[1]];
    assert_eq!(a.meta[3] >> 8, 16);
    assert_eq!((a.meta[3] & 255).abs_diff(b.meta[3] & 255), 4);
    assert_eq!(a.meta[2].abs_diff(b.meta[2]), 4 * 672);
    assert_eq!(frame.candidates.len(), 0);
    let zoom = draw(&mut compiler, 10000.);
    assert!(zoom.candidates.len() > 0);
    assert!(zoom.voxel_bricks.is_empty());
    compiler.begin_frame();
    assert!(compiler.evict_lru_to_target(0) > 0);
    assert_eq!(compiler.pool_live_bytes(), 0);
    compiler.runtime_budget_bytes = 1;
    let limited = draw(&mut compiler, 600.);
    assert_eq!(limited.instances.len(), roots.len());
    assert_eq!(limited.candidates.len(), initial.candidates.len());
    assert!(limited.voxel_bricks.is_empty());
    assert!(compiler.view_jobs.is_empty());
}

#[test]
fn rigid_plant_bakes_distinguish_replaced_normals() {
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let src = fork(1.);
    let count = src.vertices.len();
    let index = world
        .add_plants(
            src.vertices,
            src.normals,
            src.colors,
            &[Plant {
                root: Vec3::ZERO,
                height: 1.,
                yaw: 0.,
            }],
        )
        .unwrap();
    let mut memory = crate::FrameMemory::default();
    let mut key = |world: &World| {
        let Some(crate::pack::PackedDraw::Shape { key, .. }) = crate::pack::pack_draw(
            world,
            index,
            &world.objects[index],
            [0.; 3],
            None,
            [1.; 3],
            &mut memory,
        ) else {
            panic!("expected a shape")
        };
        key
    };
    let before = key(&world);
    let DrawKind::Mesh { normals, .. } = &mut world.objects[index].kind else {
        panic!("expected a mesh")
    };
    *normals = vec![[0., 1., 0.]; count].into();
    assert_ne!(key(&world), before);
}
