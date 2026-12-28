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
    assert_eq!(owner.device.plant_cull_stats().gpu_candidates, 2);
    paired.plant_culling = PlantCulling::Gpu;
    let indirect = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &paired, &camera);
    assert_eq!(owner.device.plant_cull_stats().gpu_candidates, 2);
    let changed = direct
        .pixels
        .iter()
        .zip(&indirect.pixels)
        .filter(|(x, y)| x.abs_diff(**y) > 4)
        .count();
    assert!(changed < 100, "Nanite shrub draws changed {changed} channels under Gpu culling");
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

#[test]
fn terrain_templates_shade_the_ground_below_each_planting_region() -> Result<(), String> {
    use genos_foliage::grass::{Grass, Ground};
    use genos_render::{DebugView, ViewMode};

    let (_gpu, mut owner) = super::open();
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = super::grass_terrain();
    let mut camera = Camera::new(-23., 8., 0.);
    camera.position.y = 64.;
    camera.pitch = -genos_scene::PITCH_LIMIT;
    let paint = genos_json::parse(
        r#"{
        "materials": {
            "blue": {"low":[10,30,120],"high":[35,70,240],"scale":1.5},
            "red": {"low":[160,15,10],"high":[250,40,15],"scale":2}
        },
        "terrains": {
            "clay": {"ground":"red","coverage":0},
            "slate": {"ground":"blue","coverage":0},
            "green": {"ground":"grass","mix":[{"mesh":"grass:0","weight":1}]},
            "floor": {"ground":"litter","coverage":0,"mix":[{"mesh":"fern","weight":1}]},
            "soil": {"ground":"dirt","coverage":0,"mix":[{"mesh":"fern","weight":1}]}
        },
        "templates": {"edge":[
            {"terrain":"clay","weight":2,"clump":[5,10],"variance":0.95,"region":25},
            {"terrain":"soil","weight":2,"clump":[7,14]},
            {"terrain":"slate","weight":2,"clump":[6,10],"variance":1,"region":21},
            {"terrain":"green","weight":3,"clump":[9,21]},
            {"terrain":"floor","weight":2,"clump":[12,12]}
        ]},
        "strokes":[{"center":[0,0],"radius":220,
            "polygon":[[-180,-180],[180,-180],[180,180],[-180,180]],
            "density":220,"length":[0.12,0.23],"width":0.018,
            "seed":42,"template":"edge"}]
    }"#,
    )?;
    let field = Grass::terrain_from_json(&paint, camera.position, |_, _| None)?;
    world.set_painted_cover(&field);
    let shot = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    let width = u16::try_from(owner.device.width()).expect("frame width");
    let height = u16::try_from(owner.device.height()).expect("frame height");
    let forward = genos_scene::look_direction(camera.yaw, camera.pitch);
    let up = Vec3::X.cross(forward);
    let span = camera.view_tan / f32::from(height);
    let mut colors = [[0u32; 2]; 2];
    let mut greens = 0;
    let mut lawn = 0;
    let mut soil = Vec::new();
    let mut litter = Vec::new();
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let offset = |i, n| (2. * f32::from(i) + 1. - f32::from(n)) * span;
            let ray = forward + Vec3::X * offset(x, width) - up * offset(y, height);
            let point = camera.position - ray * (camera.position.y / ray.y);
            let index = usize::from(y) * usize::from(width) + usize::from(x);
            let [b, g, r, _] = shot.pixels.as_chunks::<4>().0[index];
            match field.ground_at(0, [point.x, point.z]) {
                Ground::Grass => {
                    lawn += 1;
                    greens += i32::from(g > r && g > b);
                }
                Ground::Custom(m) => {
                    let blue = m.low[2] > m.low[0];
                    let counts = &mut colors[usize::from(blue)];
                    counts[0] += 1;
                    counts[1] += u32::from(if blue {
                        b > r && b > g
                    } else {
                        r > b && r > g.saturating_add(35)
                    });
                }
                Ground::Dirt => soil.push(r.saturating_sub(g)),
                Ground::Litter => litter.push(r.saturating_sub(g)),
            }
        }
    }
    eprintln!("GPU custom material samples [total, matched] {colors:?}");
    for [total, matched] in colors {
        assert!(total > 300 && matched * 10 > total * 9);
    }
    // Dry earth has a stronger red cast than the dark forest floor.
    // Compare opposite deciles so mismatched patches cannot hide in a mean.
    assert!(lawn > 300 && soil.len() > 300 && litter.len() > 300);
    soil.sort_unstable();
    litter.sort_unstable();
    let pale = soil[soil.len() / 10];
    let dark = litter[litter.len() * 9 / 10];
    eprintln!("GPU match {greens}/{lawn} green, soil R-G p10 {pale}, litter R-G p90 {dark}");
    assert!(greens * 10 > lawn * 9);
    assert!(pale > dark.saturating_add(4));

    let mut patches = |width: &str| -> Result<_, String> {
        let doc = r#"{
          "materials":{
            "r":{"low":[255,0,0],"high":[255,0,0],"scale":1},
            "g":{"low":[0,255,0],"high":[0,255,0],"scale":1},
            "b":{"low":[0,0,255],"high":[0,0,255],"scale":1}
          },
          "terrains":{
            "red":{"ground":"r","edge":{"pattern":"patches","blend":WIDTH}},
            "green":{"ground":"g","edge":{"pattern":"patches","blend":WIDTH}},
            "blue":{"ground":"b","edge":{"pattern":"patches","blend":WIDTH}}
          },
          "templates":{"mix":[
            {"terrain":"red","weight":1,"clump":[5,10]},
            {"terrain":"green","weight":1,"clump":[5,10]},
            {"terrain":"blue","weight":1,"clump":[5,10]}
          ]},
          "strokes":[{"center":[0,0],"radius":220,"density":80,"length":[0.1,0.2],
                      "width":0.018,"seed":42,"template":"mix"}]
        }"#.replace("WIDTH", width);
        let field = Grass::terrain_from_json(&genos_json::parse(&doc)?, camera.position, |_, _| None)?;
        world.set_painted_cover(&field);
        let shot = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        Ok((field, shot))
    };
    let (_, hard) = patches("0")?;
    let (field, mixed) = patches("1")?;
    let mut changed = 0;
    let mut matching = 0;
    for y in 0..height {
        for x in 0..width {
            let index = usize::from(y) * usize::from(width) + usize::from(x);
            let pixel = mixed.pixels.as_chunks::<4>().0[index];
            if pixel == hard.pixels.as_chunks::<4>().0[index] {
                continue;
            }
            changed += 1;
            let offset = |i, n| (2. * f32::from(i) + 1. - f32::from(n)) * span;
            let ray = forward + Vec3::X * offset(x, width) - up * offset(y, height);
            let point = camera.position - ray * (camera.position.y / ray.y);
            let layer = field.layer_index(0, [point.x, point.z]).unwrap();
            let pure = (0..3).all(|i| if i == 2 - layer { pixel[i] > 160 } else { pixel[i] < 8 });
            matching += i32::from(pure);
        }
    }
    eprintln!("Pure patch pixels matching planted terrain {matching}/{changed}");
    assert!(changed > 300);
    assert!(matching * 10 > changed * 9);

    // Compare with bare soil well beyond the reach of a leaf tip at the seam.
    camera.position.y = 3.;
    let mut floor = |kind: &str| -> Result<_, String> {
        let doc = r#"{
          "terrains":{
            "soil":{"ground":"dirt","edge":{"pattern":"patches","blend":1}},
            "fall":{"ground":"KIND","edge":{"pattern":"patches","blend":1}}
          },
          "templates":{"mix":[
            {"terrain":"soil","weight":1,"clump":[1,2]},
            {"terrain":"fall","weight":1,"clump":[1,2]}
          ]},
          "strokes":[{"center":[0,0],"radius":220,"density":80,"length":[0.1,0.2],
                      "width":0.018,"seed":42,"template":"mix"}]
        }"#.replace("KIND", kind);
        let field = Grass::terrain_from_json(&genos_json::parse(&doc)?, camera.position, |_, _| None)?;
        world.set_painted_cover(&field);
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        Ok((field, frame))
    };
    let (_, bare) = floor("dirt")?;
    let (field, fall) = floor("litter")?;
    let mut samples = [0; 2];
    let mut exposed = [0; 2];
    let mut darkened = [0; 2];
    for y in (0..height).step_by(3) {
        for x in (0..width).step_by(3) {
            let offset = |i, n| (2. * f32::from(i) + 1. - f32::from(n)) * span;
            let ray = forward + Vec3::X * offset(x, width) - up * offset(y, height);
            let p = camera.position - ray * (camera.position.y / ray.y);
            let at = |dx, dz| field.layer_index(0, [p.x + dx, p.z + dz]).unwrap();
            let layer = at(0., 0.);
            let offsets = [-0.14, 0., 0.14];
            if offsets.iter().any(|&a| offsets.iter().any(|&b| at(a, b) != layer)) {
                continue;
            }
            let i = (usize::from(y) * usize::from(width) + usize::from(x)) * 4 + 2;
            samples[layer] += 1;
            exposed[layer] += i32::from(bare.pixels[i].abs_diff(fall.pixels[i]) <= 2);
            darkened[layer] += i32::from(bare.pixels[i].saturating_sub(fall.pixels[i]) > 35);
        }
    }
    eprintln!("Ground interiors {samples:?}, exposed soil {exposed:?}, dark cover {darkened:?}");
    assert!(samples.iter().all(|&n| n > 100));
    assert!(darkened[0] * 100 > samples[0]);
    assert!(exposed[1] * 100 > samples[1]);
    assert!(darkened[1] * samples[0] > darkened[0] * samples[1]);
    Ok(())
}

