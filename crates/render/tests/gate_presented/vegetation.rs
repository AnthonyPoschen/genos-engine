//! Check real raster output including the placement offset in `gl_InstanceIndex`.
use super::{open_size, Camera, PresentedFrame};
use genos_foliage::procedural::{Detail, PlantKind, PlantRecipe};
use genos_render::foliage::{Plant, PlantCulling, PlantLods};
use genos_scene::{ScopeSettings, Vec3};

#[path = "../scope_fixture/mod.rs"]
#[allow(dead_code, reason = "only the chart and dark world are needed here")]
mod sf;

pub(super) fn native_glass_resolves_the_chart_and_preserves_the_periphery() {
    let (_gpu, mut owner) = open_size(sf::WIDTH, sf::HEIGHT);
    let mut camera = Camera::new(0., 0., 0.);
    camera.view_tan = sf::BASE_TAN;
    let middle = sf::column_of(0.);
    let side = sf::column_of(sf::SIDE_TAN);
    let settings = ScopeSettings {
        reticle_brightness: 0.,
        temporal: false,
        ..sf::measure_settings()
    };
    let scope = sf::acog_view([0.; 3], settings);
    let (world, _) = sf::chart_world(&camera, true);
    let mut frame = |lens, world: &genos_render::World| {
        owner.device.set_scope(lens);
        owner.device.set_native_scope(true);
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera).luma()
    };
    let naked = frame(None, &world);
    let glass = frame(Some(scope), &world);
    let gap = |c, span| sf::bar_gap(&glass, c, span) / sf::bar_gap(&naked, c, span);
    assert!((gap(middle, 60.) - 4.).abs() <= 0.1);
    assert!((gap(side, 40.) - 1.).abs() <= 0.02);
    let (chart, _) = sf::chart_world(&camera, false);
    let reference = sf::chart_edge(&frame(None, &chart), middle);
    let edge = sf::chart_edge(&frame(Some(scope), &chart), middle);
    eprintln!("native chart edge {edge} px, bare {reference} px");
    assert!(
        edge < 2. * reference,
        "first frame edge {edge} px (guard native_scope)"
    );
    let mut moving = sf::acog_view([0.001, -0.0005, 0.], settings);
    moving.pose.aim[0] -= 0.01 * (sf::CHART_AT - sf::RELIEF);
    let turned = frame(Some(moving), &chart);
    let edge = sf::chart_edge(&turned, sf::column_of(0.03));
    eprintln!("moving chart edge {edge} px");
    assert!(edge < 2. * reference, "moving edge {edge} px");
    let mut wall = sf::dark_world();
    let (right, up, forward) = genos_render::scope::basis(&camera);
    let centre = camera.position + forward * sf::CHART_AT;
    wall.objects.push(sf::mesh(
        sf::quad(centre, right, up, [60., 60.]), [1.; 3], [0.; 3], genos_render::identity_pose(), None,
    ));
    wall.scene.lighting.direct.max_lights = 1;
    wall.scene.lighting.ambient.intensity = 0.;
    wall.scene.hdr.ev100 = 6.;
    wall.scene.push_light(genos_scene::Light {
        position: centre + right * 2.5 - forward * 0.6,
        color: [1.; 3],
        direction: Vec3::ZERO,
    });
    let lit = frame(Some(scope), &wall);
    let sample = |t| lit[sf::ix(sf::column_of(t)) + sf::row_of(0.) * sf::ix(f64::from(sf::WIDTH))];
    eprintln!("scope light at 1x {}, at 4x {}", sample(0.025), sample(0.1));
    assert!(sample(0.1) > sample(0.025) + 30., "light stayed at 1x behind the magnified wall (guard scope_lighting)");
    let off_axis = sf::acog_view([0.025, 0., 0.], settings);
    frame(Some(off_axis), &chart);
    assert!(!owner.device.native_scope_active());
}

