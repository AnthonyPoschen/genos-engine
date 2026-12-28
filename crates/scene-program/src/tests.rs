use super::{check_summary, gltf_bytes_absent, gltf_scene, px, skip_line};
use genos_render::ViewMode;
use genos_scene_lib::{Check, Entry, Kind};
use genos_ui::Paint;

#[test]
fn a_missing_gltf_is_skipped_and_a_bad_scene_is_not() {
    let entries = vec![Entry {
        name: "sponza".into(),
        review: String::new(),
        kind: Kind::Gltf {
            path: "assets/built/sponza/sponza.gltf".into(),
            sun: None,
            sky: None,
            lamps: Vec::new(),
        },
        checkpoints: Vec::new(),
        check: Check {
            checkpoint: "atrium".into(),
            min_mean: 8.0,
        },
        hdr: Vec::new(),
        atmosphere_per_km: 0.,
        clouds: [0., 0., 1200., 0.],
        climate: None,
        path: None,
        saved: genos_scene::saved::SavedObjects::default(),
        water: genos_scene::water::Water::new(),
        overrides: genos_scene::saved::Overrides::default(),
    }];
    assert!(gltf_scene(&entries, "sponza"));
    assert!(!gltf_scene(&entries, "room"));
    let pointer = "assets/built/sponza/sponza.gltf is a Git LFS pointer; the asset bytes are not in this checkout";
    assert!(gltf_bytes_absent(pointer));
    assert!(gltf_bytes_absent(
        "file not found: assets/built/sponza/sponza.gltf"
    ));
    assert!(!gltf_bytes_absent("sponza.gltf: unrecognized asset"));
    let line = skip_line("sponza", pointer);
    assert!(line.contains("not a pass"));
    let summary = check_summary(&["camera".into(), "hell".into()], &["sponza".into()], &[]);
    assert_eq!(summary, "2 passed, 1 skipped, 0 failed (skipped sponza)");
    assert!(!summary.contains("sponza passed"));
}

#[test]
fn eye_and_look_place_the_camera() {
    let mut opts = super::Options {
        scene: genos_scene_lib::DEFAULT_SCENE.into(),
        checkpoint: None,
        eye: Some([1.0, 2.0, 3.0]),
        look: Some([1.0, 2.0, 1.0]),
        preset: None,
        gpu_times: None,
        script: None,
        lighting_debug: false,
        unfilled: false,
        full_effort: false,
        denoise_launch: None,
        denoise_screen: None,
        headless: true,
        display: None,
        frames: None,
        ui: false,
        out: std::path::PathBuf::from("genos-debug"),
        out_set: false,
        scene_set: false,
        session: None,
        size: (320, 180),
        check: false,
        mcp_port: None,
        block_ms: None,
        close_early: false,
        fog_cli: genos_scene::FogCli::default(),
        fog_env: genos_scene::FogEnv::default(),
        particle_cli: genos_scene::ParticleCli::default(),
        particle_env: genos_scene::ParticleEnv::default(),
    };
    let mut camera = genos_scene::Camera::opening();
    super::place_camera(&opts, &mut camera).unwrap();
    assert!((camera.position.x - 1.0).abs() < 1.0e-5);
    assert!((camera.position.y - 2.0).abs() < 1.0e-5);
    assert!((camera.position.z - 3.0).abs() < 1.0e-5);
    // Target is 2 m down -Z from the eye. Yaw 0 looks down -Z.
    assert!(camera.yaw.abs() < 1.0e-4, "yaw {}", camera.yaw);
    assert!(camera.pitch.abs() < 1.0e-4, "pitch {}", camera.pitch);
    opts.look = None;
    camera.set_pose(genos_scene::Vec3::new(0.0, 0.0, 0.0), 0.4, -0.2);
    super::place_camera(&opts, &mut camera).unwrap();
    assert!((camera.position.x - 1.0).abs() < 1.0e-5);
    assert!((camera.yaw - 0.4).abs() < 1.0e-5);
    assert!((camera.pitch + 0.2).abs() < 1.0e-5);
    assert!(super::parse_vec3("--eye", "1, 2, 3").is_ok());
    assert!(super::parse_vec3("--eye", "1,2").is_err());
    let (flag, value) = super::placed_flag("--eye=4,5,6").unwrap();
    assert_eq!(super::parse_vec3(flag, value).unwrap(), [4.0, 5.0, 6.0]);
    let (flag, value) = super::placed_flag("--look=7,8,9").unwrap();
    assert_eq!(super::parse_vec3(flag, value).unwrap(), [7.0, 8.0, 9.0]);
    assert!(super::placed_flag("--eye").is_none());
}

