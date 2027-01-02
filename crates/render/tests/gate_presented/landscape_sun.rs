use super::{Camera, DebugView, ViewMode, World, card, open, settled};

pub(super) fn landscape_props_block_the_sun_until_hidden() {
    panel_shadow(false);
}

#[test]
fn a_distant_point_lamp_needs_a_clear_path_on_first_approach() {
    panel_shadow(true);
}

#[test]
fn landscape_sun_stays_on_a_rotated_wall_during_distant_camera_motion() {
    use genos_scene::Vec3;

    let (_gpu, mut owner) = open();
    let centre = Vec3::new(-80_940.91, 58.5, 74_227.16);
    let (mut world, mut camera, _, caster) = panel_scene_at(false, centre, -0.7);
    world.objects[caster].hidden = true;
    let view = DebugView { mode: ViewMode::Direct, ..DebugView::default() };
    let mid = (owner.device.height() / 2) * owner.device.width() + owner.device.width() / 2;
    for step in 0..12_u16 {
        let distance = 3.0 + f32::from(step) / 128.0;
        camera.set_pose(centre + Vec3::new(0., 0., distance), 0., 0.);
        let frame = settled(&mut owner.window, &mut owner.device, &world, &camera, view);
        let light = frame.luma()[usize::try_from(mid).expect("pixel index")];
        assert!(light > 60., "unobstructed wall at {distance} m: {light}");
    }
}

fn panel_scene(paired: bool) -> (World, Camera, genos_scene::Vec3, usize) {
    panel_scene_at(paired, genos_scene::Vec3::new(-12_230.0, 207.25, -16_440.0), 0.)
}

fn panel_scene_at(
    paired: bool, centre: genos_scene::Vec3, yaw: f32,
) -> (World, Camera, genos_scene::Vec3, usize) {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
    use genos_scene::{HdrSettings, Light, LightingPreset, LightingSettings, Vec3};

    let mut world = card::empty_world();
    world.terrain_horizon_m = 64_000.0;
    world.scene.lighting = LightingSettings::preset(LightingPreset::High);
    world.scene.hdr = HdrSettings::legacy_bytes();
    world.scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.0, -1.0, -1.0),
        color: [3.0; 3],
    });
    let mut camera = Camera::opening();
    camera.set_pose(centre + Vec3::new(0.0, 0.0, 3.0), 0.0, 0.0);
    camera.far = 65_000.0;

    let mesh = |positions: Vec<[f32; 3]>, indices| GltfMesh {
        primitives: vec![Primitive {
            normals: vec![[0.0, 0.0, 1.0]; positions.len()],
            positions,
            indices,
            material: Some(0),
            ..Primitive::default()
        }],
        ..GltfMesh::default()
    };
    let instance = |mesh, at: Vec3| {
        let mut transform = genos_render::identity_pose();
        let (sin, cos) = yaw.sin_cos();
        transform[0] = cos;
        transform[2] = -sin;
        transform[8] = sin;
        transform[10] = cos;
        transform[12..15].copy_from_slice(&[at.x, at.y, at.z]);
        MeshInstance {
            mesh,
            transform,
            node_name: None,
            skin: None,
        }
    };
    let mut receiver = panel(0.0, 0.0, 0.0, 2.5).to_vec();
    receiver.extend(panel(-1.5, 1.8, 1.8, 0.4));
    let above_view = centre + Vec3::new(0.0, 1.8, 1.8);
    let mut model = GltfScene {
        meshes: vec![
            mesh(receiver, vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]),
            mesh(panel(0.0, 0.0, 0.0, 0.4).to_vec(), vec![0, 1, 2, 0, 2, 3]),
        ],
        instances: vec![instance(0, centre), instance(1, above_view)],
        materials: vec![PbrMaterial {
            metallic: 0.0,
            ..PbrMaterial::default()
        }],
        ..GltfScene::default()
    };
    if paired {
        // The trim is independent of the collision panel. Hiding just
        // the solid opens the distant path while close shadows keep trim.
        model.instances[1].node_name = Some("wall.solid".into());
        // Pairing requires identical node transforms. Offset the vertices
        // towards the light so the ray meets the trim before the solid.
        model.meshes.push(mesh(panel(0., 0.1, 0.1, 0.4).to_vec(), vec![0, 1, 2, 0, 2, 3]));
        let mut trim = instance(2, above_view);
        trim.node_name = Some("wall".into());
        model.instances.push(trim);
        // A breakable pane collides with bodies but is transparent to light.
        let mut pane = mesh(panel(0., 0., 0., 0.4).to_vec(), vec![0, 1, 2, 0, 2, 3]);
        pane.primitives[0].material = Some(1);
        model.materials.push(PbrMaterial {
            name: Some("glass".into()),
            base_color: [0.38, 0.62, 0.66, 0.13],
            alpha_mode: genos_load::AlphaMode::Blend,
            ..PbrMaterial::default()
        });
        model.meshes.push(pane);
        let mut window = instance(3, above_view);
        window.node_name = Some("pane.glass.solid".into());
        model.instances.push(window);
    }
    let caster = world
        .add_landscape_instances(&model)
        .find_map(|(instance, object)| (instance == 1).then_some(object))
        .expect("offscreen panel");

    (world, camera, centre, caster)
}