pub(super) fn shared_branches_match_whole_plants() -> Result<(), String> {
    let (_gpu, mut owner) = open_size(sf::WIDTH, sf::HEIGHT);
    let mut camera = Camera::new(0., 0., 0.);
    camera.view_tan = sf::BASE_TAN;
    let mut paired = sf::dark_world();
    let mut separate = sf::dark_world();
    let shrub = PlantRecipe::new(PlantKind::Shrub, 177).generate();
    let parts = |detail| shrub.branch_parts(detail).ok_or("missing branch parts");
    let levels = [
        parts(Detail::Economy)?,
        parts(Detail::Near)?,
        parts(Detail::Middle)?,
        parts(Detail::Far)?,
    ];
    let plants = [0.65, -0.65].map(|x| Plant {
        root: Vec3::new(x, camera.position.y - 0.5, -2.),
        height: 1.,
        yaw: 0.,
    });
    let mut lod = PlantLods::add_branched(
        &mut paired,
        levels,
        &plants,
        &[true, false],
        [0., 1., 2., 3.],
    )?;
    paired.set_plant_wind(1., 0.2);
    separate.set_plant_wind(1., 0.2);
    lod.select(&mut paired, &camera, sf::HEIGHT, None, true)?;
    for (i, plant) in plants.iter().enumerate() {
        let [mut core, original, alternate] = parts(Detail::Economy)?;
        let forks = if i == 0 { alternate } else { original };
        core.vertices.extend(forks.vertices);
        core.colors.extend(forks.colors);
        core.normals.extend(forks.normals);
        separate.add_plants(
            core.vertices,
            core.normals,
            core.colors,
            std::slice::from_ref(plant),
        )?;
    }
    let mut capture = |world| {
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera).pixels
    };
    let a = capture(&paired);
    assert!(
        a.as_chunks::<4>().0.iter().filter(|p| p[1] > 12).count() > 1000,
        "missing shrub pixels"
    );
    let b = capture(&separate);
    let changed = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x.abs_diff(**y) > 4)
        .count();
    assert!(
        changed < 100,
        "{changed} channels differ (guard plant_forks)"
    );
    // The lens must reuse both choices even though their record offsets differ.
    let scope = sf::acog_view([0.; 3], sf::measure_settings());
    camera.set_pose(Vec3::new(0., camera.position.y, 4.), 0., 0.);
    lod.select(&mut paired, &camera, sf::HEIGHT, Some(&scope), true)?;
    owner.device.set_native_scope(true);
    owner.device.set_scope(Some(scope));
    let direct = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &paired, &camera);
    let [wide, lens] = owner.device.plant_raster_counts();
    assert_eq!(wide, lens);
    assert_eq!(lens[0..2], [2, 2]);
    paired.plant_culling = PlantCulling::Gpu;
    let indirect = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &paired, &camera);
    assert_eq!(owner.device.plant_cull_stats().indirect_commands, 4);
    assert_eq!(owner.device.plant_raster_counts(), [wide, lens]);
    let changed = direct
        .pixels
        .iter()
        .zip(&indirect.pixels)
        .filter(|(x, y)| x.abs_diff(**y) > 4)
        .count();
    assert!(changed < 100, "indirect shrub draws changed {changed} channels");
    Ok(())
}

pub(super) fn scoped_water() {
    let (_gpu, mut owner) = open_size(sf::WIDTH, sf::HEIGHT);
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 1.;
    camera.view_tan = sf::BASE_TAN;
    owner.device.set_scope(Some(sf::acog_view([0.; 3], sf::measure_settings())));
    owner.device.set_native_scope(true);
    for pitch in [0.035, -0.035] {
        camera.pitch = pitch;
        let mut world = sf::wall_world(&camera);
        world.scene.water.add_ocean(0., 30., Vec::new()).expect("flat ocean");
        let mut draw = |water| {
            world.scene.reflections.water = water;
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera).luma()
        };
        let dry = draw(false);
        let wet = draw(true);
        assert!(owner.device.native_scope_active());
        // The 1x ray here points down by about 0.1 rad. Through the 4x
        // lens it points down by only 0.025 rad relative to the aim.
        let delta = |x: usize| {
            let at: usize = 282 * 640 + x;
            (dry[at] - wet[at]).abs()
        };
        eprintln!("pitch={pitch} lens={} outside={}", delta(330), delta(500));
        assert!(delta(500) > 50.);
        if pitch > 0. {
            assert!(delta(330) < 4., "ocean covered the wall above the horizon");
        } else {
            assert!(delta(330) > 50., "missing water below the horizon");
        }
    }
}