#[test]
fn a_scene_file_look_lies_over_the_preset_and_a_save_writes_it_back() {
    use genos_debug::Host;

    let root = genos_scene_lib::repo_root();
    let dir = std::env::temp_dir().join(format!("genos-scene-program-look-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("camera.scene");
    std::fs::copy(genos_scene_lib::scenes_dir().join("camera.scene"), &path).expect("copy");
    let plain = genos_scene_lib::parse_path(&path).expect("scene");
    let log = || std::fs::File::create(dir.join("run.log")).expect("log");

    // No hdr line: the preset's value.
    let preset = super::App::open(vec![plain.clone()], root.clone(), log()).expect("app").scene_ref().hdr.clone();
    assert!(!preset.legacy_bytes);

    // Two keys in the file: those two change, the rest stays the preset's.
    let mut entry = plain.clone();
    entry.hdr = vec![("compensation".into(), "-1".into()), ("bloom_intensity".into(), "0.02".into())];
    let mut app = super::App::open(vec![entry], root.clone(), log()).expect("app");
    let mut expected = preset.clone();
    expected.compensation = -1.0;
    expected.bloom_intensity = 0.02;
    assert_eq!(app.scene_ref().hdr, expected);

    // Tune, save: the file holds the look, and reads back to the same value.
    app.scene().hdr.set_key("transition", "1.5").expect("key");
    app.scene().hdr.set_key("ev100", "3").expect("key");
    let tuned = app.scene_ref().hdr.clone();
    let saved = app.save_hdr_to_scene().expect("save");
    assert_eq!(saved.scene, plain.name);
    assert_eq!(saved.path, path.display().to_string());
    assert!(saved.lines.contains(&"hdr transition 1.5".to_string()), "{:?}", saved.lines);
    let text = std::fs::read_to_string(&path).expect("read");
    let original = std::fs::read_to_string(genos_scene_lib::scenes_dir().join("camera.scene")).expect("read");
    assert_eq!(text, format!("{original}{}\n", saved.lines.join("\n")));
    let reread = genos_scene_lib::parse_path(&path).expect("scene");
    assert_eq!(reread.hdr, app.entry().hdr);
    let reopened = super::App::open(vec![reread], root.clone(), log()).expect("app");
    assert_eq!(reopened.scene_ref().hdr, tuned);

    // The Output page's button does the same and says so on its row.
    app.save_look_from_menu();
    assert_eq!(app.look_note, "Saved to camera.scene");
    assert_eq!(std::fs::read_to_string(&path).expect("read"), text);

    // A scene that was never a file has nowhere to save to.
    let mut loose = plain;
    loose.path = None;
    let mut app = super::App::open(vec![loose], root, log()).expect("app");
    let err = app.save_hdr_to_scene().expect_err("no file");
    assert!(err.contains("was not read from a file"), "{err}");
    app.save_look_from_menu();
    assert!(app.look_note.starts_with("Not saved: "), "{}", app.look_note);
    std::fs::remove_dir_all(&dir).expect("clean");
}

#[test]
fn reset_cascades_restores_preset_defaults_and_keeps_enabled() {
    use genos_debug::Host;

    let root = genos_scene_lib::repo_root();
    let entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir()).expect("scenes");
    let log = std::fs::File::create(std::env::temp_dir().join("genos-cone-reset.log"))
        .expect("log");
    let mut app = super::App::open(entries, root, log).expect("app");
    let medium = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::Medium);
    app.scene().lighting = medium.clone();
    {
        let cone = &mut app.scene().lighting.cone;
        cone.probe_px = 48;
        cone.theta = 6;
        cone.count = 1;
        cone.finest_probe = 0.5;
        cone.shade_scale = 4;
        cone.lamp_radius = 0.8;
        cone.lamp_map_tiles = 64;
        cone.bounce = false;
        cone.view = genos_scene::ConeView::Bounce;
    }
    app.reset_cone_from_menu();
    assert_eq!(app.scene_ref().lighting.cone, medium.cone);

    let fallback = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::Fallback);
    app.scene().lighting = fallback.clone();
    app.scene().lighting.cone.enabled = true;
    app.scene().lighting.cone.count = 1;
    app.reset_cone_from_menu();
    let mut expected = fallback.cone;
    expected.enabled = true;
    assert_eq!(app.scene_ref().lighting.cone, expected);
}