fn panel_shadow(point: bool) {
    use genos_scene::Vec3;
    let (_gpu, mut owner) = open();
    let (mut world, mut camera, centre, caster) = panel_scene(point);
    let mut sample = |world: &World, camera: &Camera, far, shadows| {
        owner.device.set_view_quality(far, shadows);
        let view = DebugView {
            mode: ViewMode::Direct,
            ..DebugView::default()
        };
        let frame = settled(&mut owner.window, &mut owner.device, world, camera, view);
        let width = usize::try_from(owner.device.width()).expect("width");
        let height = usize::try_from(owner.device.height()).expect("height");
        let mid = (height / 2) * width + width / 2;
        let light = frame.luma();
        [light[mid - width / 4], light[mid], light[mid + width / 4]]
    };
    if point {
        world.scene.lighting.cone.bounce = false;
        world.scene.lighting.cone.sun = false;
        world.scene.lighting.cone.lamp_map_tiles = 0;
        let light = world.scene.light_mut(0);
        light.position = centre + Vec3::new(0., 3.6, 3.6);
        light.direction = Vec3::ZERO;
        light.color = [2.; 3];
        camera.set_pose(centre + Vec3::new(0., 0., 150.), 0., 0.);
        camera.view_tan /= 50.;
        let blocked = sample(&world, &camera, None, None)[1];
        world.objects[caster].hidden = true;
        let clear = sample(&world, &camera, None, None)[1];
        eprintln!("distant lamp blocked {blocked}, clear {clear}");
        assert!(clear > 60. && blocked < clear * 0.1);
        camera.set_pose(centre + Vec3::new(0., 0., 75.), 0., 0.);
        camera.view_tan *= 2.;
        let partial = sample(&world, &camera, None, None)[1];
        assert!(partial > clear * 0.1 && partial < clear * 0.9, "trim transition: {partial}");
        world.objects[caster].hidden = false;
        let wall = sample(&world, &camera, None, None)[1];
        assert!(wall < clear * 0.1, "wall behind fading trim leaked light: {wall}");
        world.objects[caster].hidden = true;
        camera.set_pose(centre + Vec3::new(0., 0., 3.), 0., 0.);
        camera.view_tan *= 25.;
        let trim = sample(&world, &camera, None, None)[1];
        assert!(trim < clear * 0.1, "near trim shadow lost: {trim}");
        return;
    }
    let [_, without_shadow, _] = sample(&world, &camera, None, Some(0));
    let mut distant = camera.clone();
    distant.set_pose(centre + Vec3::new(0.0, 0.0, 150.0), 0.0, 0.0);
    distant.view_tan /= 50.;
    let [_, near_only, _] = sample(&world, &distant, None, Some(1));
    let [_, medium, _] = sample(&world, &distant, None, Some(2));
    let [_, _, clipped] = sample(&world, &camera, Some(2.), Some(3));
    let [self_shadow, shadow, lit] = sample(&world, &camera, None, None);
    let initial = world.scene.light(0).direction;
    world.scene.light_mut(0).direction = Vec3::new(0., -0.4, -1.);
    let turned = sample(&world, &camera, None, None)[1];
    assert!(turned > lit * 0.75, "the sun cleared the panel: {turned}");
    world.scene.light_mut(0).direction = initial;
    let returned = sample(&world, &camera, None, None)[1];
    assert!(returned < lit * 0.25, "the sun went behind the panel: {returned}");
    for (dx, blocked) in [(3., false), (-3., true), (3., false), (-3., true)] {
        let genos_render::DrawKind::Mesh { pose, .. } = &mut world.objects[caster].kind else {
            unreachable!("panel is a mesh")
        };
        pose[12] += dx;
        let center = sample(&world, &camera, None, None)[1];
        assert!((center < lit * 0.25) == blocked, "moving shadow at center: {center}");
    }
    // Keep the blocker in place while disabling and restoring shadows.
    let disabled = sample(&world, &camera, None, Some(0))[1];
    let restored = sample(&world, &camera, None, None)[1];
    assert!((disabled - lit).abs() < 3. && restored < lit * 0.25, "shadow toggle: {disabled}, {restored}");
    world.objects[caster].hidden = true;
    let [remaining, clear, reference] = sample(&world, &camera, None, None);
    eprintln!(
        "landscape sun gate [self, neighbour, lit] before [{self_shadow}, {shadow}, {lit}] \
         hidden [{remaining}, {clear}, {reference}]"
    );
    assert!(
        lit > 80.0
            && self_shadow.max(shadow).max(remaining) < lit * 0.25
            && (clear - lit).abs() < 3.0
            && (reference - lit).abs() < 3.0,
        "offscreen shadow or removal failed (guard {})",
        genos_render::LANDSCAPE_SUN
    );
    eprintln!(
        "quality off {without_shadow} low {near_only} medium {medium} clipped {clipped} restored {lit}"
    );
    assert!((without_shadow - lit).abs() < 3. && (near_only - lit).abs() < 3.);
    assert!(medium < lit * 0.25 && (clipped - lit).abs() > 30.);
}

