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
                magnification: focal_px / 1000.,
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
