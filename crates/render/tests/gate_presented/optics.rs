#[test]
fn a_mesh_mirror_follows_its_pose_and_respects_depth() {
    use genos_render::{DrawKind, Surface};
    let (_gpu, mut owner) = open();
    let mut world = genos_render::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.objects.clear();
    world.reflectors.clear();
    world.reflection_swatch = false;
    world.terrain_horizon_m = 64_000.0;
    let camera = genos_render::grade_camera();
    world.surfaces = vec![Surface {
        mirror: true,
        ..Surface::default()
    }];
    world.objects.push(card::card(0, 0.0, 1.5, 0.0, 2.0, 1.0));
    let panel = |x, z, color| {
        let mut panel = card::card(0, x, 1.5, z, 2.0, 1.0);
        if let DrawKind::Mesh {
            surface,
            color: rgb,
            ..
        } = &mut panel.kind
        {
            *surface = None;
            *rgb = color;
        }
        panel
    };
    world.objects.push(panel(0.0, 6.0, [1.0, 0.0, 0.0]));
    world.objects.push(panel(6.0, 6.0, [0.0, 1.0, 0.0]));
    let mut centre = |world: &World| {
        let renderer = &mut *owner.device;
        let image = PresentedFrame::from_draw(&mut owner.window, renderer, world, &camera);
        let i =
            usize::try_from((renderer.height() / 2 * renderer.width() + renderer.width() / 2) * 4)
                .expect("centre");
        [image.pixels[i + 2], image.pixels[i + 1], image.pixels[i]]
    };
    let front = centre(&world);
    assert!(
        front[0] > 190 && front[1] < 50,
        "red target behind the eye {front:?} (guard mesh_mirror)"
    );
    world.scene.lighting = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High);
    world.scene.hdr = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
    for output in [
        genos_scene::OutputMode::Hdr10,
        genos_scene::OutputMode::Scrgb,
    ] {
        world.scene.hdr.output = output;
        let reflected = centre(&world);
        assert!(
            reflected[0] > 190 && reflected[1] < 50,
            "{output:?} lost the mirror {reflected:?}"
        );
    }
    if let DrawKind::Mesh { pose, .. } = &mut world.objects[0].kind {
        let (s, c) = 22.5_f32.to_radians().sin_cos();
        pose[0] = c;
        pose[2] = -s;
        pose[8] = s;
        pose[10] = c;
    }
    let turned = centre(&world);
    assert!(
        turned[1] > 190 && turned[0] < 50,
        "green target after rotation {turned:?}"
    );
    world.objects.push(panel(0.0, 2.0, [0.0, 0.0, 1.0]));
    let blocked = centre(&world);
    assert!(blocked[1] < 100, "foreground hides the mirror {blocked:?}");
}

#[test]
fn thin_glass_transmits_the_scene_and_stays_behind_opaque_objects() {
    use genos_render::{DrawKind, Glass, Surface};
    let (_gpu, mut owner) = open();
    let mut world = genos_render::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.objects.clear();
    world.reflectors.clear();
    world.reflection_swatch = false;
    world.scene.lighting = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High);
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let camera = genos_render::grade_camera();
    world.surfaces = vec![Surface {
        glass: Some(Glass::pane(0.35)),
        ..Surface::default()
    }];
    let panel = |z, slot, color| {
        let mut panel = card::card(0, 0.0, 1.5, z, 2.0, 1.0);
        if let DrawKind::Mesh {
            surface,
            color: rgb,
            ..
        } = &mut panel.kind
        {
            *surface = slot;
            *rgb = color;
        }
        panel
    };
    let mut centre = |world: &World| {
        let renderer = &mut *owner.device;
        let image = PresentedFrame::from_draw(&mut owner.window, renderer, world, &camera);
        let i =
            usize::try_from((renderer.height() / 2 * renderer.width() + renderer.width() / 2) * 4)
                .expect("centre");
        [image.pixels[i + 2], image.pixels[i + 1], image.pixels[i]]
    };
    world.objects.push(panel(1., Some(0), [0., 1., 0.]));
    world.objects.push(panel(0., None, [1., 0., 0.]));
    let through = centre(&world);
    assert!(
        through[0] > 100 && through[1] > 50 && through[2] < 50,
        "glass over red {through:?} (guard thin_glass)"
    );
    world.objects[0].hidden = true;
    let clear = centre(&world);
    assert!(
        clear[0] > through[0] && clear[1] < 20,
        "removed pane {clear:?}"
    );
    world.objects.push(panel(2., None, [0., 0., 1.]));
    let blue = centre(&world);
    world.objects[0].hidden = false;
    assert_eq!(centre(&world), blue, "pane behind opaque blue");
}

#[test]
fn a_fog_bank_in_front_of_glass_hides_the_pane_but_a_bank_behind_does_not() {
    use genos_render::{DrawKind, Glass, Surface};
    use genos_scene::weather::{Column, WeatherGrid};
    let (_gpu, mut owner) = open();
    let mut world = genos_render::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.objects.clear();
    world.reflectors.clear();
    world.reflection_swatch = false;
    world.scene.lighting = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High);
    world.surfaces = vec![Surface {
        glass: Some(Glass::pane(0.85)),
        ..Surface::default()
    }];
    let camera = genos_render::grade_camera();
    let mut pane = card::card(0, 0., 1.5, 1., 2., 1.);
    if let DrawKind::Mesh { surface, color, .. } = &mut pane.kind {
        *surface = Some(0);
        *color = [0., 1., 0.];
    }
    world.objects.push(pane);
    let mut contrast = |z| {
        let mut bank = Column::new(0., 12., 5., [0.; 2]);
        bank.layers[0].aerosol_per_m = 12.;
        let grid = WeatherGrid::new([-0.5, z], [1, 1], 1., vec![bank]).expect("bank");
        world.set_weather(Some(&grid)).expect("upload");
        let mut green = |hidden| {
            world.objects[0].hidden = hidden;
            let image = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            let i = usize::try_from((owner.device.height() / 2 * owner.device.width()
                + owner.device.width() / 2) * 4).expect("centre");
            image.pixels[i + 1]
        };
        green(false).abs_diff(green(true))
    };
    let behind = contrast(-1.);
    let front = contrast(2.);
    eprintln!("glass delta behind={behind} front={front}");
    assert!(behind > 30 && front <= 2, "guard weather_grid");
}