#[test]
fn each_setting_uses_a_dropdown_a_slider_or_a_toggle() {
    use genos_debug::Host;
    use genos_scene::Camera;
    use genos_ui::{button_panel, Pointer, State};

    let root = genos_scene_lib::repo_root();
    let entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir()).expect("scenes");
    let log = std::fs::File::create(std::env::temp_dir().join("genos-lighting-menu.log"))
        .expect("log");
    let app = super::App::open(entries, root, log).expect("app");
    let fps = genos_scene::FpsCounterSettings::default();
    let rows = super::panel_rows(&app, ViewMode::Full, &fps);
    // Action buttons are explicit menu actions, not settings.
    for row in &rows {
        let texts: Vec<&str> = row.buttons.iter().map(|button| button.text.as_str()).collect();
        assert!(
            texts.is_empty()
                || texts == [super::SAVE_LOOK_BUTTON]
                || texts == [super::RESET_CASCADES_BUTTON],
            "{}: {texts:?}",
            row.label
        );
    }
    assert_eq!(rows.iter().filter(|row| !row.buttons.is_empty()).count(), 2);
    for label in ["Adapt down (s)", "Adapt up (s)", "Look transition (s)"] {
        assert!(rows.iter().any(|row| row.label == label && row.slider.is_some()), "missing slider {label}");
    }
    let dropdowns: Vec<&str> = rows
        .iter()
        .filter(|row| row.dropdown.is_some())
        .map(|row| row.label.as_str())
        .collect();
    for label in [
        "Scene",
        "Checkpoint",
        "View",
        "Debug view",
        "Finest voxel",
        "Gather scale",
        "Fallback ambient",
    ] {
        assert!(dropdowns.contains(&label), "missing dropdown {label}");
    }
    let inspect = rows
        .iter()
        .find(|row| row.label == "Debug view")
        .expect("debug view dropdown")
        .dropdown
        .as_ref()
        .unwrap();
    let inspect_names: Vec<&str> = inspect
        .choices
        .iter()
        .map(|choice| choice.name.as_str())
        .collect();
    assert!(inspect_names.contains(&"light"));
    assert!(inspect_names.contains(&"direct"));
    assert!(inspect_names.contains(&"bounce"));
    assert!(inspect_names.contains(&"voxel_field"));
    assert!(inspect_names.contains(&"lamp_map"));
    assert!(inspect_names.contains(&"sight_fail"));
    let sliders: Vec<&str> = rows
        .iter()
        .filter(|row| row.slider.is_some())
        .map(|row| row.label.as_str())
        .collect();
    for label in [
        "Preset",
        "Voxel pixel size",
        "Cascade directions",
        "Cascade count",
        "Lamp radius",
        "Lamp map tiles",
        "Landscape cache",
    ] {
        assert!(sliders.contains(&label), "missing slider {label}");
    }
    assert!(!sliders.contains(&"Fallback ambient"));
    let checks: Vec<&str> = rows
        .iter()
        .flat_map(|row| row.checks.iter().map(|check| check.text.as_str()))
        .collect();
    for label in [
        "Cone-traced cascades",
        "Direct lamps",
        "Sun light",
        "Cascade bounce",
        "Metal specular",
        "World layer",
        "Visibility sight test",
        "Sky light",
        "Emissive",
        "Full effort",
        "Show",
    ] {
        assert!(checks.contains(&label), "missing toggle {label}");
    }
    let names: Vec<String> = app.knobs().into_iter().map(|knob| knob.name).collect();
    for name in [
        "lighting_cone_cascades",
        "lighting_cone_direct_lamps",
        "lighting_cone_sun",
        "lighting_cone_bounce",
        "lighting_cone_specular",
        "lighting_cone_world_layer",
        "lighting_cone_sight_test",
        "lighting_cone_view",
        "lighting_sky",
        "lighting_emissive",
        "lighting_ambient",
    ] {
        assert!(names.iter().any(|knob| knob == name), "config name {name}");
    }
    assert!(checks.iter().all(|label| !sliders.contains(label)));
    assert!(sliders.contains(&"FPS"));
    let fps_row = rows.iter().find(|row| row.label == "FPS").unwrap();
    let rate = fps_row.slider.as_ref().unwrap();
    assert_eq!(rate.id, super::ID_FPS_HZ);
    assert_eq!(rate.min, 1.0);
    assert_eq!(rate.max, 30.0);
    assert_eq!(rate.step, 1.0);
    assert!(fps_row.checks.iter().any(|check| check.id == super::ID_FPS));
    let preset = rows
        .iter()
        .find(|row| row.label == "Preset")
        .unwrap()
        .slider
        .as_ref()
        .unwrap();
    let names: Vec<&str> = preset.steps.iter().map(|step| step.name.as_str()).collect();
    assert!(names.contains(&"fallback"));
    assert!(names.contains(&"day-cycle"));
    assert!(names.contains(&"gi-1bounce"));
    assert!(names.contains(&"high"));
    assert!(rows.iter().all(|row| row.label != "Screen probe rays"), "removed from the menu");
    assert!(rows.iter().all(|row| row.label != "Denoiser iterations"), "old denoiser culled");

    let Some(path) = std::env::var_os("GENOS_MENU_SHOT") else {
        return;
    };
    let mut ui = State::default();
    let camera = Camera::opening();
    let viewport = [1280.0, 720.0];
    let idle = button_panel(
        &mut ui,
        "Menu",
        &rows,
        viewport,
        &camera,
        Pointer {
            x: -1.0,
            y: -1.0,
            ..Pointer::default()
        },
    );
    let hit = idle
        .shown
        .iter()
        .find(|shown| shown.id == super::ID_VIEW)
        .expect("view dropdown");
    let mut ui = State::default();
    let opened = button_panel(
        &mut ui,
        "Menu",
        &rows,
        viewport,
        &camera,
        Pointer::at(hit.rect.x + hit.rect.w * 0.5, hit.rect.y + 8.0, true),
    );
    let choice = opened
        .shown
        .iter()
        .find(|shown| shown.id != super::ID_VIEW && shown.text.as_deref() == Some("direct"))
        .expect("direct row");
    let frame = button_panel(
        &mut ui,
        "Menu",
        &rows,
        viewport,
        &camera,
        Pointer::at(
            choice.rect.x + 8.0,
            choice.rect.y + choice.rect.h * 0.5,
            false,
        ),
    );
    assert!(frame
        .shown
        .iter()
        .any(|shown| shown.id != super::ID_VIEW && shown.text.as_deref() == Some("bounce")));
    let (width, height, rgb) = raster_menu(&frame.paints);
    std::fs::write(path, genos_debug::png::encode_rgb(width, height, &rgb)).expect("png");
}

