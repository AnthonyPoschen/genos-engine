use super::{open, scope_fixture as sf, Camera, PresentedFrame, World};
use genos_render::effects::{GpuEffects, Streak};

pub(super) fn check() {
    let (_guard, mut owner) = open();
    let mut camera = Camera::new(0., 0., 0.);
    camera.view_tan = sf::BASE_TAN;
    let (right, up, forward) = genos_render::scope::basis(&camera);
    let mut world = sf::dark_world();
    world.objects.push(sf::mesh(
        sf::quad(camera.position + forward * 10., right, up, [15.; 2]),
        [0.; 3],
        [0.03; 3],
        genos_render::identity_pose(),
        None,
    ));
    let mut center = |world: &World| {
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        let luma = frame.luma();
        (88..92)
            .map(|y| luma[y * 320 + 158..y * 320 + 162].iter().sum::<f64>())
            .sum::<f64>()
            / 16.
    };
    for _ in 0..8 {
        center(&world);
    }
    let clear = center(&world);
    world.streaks.push(Streak {
        center: camera.position + forward * 12.,
        half_motion: up * 0.5,
        radius: 0.14,
        color: [1.; 3],
        opacity: 0.25,
    });
    let behind = center(&world);
    world.streaks[0].center = camera.position + forward * 4.;
    let faint = center(&world);
    world.streaks[0].opacity = 0.95;
    let bright = center(&world);
    let mut stream = GpuEffects::new(128);
    stream.step(0.01);
    stream.present(&mut world);
    let shared = center(&world);
    world.streaks.clear();
    let gone = center(&world);
    eprintln!("streak clear={clear} behind={behind} faint={faint} bright={bright} shared={shared} gone={gone}");
    assert!(faint > clear + 5. && bright > faint + 5., "(guard streaks)");
    assert!((shared - bright).abs() < 3., "(guard streaks)");
    assert!(
        (behind - clear).abs() < 2. && (gone - clear).abs() < 2.,
        "(guard streaks)"
    );
}
