use super::*;
use std::fs;

fn meadow(case: &str, paint: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-flora-{case}-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    let source = Path::new("meadow.scene");
    fs::write(
        dir.join(source),
        "name meadow\nkind terrain\nterrain flat.terrain\ncheckpoint hill 32 2 32 yaw 0\ncheck hill mean 1\nterrain-grass paint.json\n",
    )?;
    fs::write(dir.join("paint.json"), paint)?;
    Ok(dir)
}

#[test]
fn reshape_zone_and_reopen() -> Result<(), Box<dyn std::error::Error>> {
    let dir = meadow("ui", r#"{"strokes":[]}"#)?;
    let source = Path::new("meadow.scene");
    let open = || LiveScene::open_game(&dir, source, &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    let pic = Picture::looking(
        Vec3::new(32., 40., 32.),
        Vec3::new(0., -1., -0.01),
        1280.,
        720.,
        0.6,
        0.,
    );
    let mut input = |brush: &mut Brush, x, y, left, right| {
        let mut p = EditorInput {
            x,
            y,
            buttons: [left, right, false],
            ..Default::default()
        };
        brush.update(&mut live, &mut p, pic, true);
        brush.overlay(&mut vec![], &mut vec![], [1280., 720.]);
    };
    macro_rules! click {
        ($x:expr,$y:expr) => {{
            input(&mut brush, $x, $y, true, false);
            input(&mut brush, $x, $y, false, false);
        }};
    }
    brush.toggle();
    input(&mut brush, 0., 0., false, false);
    click!(100., 128.);
    for (x, y) in [(500., 250.), (800., 250.), (800., 480.), (500., 480.)] {
        click!(x, y);
    }
    let original = brush.draft.polygon.clone();
    assert_eq!(original.len(), 4, "{}", brush.note);
    input(&mut brush, 650., 250., true, false);
    input(&mut brush, 650., 215., true, false);
    input(&mut brush, 650., 215., false, false);
    let moved = brush.draft.polygon.clone();
    assert_ne!(moved[0], original[0]);
    assert_ne!(moved[1], original[1]);
    assert_eq!(&moved[2..], &original[2..]);
    for (offset, n) in [(20., 5), (58., 4)] {
        input(&mut brush, 650., 215., false, true);
        input(&mut brush, 650., 215., false, false);
        assert!(brush.boundary.popup.is_some());
        click!(700., 215. + offset);
        assert_eq!(brush.draft.polygon.len(), n);
    }
    assert_eq!(brush.draft.polygon, moved);
    click!(185., 397.);
    click!(345., 469.);
    click!(300., 596.);
    assert_eq!(brush.note, "Saved to scene");
    let reopened = open()?;
    let g = reopened.terrain_grass().unwrap();
    assert_eq!(g.polygon(0).unwrap(), moved.as_slice());
    assert_eq!(g.scales(0)[1], [1., 1.1]);
    assert_eq!(g.mix(0)[0], g.mix(0)[1]);

    // Start another polygon from the selected zone's mix.
    click!(110., 532.);
    for (x, y) in [(860., 210.), (980., 210.), (960., 330.)] {
        click!(x, y);
    }
    click!(170., 596.);
    click!(300., 532.); // Delete zone
    click!(300., 532.); // Same position cancels an accidental double-click.
    click!(300., 596.);
    let both = open()?;
    let pair = both.terrain_grass().unwrap();
    assert_eq!(pair.strokes().len(), 2);
    assert_eq!(pair.mix(0), pair.mix(1));
    assert_eq!(pair.scales(0), pair.scales(1));
    assert_eq!(pair.polygon(1).unwrap().len(), 3);

    click!(300., 532.);
    click!(105., 532.); // Yes, delete zone
    click!(300., 590.);
    assert_eq!(open()?.terrain_grass().unwrap().to_json(), g.to_json());
    click!(65., 590.); // Undo and save the restored paint.
    click!(300., 590.);
    assert_eq!(open()?.terrain_grass().unwrap().to_json(), pair.to_json());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn browse_overlapping_zones_from_altitude_and_save_an_underlying_zone(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-flora-list-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    fs::write(dir.join("list.scene"), "name list\nkind terrain\nterrain flat.terrain\nterrain-spacing 10\ncheckpoint hill 512 500 512 yaw 0\ncheck hill mean 1\nterrain-grass paint.json\n")?;
    let strokes = (1..=10)
        .map(|i| {
            Stroke {
                center: [512., 512.],
                radius: 20.,
                density: i,
                seed: i,
                width: 0.01,
                length: [0.2, 0.3],
            }
            .to_json()
        })
        .collect();
    fs::write(
        dir.join("paint.json"),
        genos_json::encode(&object([("strokes", array(strokes))])),
    )?;
    let open = || LiveScene::open_game(&dir, Path::new("list.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    let pic = Picture::looking(
        Vec3::new(512., 500., 512.),
        Vec3::new(0., -1., -0.01),
        1280.,
        720.,
        0.6,
        0.,
    );
    let mut click = |brush: &mut Brush, x, y, shift| {
        for down in [true, false] {
            let mut p = EditorInput {
                x,
                y,
                shift,
                buttons: [down, false, false],
                ..Default::default()
            };
            brush.update(&mut live, &mut p, pic, true);
            brush.overlay(&mut vec![], &mut vec![], [1280., 720.]);
        }
        brush.take_frame(&live, pic)
    };
    brush.toggle();
    click(&mut brush, 640., 360., true);
    assert!(brush.panel.point.is_some());
    click(&mut brush, 320., 480., false);
    let eye = click(&mut brush, 330., 202., false).ok_or("missing frame")?;
    assert!(eye.y > 20. && eye.y < 100.);
    click(&mut brush, 180., 124., false);
    click(&mut brush, 640., 360., true);
    click(&mut brush, 300., 596., false);
    let reopened = open()?;
    let paint = reopened.terrain_grass().unwrap().strokes();
    assert_eq!(
        paint.iter().map(|s| s.density).collect::<Vec<_>>(),
        [1, 3, 3, 4, 5, 6, 7, 8, 9, 10]
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn stamp_a_template_then_raise_and_edit_its_first_zone() -> Result<(), Box<dyn std::error::Error>> {
    let dir = meadow(
        "template",
        r#"{
        "terrains":{
            "soil":{"ground":"dirt","coverage":0},
            "lawn":{"ground":"grass","mix":[{"mesh":"grass:1","weight":1}]}
        },
        "templates":{"park":[
            {"terrain":"soil","weight":1,"clump":[3,5]},
            {"terrain":"lawn","weight":4,"clump":[4,8]}
        ]},
        "strokes":[]
    }"#,
    )?;
    let open = || LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    brush.toggle();
    {
        let mut click = controls(&mut brush, &mut live);
        click(0., 0.);
        click(280., 128.); // Paint brush
        click(75., 196.); // Template
        click(620., 360.);
        click(640., 360.);
    }
    let original = live.terrain_grass().unwrap().strokes();
    let (first, second) = (original[0].seed, original[1].seed);
    assert_ne!(first, second);
    let mut click = controls(&mut brush, &mut live);
    click(310., 85.); // Back
    click(620., 360.);
    click(350., 230.); // Local seed
    click(350., 270.); // Local patch size
    click(214., 375.); // Shared weight
    click(350., 410.); // Shared minimum
    click(320., 375.); // Edit soil
    click(350., 155.); // 1% coverage
    click(280., 197.); // Browse
    click(450., 165.); // Grass bundle 1
    click(180., 430.); // Weight 2
    click(90., 500.); // Back to template
    click(90., 500.); // Bring to front
    click(300., 596.); // Save
    let reopened = open()?;
    let g = reopened.terrain_grass().unwrap();
    assert_eq!(g.strokes().len(), 2);
    assert_eq!([g.template(0), g.template(1)], [Some("park"); 2]);
    assert_eq!([g.strokes()[0].seed, g.strokes()[1].seed], [second, first.wrapping_add(1)]);
    assert_eq!([g.patch_scale(0), g.patch_scale(1)], [1., 1.1]);
    assert_eq!(g.template_rows("park").next(), Some(("soil", 2, [4., 5.])));
    let soil = g.terrain_definition("soil").unwrap();
    assert_eq!(soil.get("coverage").and_then(Value::as_f64), Some(0.01));
    assert_eq!(
        genos_foliage::grass::parse_mix(soil)?,
        [("grass:0".into(), 2)]
    );
    click(65., 590.);
    click(300., 596.);
    let undone = open()?;
    let g = undone.terrain_grass().unwrap();
    assert_eq!(g.template_rows("park").next(), Some(("soil", 1, [3., 5.])));
    assert!(g.strokes()[0].center[0] < g.strokes()[1].center[0]);
    fs::remove_dir_all(dir)?;
    Ok(())
}

fn controls<'a>(brush: &'a mut Brush, live: &'a mut LiveScene) -> impl FnMut(f32, f32) + 'a {
    let pic = Picture::looking(
        Vec3::new(32., 40., 32.),
        Vec3::new(0., -1., -0.01),
        1280.,
        720.,
        0.6,
        0.,
    );
    move |x, y| {
        for down in [true, false] {
            let mut input = EditorInput {
                x,
                y,
                buttons: [down, false, false],
                ..Default::default()
            };
            brush.update(live, &mut input, pic, true);
            brush.overlay(&mut vec![], &mut vec![], [1280., 720.]);
        }
    }
}

#[test]
fn create_a_reusable_group_from_a_local_zone() -> Result<(), Box<dyn std::error::Error>> {
    let dir = meadow("make-template", r#"{"strokes":[]}"#)?;
    let open = || LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    brush.toggle();
    let mut click = controls(&mut brush, &mut live);
    click(0., 0.);
    click(280., 128.);
    click(620., 360.);
    click(310., 85.);
    click(620., 360.);
    click(250., 500.); // Make template
    click(250., 500.); // Add bare soil
    click(300., 596.);
    let scene = open()?;
    let saved = scene.terrain_grass().unwrap();
    let name = saved.template(0).ok_or("missing group")?;
    assert_eq!(saved.template_rows(name).count(), 2);
    let layers = saved.terrain_layers(0);
    assert_eq!(layers[1].ground, genos_foliage::grass::Ground::Dirt);
    assert_eq!(layers[1].coverage.to_bits(), 0);
    assert!(!saved.mix(0).is_empty());
    fs::remove_dir_all(dir)?;
    Ok(())
}

fn interact(brush: &mut Brush, live: &mut LiveScene, x: f32, y: f32, text: &str) {
    for down in [false, true, false] {
        let p = EditorInput {
            x,
            y,
            buttons: [down, false, false],
            ..Default::default()
        };
        brush.studio_input(live, &p, true);
        brush.studio_overlay([1280., 720.]);
    }
    if !text.is_empty() {
        let keys = text
            .chars()
            .map(EditorKey::Char)
            .chain([EditorKey::Enter])
            .collect();
        brush.studio_input(
            live,
            &EditorInput {
                keys,
                ..Default::default()
            },
            true,
        );
        brush.studio_overlay([1280., 720.]);
    }
}

#[test]
fn studio_saves_a_named_group_before_placing_any_zones() -> Result<(), Box<dyn std::error::Error>> {
    let dir = meadow("studio", r#"{"strokes":[]}"#)?;
    let open = || LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    brush.open_studio(&live)?;
    assert!(brush.in_studio());
    interact(&mut brush, &mut live, 100., 686., "Bank");
    assert!(brush.studio_view().is_some());
    interact(&mut brush, &mut live, 1100., 159., ""); // Material list
    interact(&mut brush, &mut live, 1100., 463., "River clay");
    interact(&mut brush, &mut live, 1100., 510., "712E0A");
    interact(&mut brush, &mut live, 1100., 590., "2.25");
    interact(&mut brush, &mut live, 100., 326., "North meadow");
    interact(&mut brush, &mut live, 1070., 439., "23");
    interact(&mut brush, &mut live, 1249., 479., "");
    interact(&mut brush, &mut live, 1070., 554., "65");
    interact(&mut brush, &mut live, 1070., 591., "175");
    interact(&mut brush, &mut live, 1225., 109., "Harbour verge");
    assert!(live
        .terrain_grass()
        .unwrap()
        .template_names()
        .next()
        .is_none());
    assert_eq!(
        fs::read_to_string(dir.join("paint.json"))?,
        r#"{"strokes":[]}"#
    );
    interact(&mut brush, &mut live, 1022., 30., "");
    let saved = open()?;
    let grass = saved.terrain_grass().unwrap();
    assert!(grass.strokes().is_empty());
    assert_eq!(
        grass.template_rows("Harbour verge").next(),
        Some(("Bank", 23, [3.5, 8.]))
    );
    interact(&mut brush, &mut live, 100., 686., "Sand");
    for (x, y) in [
        (100., 126.),  // Return to Harbour verge
        (1030., 396.), // Add terrain
        (625., 195.),  // Sand
        (1220., 74.),  // Edges
        (1100., 300.), // Towards Bank
        (1200., 516.), // Blend
        (1212., 582.), // Dirty
        (1170., 30.),  // Save and place
    ] {
        interact(&mut brush, &mut live, x, y, "");
    }
    assert!(!brush.in_studio());
    {
        let mut click = controls(&mut brush, &mut live);
        for (x, y) in [(525., 250.), (770., 250.), (770., 430.), (525., 430.)] {
            click(x, y);
        }
        click(300., 596.);
    }
    let saved = open()?;
    let grass = saved.terrain_grass().unwrap();
    assert_eq!(grass.template(0), Some("Harbour verge"));
    let (name, material) = grass.materials().next().ok_or("missing saved material")?;
    assert_eq!(name, "River clay");
    assert_eq!(material.low, [113, 46, 10]);
    assert_eq!(material.scale.to_bits(), 2.25f32.to_bits());
    assert_eq!(
        grass.template_regions("Harbour verge").next(),
        Some((0.65, 175.))
    );
    assert_eq!(
        grass.terrain_layers(0)[0].ground,
        genos_foliage::grass::Ground::Custom(material)
    );
    let layers = grass.terrain_layers(0);
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].edge(1), genos_foliage::grass::Edge::default());
    let custom = layers[1].edge(0);
    assert_eq!(custom.pattern, genos_foliage::grass::EdgePattern::Dirty);
    assert!((custom.blend - 0.80).abs() < 0.01);
    assert!(grass.polygon(0).is_some());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn studio_clock_moves_both_lights_without_editing_the_map() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = meadow(
        "clock",
        r#"{
        "terrains":{"Turf":{"ground":"grass","coverage":1,"mix":[{"mesh":"grass:0","weight":1}]}},
        "strokes":[]
    }"#,
    )?;
    let mut live = LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir)?;
    let original = live.scene().clone();
    let mut brush = Brush::new(false, &dir, &live)?;
    brush.open_studio(&live)?;
    let mut camera = genos_scene::Camera::new(0., 0., 0.);
    camera.set_pose(Vec3::new(2., 3., 4.), 0.1, -0.4);
    camera.view_tan = 0.16;
    brush.studio_preview(Some(camera.clone()), Some(8.), false)?;
    let (world, view) = brush.studio_view().unwrap();
    assert_eq!(view.position, camera.position);
    assert_eq!(view.view_tan.to_bits(), camera.view_tan.to_bits());
    assert!(world.scene.light(0).direction.x < 0.);
    let planted = world.objects.len();
    let mut click = |brush: &mut Brush, x, y| {
        for down in [true, false] {
            brush.studio_overlay([1280., 720.]);
            brush.studio_input(
                &mut live,
                &EditorInput {
                    x,
                    y,
                    buttons: [down, false, false],
                    ..Default::default()
                },
                true,
            );
        }
    };
    click(&mut brush, 775., 615.);
    let (world, _) = brush.studio_view().unwrap();
    assert_eq!(world.objects.len(), planted);
    let afternoon = world.scene.light(0).clone();
    assert!(afternoon.direction.x > 0. && afternoon.color[0] > afternoon.color[2]);
    click(&mut brush, 556., 80.);
    let (ground, _) = brush.studio_view().unwrap();
    assert!(ground.objects.len() < planted);
    assert_eq!(ground.scene.light(0), &afternoon);
    brush.studio_preview(None, Some(0.), true)?;
    assert!(brush.studio_overlay([1280., 720.]).unwrap().is_empty());
    let moon = brush.studio_view().unwrap().0.scene.light(0);
    assert!(moon.color[0] < moon.color[2] && moon.color[2] < afternoon.color[2]);
    assert_eq!(live.scene(), &original);
    fs::remove_dir_all(dir)?;
    Ok(())
}

fn planted_meadow(case: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dir = meadow(
        case,
        r#"{
        "terrains":{
            "lawn":{"ground":"grass","mix":[{"mesh":"grass:1","weight":1}]},
            "scrub":{"ground":"dirt","coverage":1,"mix":[{"mesh":"shrub.glb","weight":2}]}
        },
        "templates":{
            "Park":[{"terrain":"lawn","weight":1,"clump":[4,8]}],
            "Wild shrubs":[{"terrain":"scrub","weight":1,"clump":[4,8]}]
        },
        "exclusions":[{"source":"path","clearance":0.5,"polygon":[[50,0],[52,0],[52,80],[50,80]]}],
        "strokes":[
            {"template":"Park","center":[32,32],"radius":16,
             "density":100,"length":[0.3,0.5],"width":0.025,"seed":5},
            {"template":"Wild shrubs","polygon":[[21,21],[45,21],[45,45],[21,45]],
             "density":100,"length":[0.6,1],"width":0.025,"seed":6,
             "plants":[[32,0,32,1,0.5,0.5]]}
        ]
    }"#,
    )?;
    // One upright triangle, with positions and normals in the embedded glTF buffer.
    fs::write(
        dir.join("shrub.glb"),
        r#"{"asset":{"version":"2.0"},"nodes":[{"mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1}}]}],
            "buffers":[{"byteLength":72,"uri":"data:application/octet-stream;base64,AACAvwAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAAAAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/"}],
            "bufferViews":[{"buffer":0,"byteLength":72}],
            "accessors":[
                {"bufferView":0,"componentType":5126,"type":"VEC3","count":3},
                {"bufferView":0,"byteOffset":36,"componentType":5126,"type":"VEC3","count":3}
            ]}"#,
    )?;
    Ok(dir)
}

#[test]
fn pick_a_plant_layer_and_tune_its_group_in_studio() -> Result<(), Box<dyn std::error::Error>> {
    let dir = planted_meadow("layers")?;
    let open = || LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    {
        brush.toggle();
        let mut click = controls(&mut brush, &mut live);
        click(640., 360.);
        click(100., 236.); // Ground under the shrubs
    }
    assert_eq!(brush.draft.id, Some(0), "{}", brush.note);
    {
        let mut click = controls(&mut brush, &mut live);
        click(340., 85.);
        click(100., 202.); // Plant layer
        click(350., 230.); // Local seed
        click(300., 596.); // Save and keep the sites
    }
    assert_eq!(brush.draft.id, Some(1), "{}", brush.note);
    let placed = open()?;
    let field = placed.terrain_grass().unwrap();
    assert_eq!(field.strokes()[1].seed, 7);
    assert_eq!(field.planted_instances()[0].height, 1.);
    {
        let mut click = controls(&mut brush, &mut live);
        click(340., 85.);
        click(330., 202.); // Studio for Wild shrubs
    }
    assert!(brush.in_studio(), "{}", brush.note);
    assert!(brush.studio_view().is_some());
    interact(&mut brush, &mut live, 1070., 635., ""); // Edit plant palette
    interact(&mut brush, &mut live, 1070., 235., "0"); // Hide all sites
    interact(&mut brush, &mut live, 1022., 30., "");
    let hidden = open()?;
    let field = hidden.terrain_grass().unwrap();
    assert!(field.planted_instances().is_empty());
    assert!(field.is_plant_layer(1));
    interact(&mut brush, &mut live, 1070., 235., "100");
    interact(&mut brush, &mut live, 1070., 515., "8");
    interact(&mut brush, &mut live, 1070., 592., "3");
    interact(&mut brush, &mut live, 1022., 30., ""); // Save
    let reopened = open()?;
    let g = reopened.terrain_grass().unwrap();
    assert_eq!(g.template(0), Some("Park"));
    assert_eq!(g.template(1), Some("Wild shrubs"));
    assert_eq!(g.planted_instances()[0].height, 2.);
    assert_eq!(g.planted_instances()[0].root, Vec3::new(32., 0., 32.));
    assert_eq!(
        genos_foliage::grass::parse_mix(g.terrain_definition("scrub").unwrap())?,
        [("shrub.glb".into(), 8)]
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn expand_a_bed_then_draw_another_from_studio() -> Result<(), Box<dyn std::error::Error>> {
    let dir = planted_meadow("expand")?;
    let open = || LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    brush.toggle();
    brush.select(live.terrain_grass().unwrap(), 1);
    brush.draft.polygon[1][0] = 64.;
    brush.draft.polygon[2][0] = 64.;
    brush.apply(&mut live)?;
    let field = live.terrain_grass().unwrap();
    let full = field.planted_instances();
    assert!(full.len() > 40, "only {} roots", full.len());
    assert_eq!(full[0].root, Vec3::new(32., 0., 32.));
    for plant in &full[1..] {
        let x = plant.root.x;
        assert!(x > 45. && x <= 64.);
        assert!(x < 48.5 || x > 53.5, "brush over path at {x}");
    }
    brush.draft.stroke.density = 40;
    brush.apply(&mut live)?;
    let thin = live.terrain_grass().unwrap().planted_instances();
    assert!(!thin.is_empty() && thin.len() < full.len());
    assert!(thin.iter().all(|v| full.contains(v)));
    brush.undo_last(&mut live)?;
    assert_eq!(live.terrain_grass().unwrap().planted_instances(), full);
    brush.select(live.terrain_grass().unwrap(), 1);
    brush.open_studio(&live)?;
    interact(&mut brush, &mut live, 1180., 27., ""); // Place group
    assert!(!brush.in_studio());
    {
        let mut click = controls(&mut brush, &mut live);
        click(450., 245.);
        click(620., 245.);
        click(620., 495.);
        click(450., 495.);
        click(300., 596.); // Save scene
    }
    let saved = open()?;
    let g = saved.terrain_grass().unwrap();
    assert_eq!(g.template(2), Some("Wild shrubs"), "{}", brush.note);
    assert!(g.is_plant_layer(2));
    assert_ne!(g.strokes()[1].seed, g.strokes()[2].seed);
    assert_eq!(g.strokes()[2].seed, live.terrain_grass().unwrap().strokes()[2].seed);
    assert!(g.planted_instances().len() > full.len());
    assert_eq!(g.template(0), Some("Park"));
    assert_eq!(g.planted_instances(), live.terrain_grass().unwrap().planted_instances());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn preview_while_dragging_then_thin_cancel_and_apply() -> Result<(), Box<dyn std::error::Error>> {
    let dir = planted_meadow("live")?;
    let mut live = LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir)?;
    let mut brush = Brush::new(false, &dir, &live)?;
    brush.toggle();
    brush.select(live.terrain_grass().unwrap(), 1);
    let extent = |live: &LiveScene| {
        live.world().objects.iter()
            .filter(|o| !o.hidden && o.bounds.half[1] == 0.5)
            .map(|o| o.bounds.center[0] + o.bounds.half[0])
            .fold(0., f32::max)
    };
    let pic = Picture::looking(
        Vec3::new(32., 40., 32.), Vec3::new(0., -1., -0.01), 1280., 720., 0.6, 0.,
    );
    let drag = |brush: &mut Brush, live: &mut LiveScene, x, y, down| {
        let mut input = EditorInput {
            x, y, buttons: [down, false, false], ..Default::default()
        };
        brush.update(live, &mut input, pic, true);
        brush.overlay(&mut vec![], &mut vec![], [1280., 720.]);
    };
    let original = extent(&live);
    assert!((32. ..34.).contains(&original));
    for cancel in [true, false] {
        drag(&mut brush, &mut live, 835., 360., false);
        drag(&mut brush, &mut live, 835., 360., true);
        drag(&mut brush, &mut live, 980., 360., true);
        let midway = extent(&live);
        assert!(midway > 45., "{midway} {:?} {}", brush.draft.polygon, brush.note);
        drag(&mut brush, &mut live, 1100., 360., true);
        let full = extent(&live);
        assert!(full > midway);
        drag(&mut brush, &mut live, 1100., 360., false);
        // A single held drag crosses the track and leaves the panel.
        let outline = brush.draft.polygon.clone();
        drag(&mut brush, &mut live, 354., 198., true);
        drag(&mut brush, &mut live, 264., 198., true);
        assert_eq!(brush.draft.stroke.density, 51);
        drag(&mut brush, &mut live, 0., 260., true);
        assert_eq!(brush.draft.stroke.density, 1);
        assert!(extent(&live) < full);
        drag(&mut brush, &mut live, 800., 360., true);
        assert_eq!(brush.draft.stroke.density, 100);
        assert_eq!(extent(&live), full);
        drag(&mut brush, &mut live, 176., 198., true);
        assert!(extent(&live) < full);
        drag(&mut brush, &mut live, 176., 198., false);
        assert_eq!(brush.draft.polygon, outline);
        assert_eq!(brush.draft.stroke.density, 2);
        let thin = extent(&live);
        assert!(thin < full);
        assert_eq!(live.terrain_grass().unwrap().planted_instances().len(), 1);
        if cancel {
            controls(&mut brush, &mut live)(320., 85.);
            assert_eq!(extent(&live), original);
        } else {
            controls(&mut brush, &mut live)(155., 597.);
            assert!(!brush.dirty, "{}", brush.note);
            assert_eq!(extent(&live), thin);
            controls(&mut brush, &mut live)(300., 596.);
            let saved = LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir)?;
            assert_eq!(saved.terrain_grass().unwrap().strokes()[1].density, 2);
            assert_eq!(extent(&saved), thin);
        }
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn rock_sliders_replant_only_the_selected_bed_and_survive_save(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = planted_meadow("rock")?;
    let paint = dir.join("paint.json");
    let settings =
        r#""formation":{"gap":0.1,"exposure":0.35,"clumping":0.2,"slope":0.7,"diameter":2},"#;
    let doc = fs::read_to_string(&paint)?
        .replace("Wild shrubs", "Cliff rock")
        .replace(r#""coverage":1"#, &format!(r#"{settings}"coverage":1"#));
    fs::write(&paint, doc)?;
    let open = || LiveScene::open_game(&dir, Path::new("meadow.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    brush.toggle();
    controls(&mut brush, &mut live)(640., 360.);
    controls(&mut brush, &mut live)(100., 202.);
    {
        let mut click = controls(&mut brush, &mut live);
        click(174., 270.); // gap
        click(350., 306.); // exposure
        click(308., 342.); // clumping
        click(219., 378.); // slope
        click(300., 596.);
    }
    let saved = open()?;
    let field = saved.terrain_grass().unwrap();
    let dense = field.planted_instances();
    let f = field
        .zone_formation(1)
        .ok_or("rock settings missing after save")?;
    assert!(dense.len() > 100, "{} / {}", dense.len(), brush.note);
    assert!(
        f.gap < 0.01 && f.exposure > 0.9 && f.clumping > 0.7 && f.slope < 0.3,
        "{f:?}"
    );
    assert_eq!(field.rock_formation("Cliff rock").unwrap().gap, 0.1);
    assert_eq!(field.template(0), Some("Park"));
    let mut brush = Brush::new(false, &dir, &saved)?;
    brush.toggle();
    let mut live = saved;
    controls(&mut brush, &mut live)(640., 360.);
    controls(&mut brush, &mut live)(100., 202.);
    controls(&mut brush, &mut live)(350., 270.);
    let (zone, _) = brush.plant_preview.prepare(&live, &brush.draft)?;
    let field = live.terrain_grass().unwrap();
    let preview = field.preview_plants(Some(1), zone)?;
    assert!(!preview.is_empty() && preview.len() < dense.len() / 2);
    assert_eq!(field.planted_instances(), dense);
    brush.apply(&mut live)?;
    assert_eq!(live.terrain_grass().unwrap().planted_instances(), preview);
    fs::remove_dir_all(dir)?;
    Ok(())
}