#[test]
fn terrain_templates_blend_only_the_enabled_side_of_a_boundary() -> Result<(), String> {
    use genos_foliage::grass::{Grass, Ground};
    use genos_render::{DebugView, ViewMode};

    let (_gpu, mut owner) = super::open();
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut camera = Camera::new(-23., 8., 0.);
    camera.position.y = 64.;
    camera.pitch = -genos_scene::PITCH_LIMIT;
    let width = u16::try_from(owner.device.width()).expect("frame width");
    let height = u16::try_from(owner.device.height()).expect("frame height");
    let mut world = super::grass_terrain();
    let mut render = |blend: &str, pattern: &str| -> Result<_, String> {
        let doc = r#"{
          "terrains":{
            "lawn":{"ground":"grass","edge":{"blend":0,"pattern":"smooth"},
              "edges":{"soil":{"blend":BLEND,"pattern":"PATTERN"}}},
            "soil":{"ground":"dirt","coverage":0,"edge":{"blend":0,"pattern":"smooth"}}
          },
          "templates":{"garden":[
            {"terrain":"lawn","weight":1,"clump":[7,14]},
            {"terrain":"soil","weight":1,"clump":[7,14]}
          ]},
          "strokes":[{"center":[0,0],"radius":220,"density":220,
            "length":[0.12,0.23],"width":0.018,"seed":42,"template":"garden"}]
        }"#
        .replace("BLEND", blend)
        .replace("PATTERN", pattern);
        let field =
            Grass::terrain_from_json(&genos_json::parse(&doc)?, camera.position, |_, _| None)?;
        world.set_painted_cover(&field);
        let image =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        Ok((field, image))
    };
    let (field, hard) = render("0", "smooth")?;
    let (_, smooth) = render("1", "smooth")?;
    let (_, broken) = render("1", "broken")?;
    let (_, dirty) = render("1", "dirty")?;
    let forward = genos_scene::look_direction(camera.yaw, camera.pitch);
    let up = Vec3::X.cross(forward);
    let span = camera.view_tan / f32::from(height);
    let mut changed = [0; 4];
    for y in 0..height {
        for x in 0..width {
            let offset = |i, n| (2. * f32::from(i) + 1. - f32::from(n)) * span;
            let ray = forward + Vec3::X * offset(x, width) - up * offset(y, height);
            let point = camera.position - ray * (camera.position.y / ray.y);
            let index = usize::from(y) * usize::from(width) + usize::from(x);
            let differs = |shot: &PresentedFrame| {
                let a = smooth.pixels.as_chunks::<4>().0[index];
                let b = shot.pixels.as_chunks::<4>().0[index];
                (0..3).any(|i| a[i].abs_diff(b[i]) > 5)
            };
            if field.ground_at(0, [point.x, point.z]) == Ground::Grass {
                changed[0] += i32::from(differs(&hard));
                changed[1] += i32::from(differs(&broken));
                changed[2] += i32::from(differs(&dirty));
            } else {
                changed[3] += i32::from(differs(&hard));
            }
        }
    }
    eprintln!("Changed lawn pixels (hard, broken, dirty) and changed soil pixels: {changed:?}");
    assert!(changed[..3].iter().all(|&n| n > 300));
    assert!(changed[3] * 20 < changed[0], "reverse edge must stay hard");
    Ok(())
}
