//! Show coverage across disjoint regional terrain packs.
use genos_editor_dock::Editor;
use genos_scene::Vec3;

#[test]
fn whole_grid_uses_the_pack_extents_and_counts_hidden_groups() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-grid-{}", std::process::id()));
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("grid");
    editor.set_assets_root(&root);
    editor.set_viewport([1800., 900.]);
    editor.set_terrain_cells(Some(5120.));
    editor.set_terrain_bounds([([-1, 0], [2, 1]), ([2, 0], [1, 1])]);
    editor.set_camera(Vec3::new(0., 27000., 2560.), 0., -1.5, 80.);
    let paint = |e: &mut Editor| {
        let strokes = e.paint_on_terrain(&|_| Some(0.)).strokes;
        let count = |rgb: [f32; 3]| {
            strokes
                .iter()
                .filter(|s| s.color.map(f32::to_bits) == rgb.map(f32::to_bits))
                .count()
        };
        (count([0.88, 0.91, 0.96]), count([1., 0.42, 0.04]))
    };
    assert_eq!(paint(&mut editor), (0, 0));
    editor.drive(r#"{"do":"cells","show_grid":true}"#)?;
    let (edges, plus) = paint(&mut editor);
    assert!(edges > 0);
    assert_eq!(plus, 6);
    assert!(!editor.has_marked_cells());
    editor.drive(r#"{"do":"cells","mark":[-1,0]}"#)?;
    editor.drive(r#"{"do":"cells","group":"save","name":"Coast"}"#)?;
    editor.drive(r#"{"do":"cells","clear":true,"grid":"detail"}"#)?;
    assert_eq!(paint(&mut editor), (edges, 4));
    editor.drive(r#"{"do":"cells","group":"show","name":"Coast"}"#)?;
    assert_eq!(paint(&mut editor), (edges, 4));
    editor.drive(r#"{"do":"cells","show_grid":false}"#)?;
    assert_eq!(paint(&mut editor), (0, 0));
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn notes_show_the_local_grid_and_annotated_cells_without_the_world_grid() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-detail-grid-{}", std::process::id()));
    let dir = root.join(".genos/cell-groups");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("grid.json"),r#"[{"name":"Meadow","notes":[{"cell":[10,10],"text":"Oak tree"}],"marks":{"cell_m":5120,"detail_cell_m":256,"cells":[[0,0]],"detail_cells":[]}}]"#).map_err(|e|e.to_string())?;
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("grid");
    editor.set_assets_root(&root);
    editor.set_viewport([1800., 900.]);
    editor.set_terrain_cells(Some(5120.));
    editor.set_camera(Vec3::new(2560., 8000., 2560.), 0., -1.5, 80.);
    editor.drive(r#"{"do":"cells"}"#)?;
    editor.drive(r#"{"do":"cells","group":"recall","name":"Meadow"}"#)?;
    let paint = |e: &mut Editor| {
        let strokes = e.paint_on_terrain(&|_| Some(0.)).strokes;
        let has = |rgb: [f32; 3]| {
            strokes
                .iter()
                .any(|s| s.color.map(f32::to_bits) == rgb.map(f32::to_bits))
        };
        (has([0.88, 0.91, 0.96]), has([0.25, 1., 0.48]))
    };
    assert_eq!(paint(&mut editor), (false, false));
    for down in [true, false] {
        editor.input_on_terrain(
            &genos_editor_dock::EditorInput {
                x: 310.,
                y: 261.,
                buttons: [down, false, false],
                ..Default::default()
            },
            &|_| Some(0.),
        )?;
    }
    assert_eq!(paint(&mut editor), (true, true));
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn distant_cells_match_horizon_clicks_and_agent_focus() -> Result<(), String> {
    // A flat sea would intersect the same ray about 14 km too early.
    let pitch = -((500.0_f32 + 196.205) / 50_000.).atan();
    for resident in [true, false] {
        let mut e = Editor::workspace();
        e.open_demo();
        e.set_viewport([1280., 720.]);
        e.set_terrain_cells(Some(5120.));
        e.set_terrain_bounds([([0, -24], [1, 24])]);
        let set_view = |e: &mut Editor, angle: f32| {
            let eye = Vec3::new(2560., 500., 0.);
            let forward = Vec3::new(0., angle.sin(), -angle.cos());
            e.set_camera(eye + forward * 80., 0., angle, 80.);
        };
        set_view(&mut e, pitch);
        e.drive(r#"{"do":"cells","show_grid":true}"#)?;
        let terrain = |_: Vec3| resident.then_some(0.);
        let paint = e.paint_on_terrain(&terrain);
        let plus = paint
            .strokes
            .iter()
            .filter(|s| s.color.map(f32::to_bits) == [1.0_f32, 0.42, 0.04].map(f32::to_bits))
            .count();
        // 16 cell centres within the 79.8 km horizon.
        assert_eq!(plus, 32);
        let click = |e: &mut Editor| -> Result<(), String> {
            for down in [true, false] {
                e.input_on_terrain(
                    &genos_editor_dock::EditorInput {
                        x: 640.,
                        y: 360.,
                        buttons: [down, false, false],
                        ..Default::default()
                    },
                    &terrain,
                )?;
            }
            Ok(())
        };
        click(&mut e)?;
        let live = e.agent_context(&genos_json::object([]))?;
        let marks = live.get("marked_cells").ok_or("marks")?;
        assert_eq!(marks.get("cells"), Some(&genos_json::parse("[[0,-10]]")?));
        let center = marks
            .get("view")
            .and_then(|v| v.get("center"))
            .ok_or("focus")?;
        assert_eq!(center.get("cell"), Some(&genos_json::parse("[0,-10]")?));
        let down = center
            .get("down_planet_xyz")
            .and_then(genos_json::Value::as_array)
            .ok_or("down")?;
        assert!((down[2].as_f64().ok_or("down z")? - 48_640. / 6_371_000.).abs() < 1e-7);
        let drop = center
            .get("drop_m")
            .and_then(genos_json::Value::as_f64)
            .ok_or("drop")?;
        assert!((drop - 196.2).abs() < 0.2);
        e.drive(r#"{"do":"cells","clear":true}"#)?;
        set_view(&mut e, -0.005);
        let _ = e.paint_on_terrain(&terrain);
        click(&mut e)?;
        assert!(!e.has_marked_cells());
        let live = e.agent_context(&genos_json::object([]))?;
        assert_eq!(
            live.get("marked_cells")
                .and_then(|v| v.get("view"))
                .and_then(|v| v.get("center")),
            Some(&genos_json::Value::Null)
        );
    }
    Ok(())
}