fn panel(x: f32, y: f32, z: f32, half: f32) -> [[f32; 3]; 4] {
    [
        [x - half, y - half, z],
        [x + half, y - half, z],
        [x + half, y + half, z],
        [x - half, y + half, z],
    ]
}

fn add_distant_lamps(world: &mut World, centre: genos_scene::Vec3) {
    use genos_scene::{Light, Vec3};
    for x in -10_i16..10 {
        world.scene.push_light(Light {
            position: centre + Vec3::new(f32::from(x), 2., -80.),
            direction: Vec3::ZERO,
            color: [0.1; 3],
        });
    }
}

#[test]
fn replanting_standing_trees_updates_sun_and_beams_on_the_first_frame() {
    use genos_foliage::{Wind, grass::Clump, tree::Tree};
    use genos_render::foliage::{GrassDraw, PlantMesh, TreeDraw};
    use genos_scene::Vec3;

    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = usize::try_from(renderer.width()).expect("width");
    let offset = usize::try_from(renderer.height() / 6).expect("offset");
    let targets = |frame: super::PresentedFrame| {
        let light = frame.luma();
        let mid = light.len() / 2 + width / 2;
        [light[mid - offset], light[mid + offset]]
    };
    let view = DebugView { mode: ViewMode::Direct, ..DebugView::default() };

    for name in ["sun", "flashlight", "headlight"] {
        let (mut world, mut camera, centre, caster) = panel_scene(false);
        world.objects[caster].hidden = true;
        camera.view_tan = 2. / 3.;
        // The wall is 3 m away, so the samples are at x = ±2/3 m.
        // The crown is above the camera frustum, halfway to either beam.
        let x = if name == "sun" {
            2. / 3.
        } else {
            let lamp = world.scene.light_mut(0);
            lamp.position = centre + Vec3::new(0., 3.6, 3.6);
            lamp.direction = Vec3::ZERO;
            lamp.color = [2.; 3];
            let axis = Vec3::new(0., -1., -1.);
            if name == "flashlight" {
                assert!(world.scene.aim_spotlight(0, axis, 25., 25.));
            } else {
                assert!(world.scene.aim_headlight(0, axis, 25., 25.));
            }
            1. / 3.
        };
        let clear = targets(settled(window, renderer, &world, &camera, view));
        assert!(clear.iter().all(|&v| v > 40.), "{name} unobstructed wall {clear:?}");

        let mut trees = GrassDraw::default();
        let [a, b, c, d] = panel(0., 0.5, 0., 0.5);
        let crown = || PlantMesh {
            vertices: vec![a, b, c, a, c, d],
            normals: vec![[0., 0., 1.]; 6],
            colors: vec![[0.1, 0.7, 0.1]; 6],
        };
        let mut check = |world: &genos_render::World, state: &str, blocked: Option<usize>| {
            let first = targets(super::PresentedFrame::from_draw(window, renderer, world, &camera));
            for (i, (&value, &lit)) in first.iter().zip(&clear).enumerate() {
                let valid = if blocked == Some(i) {
                    value < lit * 0.25
                } else {
                    (value - lit).abs() < lit * 0.1
                };
                assert!(
                    valid,
                    "{name} {state} first frame {first:?}, clear {clear:?}, expected shadow at \
                     {blocked:?} (guard {})",
                    genos_render::LANDSCAPE_SUN
                );
            }
        };
        trees.register_mesh("tree", crown()).expect("tree mesh");
        for (state, position, blocked) in [
            ("plant", Some(-x), Some(0)),
            ("move", Some(x), Some(1)),
            ("clear", None, None),
            ("restore", Some(-x), Some(0)),
        ] {
            let tree = position.map(|x| Clump {
                root: centre + Vec3::new(x, 1.4, 1.8),
                height: 0.8,
                yaw: 0.,
                variant: 0,
                mesh: Some("tree".into()),
            });
            trees.replant_trees(&mut world, tree.iter());
            check(&world, state, blocked);
        }

        // The impact switches the same crown from a shared placement to a
        // skinned tree. Its old shadow must disappear as soon as it falls.
        trees.replant_trees(&mut world, std::iter::empty());
        let root = centre + Vec3::new(-x, 1.4, 1.8);
        let mut tree = Tree::new(root, 0.8, 123);
        let mut draw = TreeDraw::new_plant(&mut world, &tree, std::sync::Arc::new(crown()), 0., 0.8);
        check(&world, "bind", Some(0));
        assert_eq!(tree.hit(root, Vec3::X * -10000.), Some(0));
        tree.step(0.5, 0., &Wind::default(), &[]);
        draw.sync(&mut world, &tree);
        check(&world, "fall", None);
        draw.release(&mut world);
        check(&world, "unload", None);
    }
}

