//! Mark terrain cells for Ask and `editor.context`.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput};
use genos_json::Value;
use genos_scene::Vec3;

fn demo() -> Editor {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280.0, 720.0]);
    editor.set_camera(Vec3::new(128.0, 0.0, 128.0), 0.0, -0.9, 80.0);
    editor
}

fn context(editor: &mut Editor) -> Value {
    editor
        .agent_context(&genos_json::object([]))
        .expect("editor.context")
}

fn marked(editor: &mut Editor) -> Vec<[i64; 2]> {
    context(editor)
        .get("marked_cells")
        .and_then(|marked| marked.get("cells"))
        .and_then(Value::as_array)
        .expect("marked cells")
        .iter()
        .map(|cell| {
            let pair = cell.as_array().expect("cell pair");
            [pair[0].as_i64().expect("x"), pair[1].as_i64().expect("z")]
        })
        .collect()
}

fn click(editor: &mut Editor, x: f32, y: f32, height: &dyn Fn(Vec3) -> Option<f32>) {
    for left in [true, false] {
        editor
            .input_on_terrain(
                &EditorInput {
                    x,
                    y,
                    buttons: [left, false, false],
                    ..EditorInput::default()
                },
                height,
            )
            .expect("pointer");
    }
}

#[test]
fn drive_marks_appear_in_context_and_ask_snapshots() -> Result<(), String> {
    let mut editor = demo();
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
    editor.drive(r#"{"do":"cells","at":[300,10]}"#)?;
    assert_eq!(marked(&mut editor), [[0, 0], [1, 0]]);
    assert_eq!(
        context(&mut editor)
            .get("marked_cells")
            .and_then(|marked| marked.get("cell_m"))
            .and_then(Value::as_f64),
        Some(256.)
    );
    editor.drive(r#"{"do":"ask","text":"raise this ridge"}"#)?;
    let request = context(&mut editor)
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .cloned()
        .expect("queued request");
    let snap = request
        .get("marked_cells")
        .and_then(|marked| marked.get("cells"))
        .and_then(Value::as_array)
        .expect("request marks");
    assert_eq!(snap.len(), 2);
    editor.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
    assert_eq!(marked(&mut editor), [[1, 0]]);
    editor.drive(r#"{"do":"cells","clear":true}"#)?;
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
    Ok(())
}

#[test]
fn a_ground_click_marks_the_cell_under_the_pointer() {
    let mut editor = demo();
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells"}"#).expect("open cells");
    let height = |_: Vec3| Some(0.);
    let [x, y] = editor
        .project(Vec3::new(128.0, 0.0, 128.0))
        .expect("cell centre on screen");
    click(&mut editor, x, y, &height);
    assert_eq!(marked(&mut editor), [[0, 0]]);
    click(&mut editor, x, y, &height);
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
}

#[test]
fn marks_need_terrain_and_clear_when_the_scene_changes() -> Result<(), String> {
    let mut editor = demo();
    assert!(editor.drive(r#"{"do":"cells","mark":[0,0]}"#).is_err());
    editor.drive(r#"{"do":"cells"}"#)?;
    let [x, y] = editor
        .project(Vec3::new(128.0, 0.0, 128.0))
        .expect("cell centre on screen");
    click(&mut editor, x, y, &|_| None);
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells","mark":[2,3]}"#)?;
    assert_eq!(marked(&mut editor), [[2, 3]]);
    editor.open_scene(editor.scene().clone());
    editor.set_terrain_cells(Some(256.));
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
    Ok(())
}

#[test]
fn marked_cells_draw_on_the_terrain() -> Result<(), String> {
    let mut editor = demo();
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
    let height = |_: Vec3| Some(0.);
    let paint = editor.paint_on_terrain(&height);
    let mark = [1.0f32, 0.78, 0.2].map(f32::to_bits);
    assert!(paint
        .strokes
        .iter()
        .any(|stroke| stroke.color.map(f32::to_bits) == mark));
    Ok(())
}

#[test]
fn mixed_groups_survive_restart_without_double_counting_or_changing_ask() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-cell-groups-{}", std::process::id()));
    std::fs::create_dir(&root).map_err(|e| e.to_string())?;
    let open = || {
        let mut e = demo();
        e.set_assets_root(&root);
        e.set_terrain_cells(Some(5120.));
        e
    };
    let mut e = open();
    e.drive(r#"{"do":"cells","grid":"detail"}"#)?;
    for x in [-5121, -5120, -1, 0] {
        e.drive(&format!(r#"{{"do":"cells","at":[{x},-1]}}"#))?;
    }
    e.drive(r#"{"do":"cells","grid":"regional","at":[-1,-1]}"#)?;
    assert!(e
        .drive(r#"{"do":"cells","grid":"detail","at":[-1,-1]}"#)
        .is_err());
    click(&mut e, 105., 170., &|_| Some(0.));
    e.input(&EditorInput {
        keys: "West road"
            .chars()
            .map(genos_editor_dock::EditorKey::Char)
            .chain([genos_editor_dock::EditorKey::Enter])
            .collect(),
        ..EditorInput::default()
    })?;
    e.drive(r#"{"do":"cells","clear":true}"#)?;
    let mut e = open();
    let recall = r#"{"do":"cells","group":"recall","name":"West road"}"#;
    e.drive(recall)?;
    assert_eq!(marked(&mut e), [[-1, -1]]);
    e.drive(r#"{"do":"ask","text":"Grade West road"}"#)?;
    e.drive(r#"{"do":"cells","mark":[2,3]}"#)?;
    assert!(e
        .drive(r#"{"do":"cells","group":"save","name":"West road"}"#)
        .is_err());
    e.drive(r#"{"do":"cells"}"#)?;
    click(&mut e, 72., 176., &|_| Some(0.));
    e.drive(r#"{"do":"cells","group":"rename","name":"West road","to":"West pass"}"#)?;
    let current = context(&mut e);
    let request = &current
        .get("requests")
        .and_then(Value::as_array)
        .expect("requests")[0];
    let snapshot = request.get("marked_cells").expect("marks");
    assert_eq!(
        snapshot.get("matching_groups"),
        Some(&genos_json::parse(r#"["West road"]"#)?)
    );
    assert_eq!(
        snapshot.get("detail_cells"),
        Some(&genos_json::parse("[[-21,-1],[0,-1]]")?)
    );
    assert_eq!(
        snapshot.get("cells"),
        Some(&genos_json::parse("[[-1,-1]]")?)
    );
    let mut e = open();
    e.set_scene_name("elsewhere");
    assert!(e.drive(recall).is_err());
    e.set_scene_name("room");
    assert!(e.drive(recall).is_err());
    let recall = r#"{"do":"cells","group":"recall","name":"West pass"}"#;
    e.drive(recall)?;
    assert_eq!(marked(&mut e), [[-1, -1], [2, 3]]);
    assert!(e
        .drive(r#"{"do":"cells","group":"delete","name":"West pass"}"#)
        .is_err());
    open().drive(recall)?;
    e.drive(r#"{"do":"cells","group":"delete","name":"West pass","confirm":true}"#)?;
    assert!(open().drive(recall).is_err());
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn stale_editor_cannot_overwrite_another_sessions_groups() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-stale-cells-{}", std::process::id()));
    std::fs::create_dir(&root).map_err(|e| e.to_string())?;
    let open = || -> Result<Editor, String> {
        let mut editor = demo();
        editor.set_assets_root(&root);
        editor.set_terrain_cells(Some(5120.));
        editor.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
        Ok(editor)
    };
    let mut first = open()?;
    let mut second = open()?;
    first.drive(r#"{"do":"cells","group":"save","name":"East"}"#)?;
    assert!(second
        .drive(r#"{"do":"cells","group":"save","name":"North"}"#)
        .is_err());
    second.drive(r#"{"do":"cells"}"#)?;
    second.drive(r#"{"do":"cells","group":"recall","name":"East"}"#)?;
    second.set_terrain_cells(Some(256.));
    assert!(second
        .drive(r#"{"do":"cells","group":"recall","name":"East"}"#)
        .is_err());
    assert!(!second.has_marked_cells());
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn overlapping_groups_can_be_shown_and_edited_without_changing_the_marks() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-overlay-{}", std::process::id()));
    let dir = root.join(".genos/cell-groups");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let grid = (-23..24)
        .flat_map(|z| (-23..24).map(move |x| format!("[{x},{z}]")))
        .collect::<Vec<_>>()
        .join(",");
    std::fs::write(dir.join("room.json"),format!(r#"[{{"name":"Region","marks":{{"cells":[{grid}],"detail_cells":[],"cell_m":5120,"detail_cell_m":256}}}}]"#)).map_err(|e|e.to_string())?;
    let open = || {
        let mut e = demo();
        e.set_assets_root(&root);
        e.set_terrain_cells(Some(5120.));
        e
    };
    let mut e = open();
    e.drive(r#"{"do":"cells","group":"recall","name":"Region"}"#)?;
    assert_eq!(marked(&mut e).len(), 47 * 47);
    e.drive(r#"{"do":"cells","clear":true,"grid":"detail","mark":[0,0]}"#)?;
    e.drive(r#"{"do":"cells","group":"save","name":"Biome"}"#)?;
    e.drive(r#"{"do":"cells","group":"description","name":"Biome","to":"Open woodland"}"#)?;
    e.drive(r#"{"do":"cells","group":"elevation","name":"Biome","to":"-1 1200"}"#)?;
    assert!(e
        .drive(r#"{"do":"cells","group":"elevation","name":"Biome","to":"2500 5"}"#)
        .is_err());
    e.drive(r#"{"do":"cells","mark":[1,0]}"#)?;
    e.drive(r#"{"do":"cells","group":"update","name":"Biome"}"#)?;
    let mut e = open();
    e.drive(r#"{"do":"cells","grid":"detail","mark":[0,0]}"#)?;
    let live = context(&mut e);
    let data = live.get("marked_cells").expect("live cell context");
    assert_eq!(
        data.get("cell_groups"),
        Some(&genos_json::parse(r#"["Biome","Region"]"#)?)
    );
    let biome = &data
        .get("groups")
        .and_then(Value::as_array)
        .expect("saved groups")[0];
    assert_eq!(
        biome.get("description").and_then(Value::as_str),
        Some("Open woodland")
    );
    assert_eq!(
        biome.get("elevation_m"),
        Some(&genos_json::parse("[-1,1200]")?)
    );
    e.drive(r#"{"do":"cells","clear":true}"#)?;
    e.set_camera(Vec3::new(128., 12000., 128.), 0., -1.5, 80.);
    let colors = |e: &mut Editor| {
        e.paint_on_terrain(&|_| Some(0.))
            .strokes
            .iter()
            .map(|s| s.color.map(f32::to_bits))
            .collect::<std::collections::BTreeSet<_>>()
    };
    let baseline = colors(&mut e);
    e.drive(r#"{"do":"cells","group":"show","name":"Biome"}"#)?;
    assert_eq!(colors(&mut e).difference(&baseline).count(), 1);
    e.drive(r#"{"do":"cells","group":"show","name":"Region"}"#)?;
    assert_eq!(colors(&mut e).difference(&baseline).count(), 2);
    e.drive(r#"{"do":"cells","group":"hide","name":"Biome"}"#)?;
    assert_eq!(colors(&mut e).difference(&baseline).count(), 1);
    e.drive(r#"{"do":"cells","group":"hide","name":"Region"}"#)?;
    assert_eq!(colors(&mut e), baseline);
    assert!(!e.has_marked_cells());
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn a_single_mark_brings_matching_groups_to_the_top_of_the_scrollable_list() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-first-match-{}", std::process::id()));
    let mut e = demo();
    e.set_assets_root(&root);
    e.set_terrain_cells(Some(5120.));
    e.drive(r#"{"do":"cells"}"#)?;
    for index in 0..10 {
        e.drive(&format!(
            r#"{{"do":"cells","clear":true,"mark":[{index},0]}}"#
        ))?;
        e.drive(&format!(
            r#"{{"do":"cells","group":"save","name":"Group {index}"}}"#
        ))?;
    }
    e.drive(r#"{"do":"cells","clear":true,"mark":[9,0]}"#)?;
    click(&mut e, 110., 248., &|_| Some(0.));
    assert_eq!(
        context(&mut e)
            .get("marked_cells")
            .and_then(|c| c.get("active_group"))
            .and_then(Value::as_str),
        Some("Group 9")
    );
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn shared_edges_stay_on_grid_and_only_coincident_groups_shift() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-seams-{}", std::process::id()));
    let mut e = demo();
    e.set_assets_root(&root);
    e.set_terrain_cells(Some(256.));
    e.set_camera(Vec3::new(-300., 1200., 128.), 0., -1.5, 80.);
    for (name, cells) in [("Pair", &[0, 1][..]), ("Left", &[0]), ("Right", &[1])] {
        e.drive(r#"{"do":"cells","clear":true}"#)?;
        for x in cells {
            e.drive(&format!(r#"{{"do":"cells","mark":[{x},0]}}"#))?;
        }
        e.drive(&format!(
            r#"{{"do":"cells","group":"save","name":"{name}"}}"#
        ))?;
    }
    e.drive(r#"{"do":"cells","clear":true}"#)?;
    let lines = |e: &mut Editor, color: [f32; 3]| {
        e.paint_on_terrain(&|_| Some(0.))
            .strokes
            .into_iter()
            .filter(|s| s.color.map(f32::to_bits) == color.map(f32::to_bits))
            .map(|s| (s.a, s.b, s.width))
            .collect::<Vec<_>>()
    };
    let cyan = [0.08, 0.85, 1.];
    let pink = [1., 0.26, 0.53];
    e.drive(r#"{"do":"cells","group":"show","name":"Pair"}"#)?;
    let pair = lines(&mut e, cyan);
    let eye = e.camera().eye();
    let y = -genos_scene::curvature::drop_m(256. - eye.x, 128. - eye.z);
    let center = e
        .project(Vec3::new(256., y, 128.))
        .expect("shared edge midpoint");
    let seam = pair
        .iter()
        .filter(|(a, _, _)| a.map(f32::to_bits) == center.map(f32::to_bits))
        .collect::<Vec<_>>();
    assert_eq!(seam.len(), 1);
    assert_eq!(
        pair.iter().filter(|s| s.2 > seam[0].2).count() * 7,
        pair.len() * 6
    );
    e.drive(r#"{"do":"cells","group":"hide","name":"Pair"}"#)?;
    e.drive(r#"{"do":"cells","group":"show","name":"Left"}"#)?;
    e.drive(r#"{"do":"cells","group":"show","name":"Right"}"#)?;
    let right = lines(&mut e, pink);
    e.drive(r#"{"do":"cells","group":"hide","name":"Left"}"#)?;
    assert_eq!(lines(&mut e, pink), right);
    e.drive(r#"{"do":"cells","group":"show","name":"Pair"}"#)?;
    assert_ne!(lines(&mut e, pink), right);
    assert_eq!(lines(&mut e, cyan), pair);
    e.drive(r#"{"do":"cells","mark":[1,0]}"#)?;
    assert_eq!(lines(&mut e, cyan), pair);
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn four_regions_layer_local_notes_and_preserve_the_ask_view() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-four-{}", std::process::id()));
    let open = || {
        let mut e = demo();
        e.set_assets_root(&root);
        e.set_terrain_cells(Some(5120.));
        e.set_terrain_bounds([([0, 0], [3, 2])]);
        e.set_camera(Vec3::new(2560., 8000., 2560.), 0., -1.5, 80.);
        e
    };
    let mut e = open();
    e.drive(r#"{"do":"cells","show_grid":true}"#)?;
    for (x, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        e.drive(&format!(r#"{{"do":"cells","mark":[{x},{z}]}}"#))?;
    }
    e.drive(r#"{"do":"cells","group":"save","name":"Valley"}"#)?;
    e.drive(r#"{"do":"cells","group":"description","name":"Valley","to":"Low pasture"}"#)?;
    click(&mut e, 255., 174., &|_| Some(0.)); // Subgroup
    assert!(!e.has_marked_cells());
    for (x, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        e.drive(&format!(r#"{{"do":"cells","mark":[{x},{z}]}}"#))?;
    }
    e.drive(r#"{"do":"cells","group":"save","name":"Farms"}"#)?;
    assert!(e
        .drive(r#"{"do":"cells","group":"delete","name":"Valley","confirm":true}"#)
        .is_err());
    assert!(e
        .drive(r#"{"do":"cells","group":"parent","name":"Valley","to":"Farms"}"#)
        .is_err());
    e.drive(r#"{"do":"cells","group":"rename","name":"Valley","to":"West"}"#)?;
    e.drive(r#"{"do":"cells","clear":true,"grid":"detail","mark":[2,2]}"#)?;
    e.drive(r#"{"do":"cells","group":"note","name":"Farms","to":"Other field"}"#)?;
    e.drive(r#"{"do":"cells","clear":true,"mark":[3,2]}"#)?;
    e.drive(r#"{"do":"cells","group":"note","name":"Farms","to":"Old mill"}"#)?;
    e.drive(r#"{"do":"cells","group":"note","name":"West","to":"Stream"}"#)?;
    let mut e = open();
    e.drive(r#"{"do":"cells","show_grid":true,"grid":"detail","mark":[3,2]}"#)?;
    e.drive(r#"{"do":"cells","group":"show","name":"Farms"}"#)?;
    let _ = e.paint_on_terrain(&|_| Some(0.));
    e.drive(r#"{"do":"ask","text":"Work on this mill"}"#)?;
    e.drive(r#"{"do":"cells","group":"hide","name":"Farms"}"#)?;
    e.drive(r#"{"do":"cells","show_grid":false,"clear":true}"#)?;
    let _ = e.paint_on_terrain(&|_| Some(0.));
    let live = context(&mut e);
    let snap = live
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .and_then(|r| r.get("marked_cells"))
        .expect("Ask snapshot");
    let layers = snap
        .get("layers")
        .and_then(Value::as_array)
        .expect("layers");
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].get("name").and_then(Value::as_str), Some("West"));
    assert_eq!(layers[1].get("parent"), layers[0].get("name"));
    for (layer, text) in layers.iter().zip(["Stream", "Old mill"]) {
        let notes = layer.get("notes").and_then(Value::as_array).expect("notes");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].get("text").and_then(Value::as_str), Some(text));
    }
    assert_eq!(
        snap.get("visible_groups"),
        Some(&genos_json::parse(r#"["Farms"]"#)?)
    );
    let view = snap.get("view").expect("view");
    let overlays = view
        .get("overlays")
        .and_then(Value::as_array)
        .expect("overlays");
    assert_eq!(overlays.len(), 1);
    let in_view = overlays[0]
        .get("in_view")
        .and_then(|v| v.get("cells"))
        .and_then(Value::as_array)
        .expect("visible cells");
    assert!(in_view.contains(&genos_json::parse("[0,0]")?));
    let center = view.get("center").expect("focus");
    assert_eq!(center.get("cell"), Some(&genos_json::parse("[0,0]")?));
    assert_eq!(
        live.get("marked_cells")
            .and_then(|v| v.get("visible_groups")),
        Some(&genos_json::parse("[]")?)
    );
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn confirming_delete_requires_a_separate_target_and_grid_does_not_mark() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-delete-{}", std::process::id()));
    let mut e = demo();
    e.set_assets_root(&root);
    e.set_terrain_cells(Some(5120.));
    e.set_terrain_bounds([([0, 0], [1, 1])]);
    e.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
    e.drive(r#"{"do":"cells","group":"save","name":"Mill"}"#)?;
    e.drive(r#"{"do":"cells","clear":true}"#)?;
    e.drive(r#"{"do":"cells"}"#)?;
    click(&mut e, 249., 88., &|_| None);
    let _ = e.paint_on_terrain(&|_| None);
    let live = context(&mut e);
    let saved = live.get("marked_cells").expect("context");
    assert_eq!(saved.get("show_grid").and_then(Value::as_bool), Some(true));
    let center = saved
        .get("view")
        .and_then(|v| v.get("center"))
        .expect("focus");
    assert_eq!(
        center.get("source").and_then(Value::as_str),
        Some("grid_plane")
    );
    assert!(!e.has_marked_cells());
    let groups =
        || std::fs::read_to_string(root.join(".genos/cell-groups/room.json")).expect("groups");
    let before = groups();
    // A second click at the same position cancels.
    for _ in 0..3 {
        click(&mut e, 386., 248., &|_| Some(0.));
        assert_eq!(groups(), before);
    }
    click(&mut e, 56., 248., &|_| Some(0.));
    assert_eq!(groups().trim(), "[]");
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn entering_a_group_supports_siblings_back_and_nested_subdivision() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-subdivide-{}", std::process::id()));
    let mut e = demo();
    e.set_assets_root(&root);
    e.set_terrain_cells(Some(5120.));
    e.set_terrain_bounds([([0, 0], [4, 2])]);
    e.set_camera(Vec3::new(2560., 0., 2560.), 0., -1.5, 80.);
    e.drive(r#"{"do":"cells"}"#)?;
    for i in 0..3 {
        e.drive(&format!(r#"{{"do":"cells","mark":[{i},0]}}"#))?;
    }
    e.drive(r#"{"do":"cells","group":"save","name":"Forest"}"#)?;
    let view = |e: &mut Editor| {
        context(e)
            .get("marked_cells")
            .and_then(|v| v.get("group_view"))
            .expect("view")
            .clone()
    };
    let save = |e: &mut Editor, name: &str| -> Result<(), String> {
        click(e, 125., 176., &|_| None);
        e.input(&EditorInput {
            keys: name
                .chars()
                .map(genos_editor_dock::EditorKey::Char)
                .chain([genos_editor_dock::EditorKey::Enter])
                .collect(),
            ..EditorInput::default()
        })?;
        Ok(())
    };
    click(&mut e, 640., 360., &|_| Some(0.));
    assert_eq!(marked(&mut e).len(), 3);
    for (i, name) in ["East", "West"].into_iter().enumerate() {
        click(&mut e, 269., 173., &|_| None);
        assert_eq!(
            view(&mut e).get("mode").and_then(Value::as_str),
            Some("subgroup")
        );
        assert!(e.drive(r#"{"do":"cells","mark":[3,0]}"#).is_err());
        if i == 0 {
            click(&mut e, 640., 360., &|_| None);
            assert_eq!(marked(&mut e), [[0, 0]]);
        } else {
            e.drive(r#"{"do":"cells","mark":[1,0]}"#)?;
        }
        save(&mut e, name)?;
        assert_eq!(
            view(&mut e).get("path"),
            Some(&genos_json::parse(r#"["Forest"]"#)?)
        );
        assert_eq!(marked(&mut e).len(), 3);
    }
    assert_eq!(
        view(&mut e).get("children"),
        Some(&genos_json::parse(r#"["East","West"]"#)?)
    );
    click(&mut e, 350., 356., &|_| None);
    assert_eq!(
        context(&mut e)
            .get("marked_cells")
            .and_then(|m| m.get("visible_groups")),
        Some(&genos_json::parse(r#"["East","West"]"#)?)
    );
    click(&mut e, 124., 394., &|_| None);
    assert_eq!(
        view(&mut e).get("path"),
        Some(&genos_json::parse(r#"["Forest","East"]"#)?)
    );
    click(&mut e, 270., 173., &|_| None);
    click(&mut e, 300., 133., &|_| None);
    assert!(e.drive(r#"{"do":"cells","mark":[20,0]}"#).is_err());
    e.drive(r#"{"do":"cells","mark":[19,0]}"#)?;
    save(&mut e, "Grove")?;
    assert_eq!(
        view(&mut e).get("children"),
        Some(&genos_json::parse(r#"["Grove"]"#)?)
    );
    click(&mut e, 110., 91., &|_| None);
    assert_eq!(
        view(&mut e).get("path"),
        Some(&genos_json::parse(r#"["Forest"]"#)?)
    );
    click(&mut e, 100., 175., &|_| None);
    e.drive(r#"{"do":"cells","mark":[2,0]}"#)?;
    assert_eq!(marked(&mut e).len(), 2);
    click(&mut e, 103., 92., &|_| None);
    assert_eq!(marked(&mut e).len(), 3);
    e.drive(r#"{"do":"cells","group":"recall","name":"Grove"}"#)?;
    click(&mut e, 196., 300., &|_| None);
    assert_eq!(
        view(&mut e).get("mode").and_then(Value::as_str),
        Some("move")
    );
    click(&mut e, 111., 250., &|_| None);
    assert_eq!(
        view(&mut e).get("path"),
        Some(&genos_json::parse(r#"["Forest","Grove"]"#)?)
    );
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn planning_cells_layer_airfield_notes_at_their_own_scale() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-airfield-{}", std::process::id()));
    let open = || {
        let mut e = demo();
        e.set_assets_root(&root);
        e.set_terrain_cells(Some(5120.));
        e.set_terrain_bounds([([-1, -1], [2, 2])]);
        e.set_camera(Vec3::new(-8., 0., -8.), 0., -1.5, 80.);
        e
    };
    let mut e = open();
    e.drive(r#"{"do":"cells"}"#)?;
    e.drive(r#"{"do":"cells","grid":"detail","mark":[-1,-1]}"#)?;
    e.drive(r#"{"do":"cells","group":"save","name":"Airfield"}"#)?;
    click(&mut e, 269., 173., &|_| None);
    click(&mut e, 350., 133., &|_| None);
    for (x, size) in [(125., 128), (200., 64), (280., 32), (350., 16)] {
        click(&mut e, x, 133., &|_| None);
        assert_eq!(
            context(&mut e)
                .get("marked_cells")
                .and_then(|m| m.get("grid_m"))
                .and_then(Value::as_f64),
            Some(f64::from(size))
        );
    }
    click(&mut e, 640., 360., &|_| Some(0.));
    e.drive(r#"{"do":"cells","group":"save","name":"Tower"}"#)?;
    click(&mut e, 300., 260., &|_| None);
    click(&mut e, 350., 175., &|_| None);
    click(&mut e, 640., 360., &|_| Some(0.));
    e.input(&EditorInput {
        keys: "ATC"
            .chars()
            .map(genos_editor_dock::EditorKey::Char)
            .chain([genos_editor_dock::EditorKey::Enter])
            .collect(),
        ..EditorInput::default()
    })?;
    e.drive(r#"{"do":"cells","clear":true,"grid":64,"at":[-8,-8]}"#)?;
    e.drive(r#"{"do":"cells","group":"note","name":"Airfield","to":"Apron"}"#)?;
    let mut e = open();
    assert!(e.drive(r#"{"do":"cells","grid":126}"#).is_err());
    e.drive(r#"{"do":"cells","grid":16,"at":[-8,-8]}"#)?;
    e.drive(r#"{"do":"ask","text":"Place this building"}"#)?;
    e.drive(r#"{"do":"cells","clear":true,"at":[-17,-8]}"#)?;
    let live = context(&mut e);
    let layers = |v: &Value| {
        v.get("marked_cells")
            .and_then(|m| m.get("layers"))
            .and_then(Value::as_array)
            .expect("layers")
            .to_vec()
    };
    let snap = layers(&live.get("requests").and_then(Value::as_array).expect("Ask")[0]);
    assert_eq!(snap.len(), 2);
    for (g, (size, text)) in snap.iter().zip([(64, "Apron"), (16, "ATC")]) {
        let notes = g.get("notes").and_then(Value::as_array).expect("notes");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].get("cell_m").and_then(Value::as_i64), Some(size));
        assert_eq!(notes[0].get("text").and_then(Value::as_str), Some(text));
    }
    assert_eq!(layers(&live).len(), 1);
    e.drive(r#"{"do":"cells","grid":128,"mark":[-1,-1]}"#)?;
    assert_eq!(layers(&context(&mut e)).len(), 2);
    assert!(e
        .drive(r#"{"do":"cells","grid":32,"mark":[-1,-1]}"#)
        .is_err());
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}
