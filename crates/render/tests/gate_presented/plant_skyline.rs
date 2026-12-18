use super::{card, open, Camera, DebugView, PresentedFrame, ViewMode, World};
use genos_render::foliage::{Plant, PlantCulling, TerrainOccluder};
use genos_render::{
    Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample, TerrainVertex, MAT_TERRAIN,
};
use genos_scene::Vec3;

fn ridge() -> Result<World, String> {
    let mut world = card::empty_world();
    world.objects.clear();
    world.scene.lighting.cone.enabled = false;
    world.terrain_horizon_m = 6000.;
    let mut vertices = Vec::new();
    let axis: [i16; 9] = [-80, -60, -20, -2, 0, 2, 20, 60, 80];
    for z in axis.windows(2) {
        for x in axis.windows(2) {
            let at = |u: usize, v: usize| {
                let point = TerrainSample {
                    height: if x[u].abs() == 20 || z[v].abs() == 20 {
                        10.
                    } else {
                        0.
                    },
                    normal: [0., 1., 0.],
                    color: [0.; 3],
                };
                TerrainVertex::new([x[u], z[v]].map(f32::from), point, point)
            };
            vertices.extend([at(0, 0), at(0, 1), at(1, 0), at(1, 0), at(0, 1), at(1, 1)]);
        }
    }
    let surface = world.surfaces.len();
    world.surfaces.push(Surface {
        material_flags: MAT_TERRAIN,
        ..Surface::default()
    });
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0., 5., 0.],
            half: [80., 5., 80.],
        },
        kind: DrawKind::Terrain {
            patch: TerrainPatch::new(vertices),
            surface,
            blend: 0.,
        },
    });
    world.plant_occluder = Some(TerrainOccluder::new(&world, 0).ok_or("invalid ridge")?);
    Ok(world)
}

pub(super) fn gpu_culling_keeps_crowns_above_the_ridge() -> Result<(), String> {
    let (_gpu, mut owner) = open();
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    for turn in 0_u8..8 {
        let yaw = f32::from(turn) * std::f32::consts::FRAC_PI_4;
        let mut camera = Camera::new(0., 0., yaw);
        camera.set_pose(Vec3::new(0., 3., 0.), yaw, 0.);
        camera.view_tan = 0.6;
        let mut world = ridge()?;
        let (sin, cos) = yaw.sin_cos();
        let plant = |side, height| Plant {
            root: Vec3::new(60. * sin + side * cos, 0., -60. * cos + side * sin),
            height,
            yaw,
        };
        world.add_plants(
            vec![[0., 0., 0.], [0.15, 1., 0.], [-0.15, 1., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[0., 1., 0.]; 3],
            &[plant(-8., 12.), plant(8., 32.)],
        )?;
        let mut crown = |policy| {
            world.plant_culling = policy;
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            frame
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[1] > 200 && p[0] < 50 && p[2] < 50)
                .collect::<Vec<_>>()
        };
        let linear = crown(PlantCulling::Linear);
        let gpu = crown(PlantCulling::Gpu);
        let stats = owner.device.plant_cull_stats();
        let visible = linear.iter().filter(|&&p| p).count();
        let changed = linear.iter().zip(&gpu).filter(|(a, b)| a != b).count();
        eprintln!("turn {turn}, {visible} crown pixels, {changed} changed, {stats:?}");
        assert!(visible > 100, "missing reference crown on turn {turn}");
        assert_eq!(changed, 0, "GPU changed the crown on turn {turn}");
        assert_eq!(
            stats.gpu_candidates, 2,
            "GPU culling inactive on turn {turn}"
        );
        assert_eq!(
            stats.terrain_rejected, 1,
            "turn {turn} (guard gpu_plant_skyline)"
        );
        assert_eq!(owner.device.plant_raster_counts()[0][1], 1, "turn {turn}");
    }
    Ok(())
}