#[test]
fn moving_spotlights_reach_the_new_target_on_the_first_frame() {
    use genos_scene::{Scene, Vec3};

    let (_gpu, mut owner) = open();
    let (mut world, camera, centre, _) = panel_scene(false);
    add_distant_lamps(&mut world, centre);
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_antialias(genos_render::Antialias::Taa);
    let lamp = world.scene.light_mut(0);
    lamp.direction = Vec3::ZERO;
    lamp.color = [1.; 3];

    let width = usize::try_from(renderer.width()).expect("width");
    let targets = |frame: super::PresentedFrame| {
        let light = frame.luma();
        let mid = light.len() / 2 + width / 2;
        [light[mid], light[mid + width / 4]]
    };
    let view = DebugView::default();
    for (name, aim) in ["flashlight", "headlight"]
        .into_iter()
        .zip([Scene::aim_spotlight, Scene::aim_headlight])
    {
        world.scene.light_mut(0).position = camera.position;
        assert!(aim(&mut world.scene, 0, -Vec3::Z, 12., 25.));
        let initial = targets(settled(window, renderer, &world, &camera, view));
        assert!(
            initial[0] > initial[1] + 40.,
            "{name} at centre {initial:?} (guard {})",
            genos_render::DIRECT_IN_COMPOSE
        );

        let mut measure = |world: &World| {
            let first = super::PresentedFrame::from_draw(window, renderer, world, &camera);
            let stable = settled(window, renderer, world, &camera, view);
            (targets(first), targets(stable))
        };
        world.scene.light_mut(0).position.x += 1.5;
        let (moved, stationary) = measure(&world);
        let back = centre - world.scene.light(0).position;
        assert!(aim(&mut world.scene, 0, back, 12., 25.));
        let (turned, aimed) = measure(&world);
        eprintln!("{name} [centre, right] {initial:?} moved {moved:?} -> {stationary:?} turned {turned:?} -> {aimed:?}");
        assert!(stationary[1] > stationary[0] + 40. && aimed[0] > aimed[1] + 40.);
        for (first, stable) in [(moved, stationary), (turned, aimed)] {
            assert!(
                first.into_iter().zip(stable).all(|(a, b)| (a - b).abs() <= 2.),
                "{name} first frame {first:?}, settled {stable:?}"
            );
        }
    }
}

