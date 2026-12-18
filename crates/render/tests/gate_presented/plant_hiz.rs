use super::{card, open, Camera, DebugView, PresentedFrame, ViewMode};
use genos_render::foliage::{Plant, PlantCulling};
use genos_render::Surface;
use genos_scene::Vec3;

pub(super) fn hiz_keeps_plants_visible_through_a_gap() -> Result<(), String> {
    let (_gpu, mut owner) = open();
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut camera = Camera::new(0., 0., 0.);
    camera.set_pose(Vec3::new(0., 2., 0.), 0., 0.);
    camera.view_tan = 0.6;
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let surface = world.surfaces.len();
    world.surfaces.push(Surface::default());
    // An ordinary wall and a dense plant panel leave a half-metre gap.
    // Only the panel hides the left plant, so testing scenery alone fails.
    world.objects = vec![card::card(surface, 10.5, 2., -10., 16., 1.)];
    let mut panel = Vec::new();
    for i in 0_u8..64 {
        let a = f32::from(i) / 64.;
        let b = f32::from(i + 1) / 64.;
        panel.extend([
            [-0.5, a, 0.],
            [0.5, a, 0.],
            [-0.5, b, 0.],
            [-0.5, b, 0.],
            [0.5, a, 0.],
            [0.5, b, 0.],
        ]);
    }
    world.add_plants(
        panel,
        vec![[0., 0., 1.]; 384],
        vec![[1., 0., 0.]; 384],
        &[Plant {
            root: Vec3::new(-6., -6., -10.),
            height: 16.,
            yaw: 0.,
        }],
    )?;
    world.add_plants(
        vec![[0., 0., 0.], [0.45, 1., 0.], [-0.45, 1., 0.]],
        vec![[0., 0., 1.]; 3],
        vec![[0., 1., 0.]; 3],
        &[-8., 5.5].map(|x| Plant {
            root: Vec3::new(x, 0., -20.),
            height: 4.,
            yaw: 0.,
        }),
    )?;
    let [reference, hiz] = [PlantCulling::Gpu, PlantCulling::HiZ].map(|policy| {
        world.plant_culling = policy;
        [false, true].map(|walls_hidden| {
            for wall in &mut world.objects[..2] {
                wall.hidden = walls_hidden;
            }
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            let stats = owner.device.plant_cull_stats();
            let submitted = owner.device.plant_raster_counts()[0][1];
            eprintln!("{policy:?} walls hidden={walls_hidden}, submitted={submitted}, {stats:?}");
            let active = policy == PlantCulling::HiZ && !walls_hidden;
            let rejected = usize::from(active);
            let visible = if walls_hidden || active { 2 } else { 3 };
            assert_eq!(
                stats.hiz_rejected, rejected,
                "{policy:?} walls hidden={walls_hidden} (guard gpu_plant_hiz)"
            );
            assert_eq!(submitted, visible);
            assert_eq!(stats.hiz_early_triangles, if active { 128 } else { 0 });
            frame
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[1] > 200 && p[0] < 50 && p[2] < 50)
                .collect::<Vec<_>>()
        })
    });
    let [gap, clear] = reference
        .each_ref()
        .map(|mask| mask.iter().filter(|&&p| p).count());
    eprintln!("Plant pixels through the gap={gap}, without the walls={clear}");
    assert!(gap > 20 && clear > 2 * gap, "gap={gap}, clear={clear}");
    for (expected, actual) in reference.iter().zip(&hiz) {
        let changed = expected.iter().zip(actual).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 0, "Hi-Z changed the presented plant mask");
    }
    Ok(())
}
