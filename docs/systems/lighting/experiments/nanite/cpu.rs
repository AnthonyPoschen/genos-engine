#[test]
fn measure_scan() {
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: genos_math::Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let index = world.objects.len();
    world.objects.push(crate::Object {
        hidden: false,
        affects_light: false,
        bounds: crate::Bounds {
            center: [0.; 3],
            half: [1.; 3],
        },
        kind: DrawKind::Mesh {
            vertices: vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]],
            normals: vec![],
            texcoords: vec![],
            color: [1.; 3],
            colors: vec![],
            pose: crate::identity_pose(),
            emission: [0.; 3],
            surface: None,
        },
    });
    world.register_landscape(index);
    // Keep a static forest in both layers while one caster moves and hides.
    for n in 0..149407 {
        let i = world.objects.len();
        let mut o = world.objects[index].clone();
        o.bounds.center = [100., 100., 100.];
        world.objects.push(o);
        world.register_landscape(i);
        world.landscape[n + 1].detail = n % 2 == 0;
    }
    let scene = Landscape {
        world: &world,
        parts: &world.landscape,
    };
    let mut trees = InstanceTrees::default();
    let (_, geometry) = trees.keys(scene, 1);
    trees.update(scene, geometry, true, |_, _| {});
    let mut memory = crate::FrameMemory::default();
    for i in 0..110 {
        for obj in &mut world.objects[index..index + 126] {
            obj.hidden = i % 2 == 0;
        }
        let scene = Landscape {
            world: &world,
            parts: &world.landscape,
        };
        let mut expected = None;
        for fused in [i % 2 == 0, i % 2 != 0] {
            memory.begin_frame();
            let start = std::time::Instant::now();
            let mut scan = if fused { trees.scan(scene) } else { None };
            let pack = crate::pack::pack_frame_with_lens(
                &world,
                &crate::identity_pose(),
                [0.; 3],
                &mut memory,
                None,
                None,
                scan.as_mut(),
                Default::default(),
            );
            std::hint::black_box(&pack);
            let key = match scan.and_then(Scan::finish) {
                Some(s) => s.keys(&trees, 1),
                None => trees.keys(scene, 1),
            };
            let us = start.elapsed().as_micros();
            if i >= 10 {
                eprintln!("BENCH {fused} {us}");
            }
            if let Some(prev) = expected {
                assert_eq!(key, prev);
            }
            expected = Some(key);
            memory.finish_frame();
        }
        trees.update(scene, geometry, false, |_, _| {});
    }
}