#[test]
fn removing_a_point_lamp_clears_direct_and_bounced_light_on_the_first_frame() {
    use genos_scene::{Light, Vec3};

    let (_gpu, mut owner) = open();
    let mut world = super::ground_bounce_scene(0., 0., super::BounceScene::Open);
    world.scene.sky = None;
    add_distant_lamps(&mut world, Vec3::ZERO);
    let first = world.scene.light_len();
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 1., 3.), 0., -0.27);
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_antialias(genos_render::Antialias::Taa);
    for mode in [ViewMode::Direct, ViewMode::Bounce, ViewMode::Full] {
        let view = DebugView { mode, ..DebugView::default() };
        let mut warm = |world: &World| super::wall_rgb(&settled(window, renderer, world, &camera, view));
        world.scene.push_light(Light {
            position: Vec3::new(-0.5, 3., 1.5),
            direction: Vec3::ZERO,
            color: [0.18; 3],
        });
        let dim = warm(&world);
        world.scene.push_light(Light {
            position: Vec3::new(0., 3., 1.5),
            direction: Vec3::ZERO,
            color: [0.6; 3],
        });
        let lit = warm(&world);
        let mut next = |world: &World| {
            super::wall_rgb(&super::PresentedFrame::from_draw(window, renderer, world, &camera))
        };
        world.scene.remove_light(first + 1);
        let removed = next(&world);
        world.scene.remove_light(first);
        let dark = next(&world);
        eprintln!("{mode:?} wall {dim:?} -> {lit:?} -> {removed:?} -> {dark:?}");
        if mode == ViewMode::Bounce {
            assert!(
                lit[0] > lit[1] + 20,
                "no red floor reflection (guard {})",
                genos_render::BOUNCE_IN_COMPOSE
            );
        }
        assert!(lit[0] > dim[0] + 20 && dim[0] > 8);
        let tolerance = 2;
        assert!(
            removed.into_iter().zip(dim).all(|(a, b)| a.abs_diff(b) <= tolerance),
            "{mode:?} first frame {removed:?}, surviving lamp alone {dim:?}"
        );
        assert!(dark.into_iter().all(|c| c <= tolerance), "{mode:?} after removing both {dark:?}");
    }
}

#[test]
fn splitting_a_lamp_preserves_the_light_reflected_onto_a_wall() {
    use genos_scene::{Light, Vec3};
    let (_gpu, mut owner) = open();
    let mut wall = super::wall_bounce(&mut owner);
    let mut measure = |count: u16| {
        let mut world = super::ground_bounce_scene(0., 0., super::BounceScene::Open);
        world.scene.sky = None;
        for _ in 0..count {
            world.scene.push_light(Light {
                position: Vec3::new(0., 3., 1.5),
                direction: Vec3::ZERO,
                color: [0.6 / f32::from(count); 3],
            });
        }
        wall(&world)
    };
    let single = measure(1);
    let split = measure(35);
    eprintln!("wall bounce with one lamp {single:?}, with 35 lamps {split:?}");
    assert!(single[0] > 20 && single[0] < 240);
    assert!(single.into_iter().zip(split).all(|(a, b)| a.abs_diff(b) <= 2));
}

