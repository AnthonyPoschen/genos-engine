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
