use super::{settled, Camera, DebugView, PresentedFrame, Renderer, ViewMode, World};
use genos_window::Lifecycle;

pub(super) fn doors(world: &mut World, open: bool) {
    for object in &mut world.objects {
        let bounds = object.bounds;
        if (bounds.center[2] - 20.).abs() < 0.5 && bounds.half[2] < 0.1 {
            object.hidden = open;
        }
    }
}

pub(super) fn rear(
    owner: &mut Lifecycle<Renderer>,
    world: &World,
    x: f32,
    distance: f32,
) -> [u32; 3] {
    let mut camera = Camera::opening();
    camera.set_pose(genos_scene::Vec3::new(x, 3., distance), 0., 0.);
    let frame = settled(
        &mut owner.window,
        &mut owner.device,
        world,
        &camera,
        DebugView {
            mode: ViewMode::Bounce,
            ..DebugView::default()
        },
    );
    center(&frame)
}

fn center(frame: &PresentedFrame) -> [u32; 3] {
    let mut rgb = [0_u32; 3];
    for y in 87..93 {
        for x in 157..163 {
            for (channel, sum) in rgb.iter_mut().enumerate() {
                *sum += u32::from(frame.pixels[(320 * y + x) * 4 + 2 - channel]);
            }
        }
    }
    rgb.map(|sum| sum / 36)
}

pub(super) fn approach(owner: &mut Lifecycle<Renderer>, world: &World, x: f32) -> u32 {
    let far = rear(owner, world, x, 100.);
    let mut camera = Camera::opening();
    let mut peak = 0;
    for distance in (6_u16..100).rev() {
        camera.set_pose(genos_scene::Vec3::new(x, 3., f32::from(distance)), 0., 0.);
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        for (a, b) in center(&frame).into_iter().zip(far) {
            peak = peak.max(a.abs_diff(b));
        }
    }
    let near = rear(owner, world, x, 6.);
    eprintln!("largest change while moving: {peak}");
    assert!(
        peak <= 8,
        "rear wall flashed by {peak} levels (guard landscape_distant)"
    );
    eprintln!("hangar at x={x}, rear wall RGB at 100 m {far:?}, at 6 m {near:?}");
    assert!(
        far.into_iter().zip(near).all(|(a, b)| a.abs_diff(b) <= 8),
        "rear wall at x={x} changed on approach (guard landscape_distant)"
    );
    far[0]
}

pub(super) fn pressure(owner: &mut Lifecycle<Renderer>, world: &mut World) {
    world.scene.lighting.cone.landscape_cache_mib = 6;
    for x in [0., 800., 0.] {
        let wall = rear(owner, world, x, 100.);
        let report = owner.device.cone_field_report();
        eprintln!("limited budget at {x}: {wall:?} {report}");
        assert!(
            report.contains("1 cached regions")
                && report.contains("of 6291456 landscape cache bytes")
                && (1..=10).contains(&wall[0]),
            "wrong region survived eviction (guard landscape_distant)"
        );
    }
    world.scene.lighting.cone.landscape_cache_mib = 0;
    let near = rear(owner, world, 0., 6.);
    let report = owner.device.cone_field_report();
    assert!(
        report.contains("0 cached regions") && (1..=10).contains(&near[0]),
        "zero budget must keep near lighting (guard landscape_distant)"
    );
}

#[test]
fn hard_day_night_switches_survive_a_field_handoff() {
    let (_gpu, mut owner) = super::open();
    let mut world = super::ground_bounce_scene(0., 5., super::BounceScene::LongHangar(&[0.]));
    doors(&mut world, true);
    let daylight = rear(&mut owner, &world, 0., 100.)[0];
    assert!(daylight > 15);
    let mut camera = Camera::opening();
    for (distance, night) in [(6., true), (10., false)] {
        camera.set_pose(genos_scene::Vec3::new(0., 3., distance), 0., 0.);
        // Interrupt a replacement after tracing, before the swap.
        assert!((0..3000).any(|_| {
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            owner.device.cone_field_report().contains("replacement paths per sample: 128")
        }), "the walk must reach the replacement solve");
        // Let a batch write the old direct contribution before the switch.
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        assert!(!owner.device.cone_field_fine());
        world.scene.light_mut(0).color = if night { [0.; 3] } else { [5.; 3] };
        world.scene.sky = (!night).then_some(genos_scene::Sky { color: [0.5; 3] });
        let mut settled_frames = 0;
        let mut peak = 0;
        for step in 0..3000 {
            let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            let wall = center(&frame);
            let error = if night { wall[0].max(wall[1]).max(wall[2]) } else { wall[0].abs_diff(daylight) };
            peak = peak.max(error);
            assert!(error <= if night { 2 } else { 8 }, "night={night}, frame {step}, wall {wall:?}, day {daylight}");
            if owner.device.cone_field_fine() {
                settled_frames += 1;
                if settled_frames == 12 { break; }
            } else {
                settled_frames = 0;
            }
        }
        assert_eq!(settled_frames, 12, "replacement did not finish");
        eprintln!("night={night}, maximum wall error from the first frame through handoff {peak}");
    }
}

fn basement_levels(world: &mut World) {
    use genos_load::{GltfMesh, GltfScene, MeshInstance};

    world.scene.lighting.cone.landscape_cache_mib = 0;
    let floor = super::bounce_quad(
        vec![[-18., 0., 18.], [18., 0., 18.], [18., 0., -18.], [-18., 0., -18.]],
        [0., 1., 0.],
        0,
    );
    world.add_landscape(&GltfScene {
        meshes: vec![GltfMesh { primitives: vec![floor], ..GltfMesh::default() }],
        instances: [-3., -6., -9., -12.].map(|y| {
            let mut transform = genos_render::identity_pose();
            transform[13] = y;
            MeshInstance { mesh: 0, transform, node_name: None, skin: None }
        }).to_vec(),
        materials: vec![genos_load::PbrMaterial::default()],
        ..GltfScene::default()
    });
}

#[test]
fn dense_landscape_keeps_the_near_walls_closed() {
    use super::{ground_bounce_scene, open, wall_bounce_from, BounceScene};
    use genos_scene::{Sky, Vec3};

    let (_gpu, mut owner) = open();
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 1., 0.), std::f32::consts::FRAC_PI_4, -0.27);
    let mut wall = wall_bounce_from(&mut owner, camera);
    let [open, shut] = [false, true].map(|closed| {
        let mut world = ground_bounce_scene(0., 0., BounceScene::Hangar { closed });
        basement_levels(&mut world);
        world.scene.sky = Some(Sky { color: [0.37, 0.48, 0.62] });
        wall(&world)
    });
    assert!(
        open.iter().any(|&level| level > 10) && shut.iter().all(|&level| level <= 2),
        "dense hangar wall RGB open {open:?}, shut {shut:?} (guard {})",
        genos_render::LANDSCAPE_VISIBILITY
    );
}