pub(super) fn a_near_lamp_survives_a_crowded_landscape_and_still_casts_shadows() {
    use genos_scene::{Light, Vec3};

    let (_gpu, mut owner) = open();
    let (mut world, mut camera, centre, caster) = panel_scene(false);
    world.scene.lighting.cone.bounce = false;
    world.scene.lighting.cone.sun = false;
    world.scene.lighting.cone.lamp_map_tiles = 0;
    world.scene.light_mut(0).color = [0.; 3];
    for _ in 0..70 {
        world.scene.push_light(Light {
            position: centre + Vec3::new(0., 0., -2.),
            direction: Vec3::ZERO,
            color: [0.1; 3],
        });
    }
    let lamp_index = world.scene.lights().count();
    world.scene.push_light(Light {
        position: centre + Vec3::new(0., 3.6, 3.6),
        direction: Vec3::ZERO,
        color: [2.; 3],
    });
    // Warm the field once. Each change below must show on the first frame.
    let view = DebugView {
        mode: ViewMode::Direct,
        ..DebugView::default()
    };
    let reference = settled(&mut owner.window, &mut owner.device, &world, &camera, view).luma();
    let width = usize::try_from(owner.device.width()).expect("width");
    let mid = reference.len() / 2 + width / 2;
    let row = mid - width / 2..mid + width / 2;
    let mut sample = |world: &World, camera: &Camera| {
        let frame = super::PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, camera);
        let light = frame.luma();
        (light[mid], light[row.clone()].to_vec())
    };
    let blocked = reference[mid];
    let original = world.scene.light(lamp_index).position;
    world.scene.light_mut(lamp_index).position.x += 2.;
    let (shifted, _) = sample(&world, &camera);
    world.scene.light_mut(lamp_index).position = original;
    let (restored, edge) = sample(&world, &camera);
    assert!(shifted > 40. && restored < 6., "lamp moved {shifted}, restored {restored}");
    let change = reference[row.clone()].iter().zip(edge).map(|(a, b)| (a - b).abs()).fold(0., f64::max);
    assert!(change <= 1., "returning lamp changed the shadow edge by {change} luma codes");
    // Promote the panel to the moving tree, then bring it back through the
    // indexed lamp's neighbourhood. Both stale and missed shadows matter.
    for (dx, in_shadow) in [(24.0, false), (-24.0, true)] {
        let genos_render::DrawKind::Mesh { pose, .. } = &mut world.objects[caster].kind else {
            unreachable!("panel is a mesh")
        };
        pose[12] += dx;
        let (center, _) = sample(&world, &camera);
        assert!(if in_shadow { center < 6.0 } else { center > 60.0 }, "moving panel at {dx}, light {center}");
    }
    world.objects[caster].hidden = true;
    let minimum = |line: &[f64]| {
        line[width / 2 - width / 16..=width / 2 + width / 16].iter().copied().fold(f64::MAX, f64::min)
    };
    let (clear, line) = sample(&world, &camera);
    let low = minimum(&line);
    assert!(clear > 60. && blocked < clear * 0.1, "blocked {blocked}, clear {clear} (guard {})", genos_render::LANDSCAPE_SUN);
    assert!(low > clear * 0.9, "dark patch {low}, centre {clear}");
    world.scene.light_mut(lamp_index).color = [0.; 3];
    let (off, _) = sample(&world, &camera);
    world.scene.light_mut(lamp_index).color = [2.; 3];
    let (on, _) = sample(&world, &camera);
    assert!(off < 6. && on > clear * 0.9, "switch off {off}, on {on}, clear {clear}");
    camera.set_pose(centre + Vec3::new(0., 0., 8.), 0., 0.);
    let (_, line) = sample(&world, &camera);
    let moved = minimum(&line);
    assert!(moved > clear * 0.9, "after moving {moved}, before {clear}");

    // The same offscreen panel must block a diagonal ray inside the
    // indexed range (51 m) and beyond it (76 m). Scale power with distance².
    for scale in [10.0, 15.0] {
        let lamp = world.scene.light_mut(lamp_index);
        lamp.position = centre + Vec3::new(0., 3.6 * scale, 3.6 * scale);
        lamp.color = [2. * scale * scale; 3];
        world.objects[caster].hidden = false;
        let (dark, _) = sample(&world, &camera);
        world.objects[caster].hidden = true;
        let (lit, _) = sample(&world, &camera);
        assert!(lit > 60. && dark < lit * 0.1, "lamp scale {scale}, blocked {dark}, clear {lit}");
    }
}