fn raster_menu(paints: &[Paint]) -> (u32, u32, Vec<u8>) {
    let mut max_x = 8.0f32;
    let mut max_y = 8.0f32;
    for paint in paints {
        max_x = max_x.max(paint.x + paint.w);
        max_y = max_y.max(paint.y + paint.h);
    }
    let margin = 12.0;
    let width = px((max_x + margin).ceil());
    let height = px((max_y + margin).ceil());
    let mut rgb = vec![8u8; (width * height * 3) as usize];
    for paint in paints {
        let color = [
            u8::try_from(px(paint.color[0].clamp(0.0, 1.0) * 255.0)).unwrap_or(u8::MAX),
            u8::try_from(px(paint.color[1].clamp(0.0, 1.0) * 255.0)).unwrap_or(u8::MAX),
            u8::try_from(px(paint.color[2].clamp(0.0, 1.0) * 255.0)).unwrap_or(u8::MAX),
        ];
        let x0 = px(paint.x.floor().max(0.0));
        let y0 = px(paint.y.floor().max(0.0));
        let x1 = px((paint.x + paint.w).ceil()).min(width);
        let y1 = px((paint.y + paint.h).ceil()).min(height);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * width + x) * 3) as usize;
                rgb[i] = color[0];
                rgb[i + 1] = color[1];
                rgb[i + 2] = color[2];
            }
        }
    }
    (width, height, rgb)
}

