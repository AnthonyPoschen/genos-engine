use super::{card, grass_terrain, open, Camera, DebugView, PresentedFrame, ViewMode, World};

#[test]
fn scenery_in_front_of_the_draw_list_cannot_expose_the_ocean_below_land() {
    let (_gpu, mut owner) = open();
    let mut world = grass_terrain();
    world
        .scene
        .water
        .add_ocean(-1., 60., vec![])
        .expect("ocean");
    let ground = world.objects.pop().expect("ground patch");
    let slot = world.surfaces.len();
    world.surfaces.push(genos_render::Surface::default());
    let prop = card::card(slot, 1., 1., -3., 0.01, 1.);
    let first = world.objects.len();
    world.objects.extend(std::iter::repeat_n(prop, 8192));
    let end = world.objects.len();
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 2.;
    camera.pitch = -0.4;
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut soil = |world: &World| {
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        frame
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[2] > p[1].saturating_add(20) && p[2] > p[0].saturating_add(20))
            .count()
    };
    let sea = soil(&world);
    world.objects.push(ground);
    let crowded = soil(&world);
    world.objects.drain(first..end);
    let clear = soil(&world);
    eprintln!("soil pixels with ocean only {sea}, crowded {crowded}, clear {clear}");
    assert!(clear > sea + 10000);
    assert!(crowded.abs_diff(clear) < 100);
}