pub(super) fn temporal_aa_stabilises_a_pan_across_thin_ribs() {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
    use genos_scene::Vec3;
    use std::f32::consts::FRAC_1_SQRT_2;

    let (_gpu, mut owner) = open();
    let (mut world, mut camera, centre, _) = panel_scene(false);
    world.scene.light_mut(0).direction = Vec3::new(0., 0., -1.);
    world.scene.lighting.cone.bounce = false;

    // Each dark rib covers about 1.5 pixels, with a light gap of three.
    let mut instances = Vec::new();
    for index in -12_i16..=12 {
        let mut transform = genos_render::identity_pose();
        let x = centre.x + f32::from(index) * 0.087;
        transform[12..15].copy_from_slice(&[x, centre.y, centre.z]);
        instances.push(MeshInstance {
            mesh: 0,
            transform,
            node_name: None,
            skin: None,
        });
    }
    let model = GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![
                    [0., -1., 0.01],
                    [0.03, -1., 0.04],
                    [0.03, 1., 0.04],
                    [0., 1., 0.01],
                ],
                normals: vec![[-FRAC_1_SQRT_2, 0., FRAC_1_SQRT_2]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
                material: Some(0),
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances,
        materials: vec![PbrMaterial {
            metallic: 0.,
            base_color: [0.01, 0.01, 0.01, 1.],
            ..PbrMaterial::default()
        }],
        ..GltfScene::default()
    };
    world.add_landscape_instances(&model).for_each(drop);
    owner.device.set_antialias(genos_render::Antialias::Taa);
    let mut previous = settled(
        &mut owner.window,
        &mut owner.device,
        &world,
        &camera,
        DebugView::default(),
    )
    .luma();
    let width = usize::try_from(owner.device.width()).expect("width");
    let mid = previous.len() / 2 + width / 2;
    let mut jumps = Vec::new();
    let mut contrast = Vec::new();
    // No settling between steps. Pan by one eighth of a pixel each frame.
    for step in 1_i16..=32 {
        let yaw = f32::from(step) * camera.view_tan / (90. * 8.);
        camera.set_pose(centre + Vec3::new(0., 0., 3.), yaw, 0.);
        let current =
            super::PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera)
                .luma();
        for i in mid - 40..mid + 40 {
            jumps.push((current[i] - previous[i]).abs());
            contrast.push((current[i] - current[i + 1]).abs());
        }
        previous = current;
    }
    jumps.sort_by(f64::total_cmp);
    contrast.sort_by(f64::total_cmp);
    let jump = jumps[jumps.len() * 95 / 100];
    let edge = contrast[contrast.len() * 95 / 100];
    eprintln!("rib pan p95 jump {jump}, edge {edge}");
    // The pattern must move and keep visible edges without flashing.
    assert!(
        (5.0..40.0).contains(&jump) && edge > 50.,
        "jump {jump}, edge {edge} (guard temporal_aa)"
    );
}

#[test]
fn a_visible_reserve_lamp_replaces_four_blocked_lamps_without_history() {
    use genos_scene::{Light, Vec3};

    let (_gpu, mut owner) = open();
    let (mut world, camera, centre, caster) = panel_scene(false);
    world.scene.lighting.cone.bounce = false;
    world.scene.lighting.cone.sun = false;
    world.scene.lighting.cone.lamp_map_tiles = 0;
    world.scene.light_mut(0).color = [0.; 3];
    add_distant_lamps(&mut world, centre);
    // At the centre the offscreen panel hides the four strongest lamps.
    // The fifth is farther to the right and has a clear path.
    for x in [-0.15, -0.05, 0.05, 0.15, 2.] {
        world.scene.push_light(Light {
            position: centre + Vec3::new(x, 3.6, 3.6),
            direction: Vec3::ZERO,
            color: [2.; 3],
        });
    }
    let reserve = world.scene.lights().count() - 1;
    let view = DebugView {
        mode: ViewMode::Direct,
        ..DebugView::default()
    };
    let reference = settled(&mut owner.window, &mut owner.device, &world, &camera, view).luma();
    let mid = reference.len() / 2 + usize::try_from(owner.device.width()).expect("width") / 2;
    let mut sample = |world: &World| {
        super::PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera).luma()[mid]
    };
    assert!(reference[mid] > 40., "only the fifth lamp is visible, got {} (guard {})", reference[mid], genos_render::LANDSCAPE_SUN);
    world.scene.light_mut(reserve).color = [0.; 3];
    assert!(sample(&world) < 6., "the destroyed reserve lamp must disappear immediately (guard {})", genos_render::LANDSCAPE_SUN);
    world.objects[caster].hidden = true;
    assert!(sample(&world) > 60., "removing the blocker must reveal the four lamps immediately");
    world.objects[caster].hidden = false;
    assert!(sample(&world) < 6., "restoring the blocker must close all four paths");
}