#[cfg(feature = "mesh")]
#[test]
fn a_mesh_scene_puts_its_controls_on_the_scene_tab_and_other_scenes_do_not() {
    use genos_debug::Host as _;
    let root = genos_scene_lib::repo_root();
    let entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir()).expect("scenes");
    let log = std::fs::File::create(std::env::temp_dir().join("genos-mesh-mesh-menu.log"))
        .expect("log");
    let mut app = super::App::open(entries, root, log).expect("app");
    let fps = genos_scene::FpsCounterSettings::default();
    let menu = super::load_menu_layout().expect("layout");
    // The labels on the Mesh tab; none when the tab is not drawn.
    let labels = |app: &super::App| -> Vec<String> {
        let blocks = super::panel_blocks(app, ViewMode::Full, &fps, &menu);
        let genos_ui::PanelBlock::Tabs(tabs) = &blocks[0] else {
            panic!("the menu is one tab strip");
        };
        let Some(mesh) = tabs.tabs.iter().find(|tab| tab.title == super::MESH_TAB) else {
            return Vec::new();
        };
        mesh.blocks
            .iter()
            .flat_map(|block| match block {
                genos_ui::PanelBlock::Rows(rows) => rows.iter().map(|row| row.label.clone()).collect(),
                genos_ui::PanelBlock::Section(section) => {
                    section.rows.iter().map(|row| row.label.clone()).collect::<Vec<_>>()
                }
                genos_ui::PanelBlock::Tabs(_) => Vec::new(),
            })
            .collect()
    };
    assert!(!labels(&app).iter().any(|label| label == "Click selects"), "not a mesh scene yet");
    app.load_scene("mesh").expect("mesh scene");
    app.follow_mesh();
    let shown = labels(&app);
    for want in ["Click selects", "Mesh shading", "Show object", "Note (T types)", "Folder"] {
        assert!(shown.iter().any(|label| label == want), "{want} is missing from {shown:?}");
    }
    // The on/off controls are check boxes on the tab.
    let blocks = super::panel_blocks(&app, ViewMode::Full, &fps, &menu);
    let checks: Vec<String> = super::flatten_blocks(&blocks)
        .iter()
        .flat_map(|row| row.checks.iter().map(|check| check.text.clone()))
        .collect();
    assert!(checks.iter().any(|text| text == "Turntable"), "{checks:?}");
    // The Objects panel: a row for each object, with a box that hides it.
    let cube = "1 cube";
    assert!(shown.iter().any(|label| label == cube) && shown.iter().any(|label| label == "2 bracket"), "{shown:?}");
    assert!(shown.iter().any(|label| label == "Filter (Shift+T types)"), "{shown:?}");
    let rows = super::flatten_blocks(&blocks);
    let row = rows.iter().find(|row| row.label == cube).expect("the cube's row");
    assert!(row.checks[0].on, "shown at first");
    super::toggle(&mut app, row.checks[0].id, false).expect("hide the cube");
    assert!(app.mesh.as_ref().is_some_and(|view| view.hidden.contains(&1)));
    // The filter narrows the list.
    #[cfg(feature = "mesh")]
    if let Some(view) = &mut app.mesh {
        view.filter = "brack".into();
    }
    let narrowed = labels(&app);
    assert!(narrowed.iter().any(|label| label == "2 bracket") && !narrowed.iter().any(|label| label == cube));
    // With no button held the pointer is over the UI only where a panel
    // paints, so the wheel zooms and a middle drag pans on the picture.
    let panel = [genos_ui::Paint { x: 16.0, y: 16.0, w: 400.0, h: 300.0, color: [0.0; 3], alpha: 1.0 }];
    assert!(!super::pointer_over_ui(false, false, &panel, [800.0, 400.0]), "on the picture");
    assert!(super::pointer_over_ui(false, false, &panel, [100.0, 100.0]), "on the panel");
    // A held left button follows the press: one that missed the panels is the picture's.
    assert!(!super::pointer_over_ui(true, true, &panel, [100.0, 100.0]), "a drag that began on the picture");
    assert!(super::pointer_over_ui(true, false, &panel, [800.0, 400.0]), "a drag that began on a panel");
    // The program draws the Objects and Replay lists as a panel of their
    // own: its lines hold the object rows, and the menu's do not.
    let (rest, panel) = super::split_mesh_panel(menu.clone());
    let in_panel: Vec<String> = super::flatten_blocks(&super::panel_blocks(&app, ViewMode::Full, &fps, &panel)).iter().map(|row| row.label.clone()).collect();
    let in_menu: Vec<String> = super::flatten_blocks(&super::panel_blocks(&app, ViewMode::Full, &fps, &rest)).iter().map(|row| row.label.clone()).collect();
    assert!(in_panel.iter().any(|label| label == "2 bracket") && !in_menu.iter().any(|label| label == "2 bracket"), "{in_panel:?}");
    assert!(in_menu.iter().any(|label| label == "Click selects") && !in_panel.iter().any(|label| label == "Click selects"));
    // Another scene has no Objects section.
    app.load_scene("lighting-stress").expect("lighting scene");
    app.follow_mesh();
    assert!(labels(&app).is_empty(), "no Mesh tab outside a mesh scene");
}

#[test]
fn the_top_bar_has_a_button_for_each_page_and_the_drawer_holds_one_page() {
    let root = genos_scene_lib::repo_root();
    let entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir()).expect("scenes");
    let log = std::fs::File::create(std::env::temp_dir().join("genos-top-bar.log")).expect("log");
    let app = super::App::open(entries, root, log).expect("app");
    let fps = genos_scene::FpsCounterSettings::default();
    let menu = super::load_menu_layout().expect("layout");
    let blocks = super::panel_blocks(&app, ViewMode::Full, &fps, &menu);
    let genos_ui::PanelBlock::Tabs(strip) = &blocks[0] else { panic!("the menu is one tab strip") };
    let titles: Vec<String> = strip.tabs.iter().map(|tab| tab.title.clone()).collect();
    let mut ui = genos_ui::State::default();
    // Closed: a button for each page, none held; the first page is in force.
    let (buttons, chosen) = super::bar_buttons(&blocks, &ui, false);
    assert_eq!(buttons.iter().map(|button| button.text.clone()).collect::<Vec<_>>(), titles);
    assert!(buttons.iter().all(|button| !button.selected));
    assert_eq!(chosen, Some(strip.tabs[0].id));
    // Open on the second page: its button is held, and the drawer is
    // that page under its own title, with no strip of tabs in it.
    let second = strip.tabs[1].clone();
    ui.select_tab(super::strip_id(0), second.id);
    let (buttons, chosen) = super::bar_buttons(&blocks, &ui, true);
    assert_eq!(buttons.iter().filter(|button| button.selected).map(|button| button.id).collect::<Vec<_>>(), [second.id]);
    let (title, page) = super::bar_page(blocks.clone(), chosen);
    assert_eq!(title, second.title);
    assert_eq!(page, second.blocks);
}

