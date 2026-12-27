use super::{Camera, DebugView, PresentedFrame, ViewMode, card, open, settled};

pub(super) fn normal_contrast() {
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let camera = Camera::new(0.0, 0.0, 0.0);
    let mut normals = vec![255; 256 * 256 * 4];
    for (i, pixel) in normals.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[0] = 128;
        pixel[1] = if i % 8 < 4 { 48 } else { 208 };
    }
    let surface = world
        .add_pbr_surface(
            (256, 256, vec![255; 256 * 256 * 4]),
            Some((256, 256, normals)),
            1.0,
            0.0,
            0,
        )
        .expect("striped normals");
    let y = camera.position.y;
    let mut panel = card::card(surface, 0., y, -3., 6., 1.);
    if let genos_render::DrawKind::Mesh { texcoords, .. } = &mut panel.kind {
        for uv in std::sync::Arc::make_mut(texcoords) {
            uv[1] *= 48.;
        }
    }
    world
        .objects
        .extend([panel, card::card(surface, 1.1, y, -1.5, 0.4, 0.02)]);
    let view = DebugView {
        mode: ViewMode::Normal,
        ..DebugView::default()
    };
    let width = usize::try_from(owner.device.width()).expect("width");
    let row = usize::try_from(owner.device.height() / 2).expect("row");
    let contrast = |frame: PresentedFrame| {
        let samples =
            (width / 2 - 60..width / 2 + 60).map(|x| frame.pixels[(row * width + x) * 4 + 1]);
        samples.clone().max().expect("peak") - samples.min().expect("trough")
    };
    let default = contrast(settled(
        &mut owner.window,
        &mut owner.device,
        &world,
        &camera,
        view,
    ));
    let mut settings = owner.device.material_settings();
    settings.anisotropy = genos_load::Anisotropy::X4;
    owner.device.set_material_settings(settings);
    let low = contrast(settled(
        &mut owner.window,
        &mut owner.device,
        &world,
        &camera,
        view,
    ));
    settings.anisotropy = genos_load::Anisotropy::X16;
    owner.device.set_material_settings(settings);
    let high = contrast(settled(
        &mut owner.window,
        &mut owner.device,
        &world,
        &camera,
        view,
    ));
    eprintln!("normal stripe contrast: 4x {low}, default {default}, 16x {high}");
    assert!(
        low < 15 && default.saturating_sub(low) > 30 && high.saturating_sub(default) > 30,
        "lost directional filtering (guard {})",
        genos_render::ATLAS_MINIFY,
    );
}

pub(super) fn stripe_stability() {
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    let mut rgba = vec![255_u8; 256 * 256 * 4];
    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[..3].fill(if index % 8 == 0 { 240 } else { 96 });
    }
    let surface = world.add_color_surface(256, 256, rgba).expect("stripes");
    let y = camera.position.y;
    world.objects.push(card::card(surface, 0., y, -3., 6., 17.));
    // Simultaneous magnification holds the atlas at mip zero.
    world
        .objects
        .push(card::card(surface, 1.1, y, -1.5, 0.4, 0.02));
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    for _ in 0..12 {
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    }
    assert_eq!(owner.device.material_finest(0), Some(0));
    let width = usize::try_from(owner.device.width()).expect("width");
    let row = usize::try_from(owner.device.height() / 2).expect("height");
    let mut sample = |dx| {
        camera.position.x = dx;
        let frame =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        (width / 2 - 60..width / 2 + 60)
            .map(|x| frame.pixels[(row * width + x) * 4])
            .collect::<Vec<_>>()
    };
    let a = sample(0.);
    let b = sample(0.004);
    let shift = a
        .iter()
        .zip(&b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .expect("samples");
    let low = *a.iter().min().expect("samples");
    let high = *a.iter().max().expect("samples");
    eprintln!("minified stripes {low}..{high}, largest change {shift}");
    assert!(
        low > 20 && high - low < 12 && shift < 8,
        "subpixel stripes flicker or vanish (guard {})",
        genos_render::ATLAS_MINIFY
    );
}