#[test]
fn beam_bounce_follows_the_floor_hit_and_clears_on_the_next_picture() {
    use genos_render::foliage::{Plant, PlantMesh};
    use genos_scene::{Light, Scene, Vec3};
    let (_gpu, mut owner) = open();
    let mut world = super::ground_bounce_scene(0., 0., super::BounceScene::Open);
    world.scene.sky = None;
    // Put the local beam beyond the first 32 entries in the cluster.
    for i in 0..34_u16 {
        let id = world.scene.light_len();
        world.scene.push_light(Light {
            position: Vec3::new(50. + f32::from(i), 3., 2.),
            direction: Vec3::ZERO,
            color: [0.5; 3],
        });
        assert!(world.scene.aim_spotlight(id, -Vec3::Y, 15., 10.));
    }
    let id = world.scene.light_len();
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 1., 3.), 0., -0.27);
    let [a, b, c, d] = panel(0., 0.5, 0., 0.5);
    world.add_terrain_plants(
        PlantMesh {
            vertices: vec![a, c, b, a, d, c],
            normals: vec![[0., 0., -1.]; 6],
            colors: vec![[0.02, 0.8, 0.02]; 6],
        },
        &[Plant {
            root: camera.position + Vec3::Z * 0.25,
            height: 2.,
            yaw: 0.,
        }],
    ).expect("green reflector behind the camera");
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_antialias(genos_render::Antialias::Taa);
    for mode in [ViewMode::Bounce, ViewMode::Full] {
        let view = DebugView { mode, ..DebugView::default() };
        let dark = super::wall_rgb(&settled(window, renderer, &world, &camera, view));
        for (label, aim) in ["flashlight", "headlight"].into_iter().zip([Scene::aim_spotlight, Scene::aim_headlight]) {
            world.scene.push_light(Light {
                position: Vec3::new(0., 2., 1.3),
                direction: Vec3::ZERO,
                color: [0.7; 3],
            });
            let mut read = |world: &World| {
                let frame = super::PresentedFrame::from_draw(window, renderer, world, &camera);
                super::wall_rgb(&frame)
            };
            assert!(aim(&mut world.scene, id, -Vec3::Y, 18., 10.));
            let on = read(&world);
            for _ in 0..8 {
                read(&world);
            }
            let lit = read(&world);
            world.moving_occluders.push(genos_render::MovingOccluder {
                pose: genos_scene::Mat4::from_translation(Vec3::new(0., 1., 1.3)).cols,
                half: [0.7, 0.1, 0.7],
                cylinder: false,
            });
            let blocked = read(&world);
            world.moving_occluders.clear();
            let clear = read(&world);
            assert!(aim(&mut world.scene, id, Vec3::Z, 18., 10.));
            let behind = read(&world);
            for _ in 0..8 {
                read(&world);
            }
            let held_behind = read(&world);
            world.moving_occluders.push(genos_render::MovingOccluder {
                pose: genos_scene::Mat4::from_translation(Vec3::new(0., 2., 2.3)).cols,
                half: [1., 1., 0.1],
                cylinder: false,
            });
            let covered = read(&world);
            world.moving_occluders.clear();
            let revealed = read(&world);
            assert!(aim(&mut world.scene, id, Vec3::Y, 18., 10.));
            let away = read(&world);
            assert!(aim(&mut world.scene, id, -Vec3::Y, 18., 10.));
            let back = read(&world);
            world.scene.light_mut(id).color = [0.; 3];
            let off = read(&world);
            world.scene.light_mut(id).color = [0.7; 3];
            let again = read(&world);
            world.scene.remove_light(id);
            let gone = read(&world);
            let later = read(&world);
            eprintln!("{label} {mode:?} dark {dark:?}, on {on:?}, held {lit:?}, blocked {blocked:?}, clear {clear:?}, \
                behind {behind:?} held {held_behind:?}, covered {covered:?}, revealed {revealed:?}, \
                away {away:?}, back {back:?}, off {off:?}, again {again:?}, destroyed {gone:?} then {later:?}");
            assert!(lit[0] > dark[0] + 15, "missing floor bounce (guard {})", genos_render::BOUNCE_IN_COMPOSE);
            let [red, green, blue] = held_behind;
            assert!(
                green > red.max(blue).max(dark[1]) + 10,
                "{label} {mode:?} lost the offscreen green bounce (guard {})",
                genos_render::BOUNCE_IN_COMPOSE
            );
            for first in [behind, revealed] {
                assert!(
                    first.into_iter().zip(held_behind).all(|(a, b)| a.abs_diff(b) <= 2),
                    "{label} {mode:?} offscreen bounce {first:?}, held {held_behind:?}"
                );
            }
            if mode == ViewMode::Bounce {
                assert!(lit[0] > lit[1] + 10 && blocked[0].abs_diff(dark[0]) <= 2, "{label} leaked through blocker");
            }
            for first in [on, back, clear, again] {
                assert!(first[0].abs_diff(lit[0]) <= 2, "{label} took more than one frame to brighten");
            }
            for sample in [covered, away, off, gone, later] {
                assert!(sample.into_iter().zip(dark).all(|(a, b)| a.abs_diff(b) <= 2), "{label} left a glow");
            }
        }
    }
}