#[test]
fn sections_group_every_control_and_the_fold_file_round_trips() {
    let root = genos_scene_lib::repo_root();
    let entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir()).expect("scenes");
    let log = std::fs::File::create(std::env::temp_dir().join("genos-lighting-folds.log"))
        .expect("log");
    let app = super::App::open(entries, root, log).expect("app");
    let fps = genos_scene::FpsCounterSettings::default();
    let menu = super::load_menu_layout().expect("layout");
    let blocks = super::panel_blocks(&app, ViewMode::Full, &fps, &menu);
    let tabs = match &blocks[0] {
        genos_ui::PanelBlock::Tabs(tabs) => tabs,
        genos_ui::PanelBlock::Section(_) | genos_ui::PanelBlock::Rows(_) => {
            panic!("the menu is one tab strip")
        }
    };
    let titles: Vec<&str> = tabs.tabs.iter().map(|tab| tab.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Scene",
            "Pipeline",
            "Cascades",
            "Perf",
            "Reflections",
            "Output",
            "Fog",
            "Info"
        ]
    );
    let scene = tabs.tabs.iter().find(|tab| tab.title == "Scene").unwrap();
    assert!(matches!(scene.blocks[0], genos_ui::PanelBlock::Rows(_)));
    let cascades = tabs.tabs.iter().find(|tab| tab.title == "Cascades").unwrap();
    assert!(cascades.blocks.iter().any(|block| matches!(
        block,
        genos_ui::PanelBlock::Section(section)
            if section.title == "Inspect"
                && !section.collapsed
                && section.rows.iter().any(|row| row.label == "Debug view")
    )));
    assert!(cascades.blocks.iter().any(|block| matches!(
        block,
        genos_ui::PanelBlock::Section(section) if section.title == "Cascades" && !section.collapsed
    )));
    assert!(cascades.blocks.iter().any(|block| matches!(
        block,
        genos_ui::PanelBlock::Section(section)
            if section.title == "Fallback" && section.collapsed
    )));
    let info = tabs.tabs.iter().find(|tab| tab.title == "Info").unwrap();
    assert!(matches!(
        &info.blocks[0],
        genos_ui::PanelBlock::Rows(rows) if rows[0].label == app.entry().review
    ));
    let flat = super::panel_rows(&app, ViewMode::Full, &fps);
    assert!(flat.iter().any(|row| row.label == "Debug view"));
    assert!(flat.iter().any(|row| row.label == "Voxel pixel size"));
    assert!(flat.iter().any(|row| row.label.starts_with("direct ")));
    assert!(flat.iter().any(|row| row.label.starts_with("rays ")));
    assert!(flat.iter().all(|row| !row.label.contains("hides.")));
    let folds = super::menu_folds(&menu);
    assert!(folds.iter().all(|fold| fold.key != "-"));
    let mut ui = genos_ui::State::default();
    for fold in &folds {
        ui.fold_section(fold.id, fold.collapsed);
    }
    let dir = std::env::temp_dir().join(format!("genos-menu-{}", std::process::id()));
    super::save_menu_folds(&dir, &ui, &folds).expect("save");
    let names = super::load_menu_folds(&dir).expect("load");
    assert!(names.iter().any(|name| name == "fallback"));
    assert!(names.iter().all(|name| name != "inspect" && name != "quality"));
    super::save_menu_tab(&dir, "Cascades").expect("tab");
    assert_eq!(super::load_menu_tab(&dir).as_deref(), Some("Cascades"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn help_lists_the_fps_counter() {
    assert!(super::USAGE.contains("--fps-counter"));
    assert!(super::USAGE.contains("--fps-hz"));
    assert!(super::USAGE.contains("Grave"));
    assert!(super::USAGE.contains("F1"));
    assert!(super::USAGE.contains("F toggles"));
    assert!(super::USAGE.contains("F3"));
    assert!(super::USAGE.contains("GENOS_DEBUG_KEYS"));
    assert!(super::USAGE.contains("] and ["));
    assert!(super::USAGE.contains("tab.txt"));
    assert!(super::USAGE.contains("GENOS_FPS_COUNTER"));
    assert!(super::USAGE.contains("--menu"));
    assert!(super::USAGE.contains("GENOS_MENU"));
    assert!(super::USAGE.contains("get_menu_settings"));
    assert!(super::USAGE.contains("--mcp-port"));
    assert!(super::USAGE.contains("--ui"));
    assert!(super::USAGE.contains("8766"));
    assert!(super::USAGE.contains("--gi-metrics"));
    assert!(super::USAGE.contains("--script"));
    assert!(super::USAGE.contains("GENOS_GI_METRICS"));
    assert!(super::USAGE.contains("--exposure-mode"));
    assert!(super::USAGE.contains("--hdr-display"));
    assert!(super::USAGE.contains("--ev100"));
    assert!(super::USAGE.contains("--compensation"));
    assert!(super::USAGE.contains("--iso"));
    assert!(super::USAGE.contains("--aperture"));
    assert!(super::USAGE.contains("--shutter"));
    assert!(super::USAGE.contains("--bloom"));
    assert!(super::USAGE.contains("--bloom-intensity"));
    assert!(super::USAGE.contains("--bloom-levels"));
    assert!(super::USAGE.contains("--output"));
    assert!(super::USAGE.contains("GENOS_HDR_EXPOSURE_MODE"));
    assert!(super::USAGE.contains("GENOS_HDR_EV100"));
    assert!(super::USAGE.contains("GENOS_HDR_COMPENSATION"));
    assert!(super::USAGE.contains("GENOS_HDR_ISO"));
    assert!(super::USAGE.contains("GENOS_HDR_APERTURE"));
    assert!(super::USAGE.contains("GENOS_HDR_SHUTTER"));
    assert!(super::USAGE.contains("GENOS_HDR_DISPLAY"));
    assert!(super::USAGE.contains("GENOS_HDR_BLOOM"));
    assert!(super::USAGE.contains("GENOS_HDR_BLOOM_INTENSITY"));
    assert!(super::USAGE.contains("GENOS_HDR_BLOOM_LEVELS"));
    assert!(super::USAGE.contains("GENOS_HDR_OUTPUT"));
    assert!(super::USAGE.contains("GENOS_HDR_ADAPT_DOWN"));
    assert!(super::USAGE.contains("GENOS_HDR_ADAPT_UP"));
    assert!(super::USAGE.contains("GENOS_HDR_OUT"));
    assert!(super::USAGE.contains("--adapt-down"));
    assert!(super::USAGE.contains("--adapt-up"));
    assert!(super::USAGE.contains("--hdr-transition"));
    for name in genos_scene::HDR_ENV_MIRRORS {
        assert!(super::USAGE.contains(name), "{name}");
    }
    assert_eq!(super::hdr_out_dir(Some("shots"), Some("env")), "shots");
    assert_eq!(super::hdr_out_dir(None, Some("env")), "env");
    assert_eq!(super::hdr_out_dir(None, Some("")), "genos-debug");
    assert_eq!(super::hdr_out_dir(None, None), "genos-debug");
    assert!(super::USAGE.contains("Output"));
    assert!(super::USAGE.contains("--fog"));
    assert!(super::USAGE.contains("--fog-density"));
    assert!(super::USAGE.contains("GENOS_FOG"));
    assert!(super::USAGE.contains("GENOS_FOG_HISTORY"));
    assert!(super::USAGE.contains("--fog-grid"));
    assert!(super::USAGE.contains("--fog-samples"));
    assert!(super::USAGE.contains("GENOS_FOG_GRID"));
    assert!(super::USAGE.contains("GENOS_FOG_SAMPLES"));
}

#[test]
fn the_lighting_mcp_port_is_not_the_stress_port() {
    assert_eq!(super::MCP_PORT, 8766);
    assert_ne!(super::MCP_PORT, genos_mcp::PORT);
    assert_eq!(super::parse_mcp_port("8770").unwrap(), 8770);
    assert!(super::parse_mcp_port("0").is_err());
    assert!(super::parse_mcp_port("nope").is_err());
}

#[test]
fn a_fold_sent_with_a_tab_survives_the_next_frame() {
    use genos_debug::Host;
    let root = genos_scene_lib::repo_root();
    let entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir()).expect("scenes");
    let log = std::fs::File::create(std::env::temp_dir().join("genos-lighting-fold-tab.log"))
        .expect("log");
    let mut app = super::App::open(entries, root, log).expect("app");
    let fps = genos_scene::FpsCounterSettings::default();
    let menu = super::load_menu_layout().expect("layout");
    let folds = super::menu_folds(&menu);
    let blocks = super::panel_blocks(&app, ViewMode::Full, &fps, &menu);
    let mut ui = genos_ui::State::default();
    ui.select_tab(super::strip_id(0), super::tab_id("Cascades"));
    let _ = genos_ui::button_panel_blocks(
        &mut ui,
        "stress",
        &blocks,
        [1024.0, 832.0],
        &genos_scene::Camera::opening(),
        genos_ui::Pointer::default(),
    );
    assert!(ui.section_known(super::section_id("inspect")));
    assert!(!ui.section_collapsed(super::section_id("inspect")));
    let mut tracked_collapsed = super::merge_collapsed(&[], &ui, &folds);
    let mut tracked_tab = "Cascades".to_string();
    app.scene().menu.tab = "Cascades".into();
    app.scene().menu.collapsed = tracked_collapsed.clone();
    app.scene().menu.set_key("fold", "inspect").expect("fold");
    app.scene().menu.set_key("tab", "Pipeline").expect("tab");
    assert!(
        app.scene().menu.collapsed.iter().any(|name| name == "inspect"),
        "collapsed={:?}",
        app.scene().menu.collapsed
    );
    let mut menu_open = true;
    let dir = std::env::temp_dir().join(format!("genos-fold-tab-{}", std::process::id()));
    super::pull_menu(
        &mut app,
        &mut ui,
        &folds,
        &mut menu_open,
        &mut tracked_collapsed,
        &mut tracked_tab,
    );
    let _ = genos_ui::button_panel_blocks(
        &mut ui,
        "stress",
        &blocks,
        [1024.0, 832.0],
        &genos_scene::Camera::opening(),
        genos_ui::Pointer::default(),
    );
    super::push_menu(
        &mut app,
        &ui,
        &folds,
        &menu,
        menu_open,
        true,
        &mut super::MenuWrite {
            out: &dir,
            collapsed: &mut tracked_collapsed,
            tab: &mut tracked_tab,
        },
    )
    .expect("push");
    assert_eq!(app.scene().menu.tab, "Pipeline");
    assert!(
        app.scene()
            .menu
            .collapsed
            .iter()
            .any(|name| name == "inspect"),
        "collapsed={:?}",
        app.scene().menu.collapsed
    );
    let saved = super::load_menu_folds(&dir).expect("fold file");
    assert!(
        saved.iter().any(|name| name == "inspect"),
        "fold file={saved:?}"
    );

    // The cascades page left the section open, and the stored list already
    // names it. Showing Pipeline must not drop that fold.
    ui.fold_section(super::section_id("inspect"), false);
    app.scene().menu.collapsed = vec!["inspect".to_string()];
    tracked_collapsed = vec!["inspect".to_string()];
    app.scene().menu.tab = "Pipeline".into();
    tracked_tab = "Pipeline".into();
    ui.select_tab(super::strip_id(0), super::tab_id("Pipeline"));
    let _ = genos_ui::button_panel_blocks(
        &mut ui,
        "stress",
        &blocks,
        [1024.0, 832.0],
        &genos_scene::Camera::opening(),
        genos_ui::Pointer::default(),
    );
    super::push_menu(
        &mut app,
        &ui,
        &folds,
        &menu,
        menu_open,
        true,
        &mut super::MenuWrite {
            out: &dir,
            collapsed: &mut tracked_collapsed,
            tab: &mut tracked_tab,
        },
    )
    .expect("push again");
    assert_eq!(app.scene().menu.tab, "Pipeline");
    assert_eq!(
        app.scene().menu.collapsed,
        vec!["inspect".to_string()],
        "a fold on another page was dropped"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unseen_fold_stays_in_the_collapsed_list() {
    let mut ui = genos_ui::State::default();
    ui.fold_section(1, true);
    let folds = vec![
        super::MenuFold {
            id: 1,
            key: "direct".into(),
            collapsed: false,
        },
        super::MenuFold {
            id: 2,
            key: "world".into(),
            collapsed: true,
        },
    ];
    let merged = super::merge_collapsed(&["world".into(), "direct".into()], &ui, &folds);
    assert_eq!(merged, vec!["world".to_string(), "direct".to_string()]);
    ui.fold_section(1, false);
    let still = super::merge_collapsed(&merged, &ui, &folds);
    assert_eq!(
        still,
        vec!["world".to_string(), "direct".to_string()],
        "an open fold stays until that section is on screen"
    );
    let section = genos_ui::PanelSection::new(1, "Lamps", false, vec![]);
    let _ = genos_ui::button_panel_sections(
        &mut ui,
        "stress",
        &[section],
        [800.0, 600.0],
        &genos_scene::Camera::opening(),
        genos_ui::Pointer::default(),
    );
    let merged = super::merge_collapsed(&still, &ui, &folds);
    assert_eq!(merged, vec!["world".to_string()]);
}
