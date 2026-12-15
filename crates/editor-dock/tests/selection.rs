//! An inspector may opt in to the full bill of materials.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{pick_ray, AssetKind, Editor, EditorInput, Open};
use genos_json::Value;
use genos_scene::{Model, ModelClip, ModelJoint, ModelMaterial, ModelSlot, Vec3};

const VIEW: [f32; 2] = [1280.0, 720.0];

fn show_details(editor: &mut Editor) {
    let patch = genos_json::parse(r#"{"action":"apply","patch":{"inspectors":{
        "model":[{"bind":"object.details"}],
        "wall":[{"bind":"object.details"}],
        "solid":[{"bind":"object.details"}]
    }}}"#).expect("details layout");
    editor.ui_call(&patch).expect("apply details layout");
}

fn bill(editor: &Editor) -> Vec<(String, String, Option<String>)> {
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report
        .get("bill")
        .and_then(Value::as_array)
        .expect("bill")
        .iter()
        .map(|row| {
            let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_string);
            (
                text("label").expect("label"),
                text("value").expect("value"),
                text("opens"),
            )
        })
        .collect()
}

fn value_of(rows: &[(String, String, Option<String>)], label: &str) -> String {
    let found = rows.iter().find(|row| row.0 == label);
    found.expect("the bill has the row").1.clone()
}

fn slot(name: &str, path: Option<&str>, image: Option<u64>) -> ModelSlot {
    ModelSlot {
        slot: name.to_string(),
        path: path.map(str::to_string),
        texcoord: 0,
        image,
    }
}

fn crate_model() -> Model {
    Model {
        name: "Crate".into(),
        asset: "assets/props/crate.glb".into(),
        source: "gltf".into(),
        translation: [1.0, 0.0, 1.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        vertices: 240,
        submeshes: 2,
        triangles: 120,
        materials: vec![
            ModelMaterial {
                name: "wood".into(),
                base_color: [1.0; 4],
                metallic: 0.0,
                roughness: 0.8,
                emissive: [0.0; 3],
                slots: vec![
                    slot("base_color", Some("tex/wood_albedo.png"), Some(0)),
                    slot("normal", None, None),
                ],
            },
            ModelMaterial {
                name: "lamp".into(),
                base_color: [1.0; 4],
                metallic: 0.0,
                roughness: 0.4,
                emissive: [3.0, 2.0, 1.0],
                slots: Vec::new(),
            },
        ],
        clips: vec![ModelClip {
            name: "open".into(),
            duration: 1.5,
            skin: Some(0),
        }],
        joints: vec![
            ModelJoint {
                name: "root".into(),
                parent: None,
            },
            ModelJoint {
                name: "lid".into(),
                parent: Some(0),
            },
        ],
        skeleton: "crate_rig".into(),
        center: [1.0, 0.5, 1.0],
        half: [0.5, 0.5, 0.5],
    }
}

fn with_model() -> Editor {
    let mut editor = Editor::new();
    editor.open_demo();
    let mut scene = editor.scene().clone();
    scene.spawn_model(crate_model()).expect("spawn");
    editor.open_scene(scene);
    editor.set_scene_name("room");
    editor.set_viewport(VIEW);
    editor
}

/// A left click. The error, if the click asked for something the editor
/// could not do.
fn press(editor: &mut Editor, at: [f32; 2], now_ms: u64) -> Option<String> {
    let mut failed = None;
    for (left, at_ms) in [(false, now_ms), (true, now_ms), (false, now_ms + 10)] {
        let result = editor.input(&EditorInput {
            x: at[0],
            y: at[1],
            buttons: [left, false, false],
            now_ms: at_ms,
            ..EditorInput::default()
        });
        if let Err(err) = result {
            failed = Some(err);
        }
    }
    failed
}

#[test]
fn a_wall_is_described_by_what_it_is_made_of() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("select");
    let rows = bill(&editor);
    assert_eq!(value_of(&rows, "Object"), "Solid 1");
    assert_eq!(value_of(&rows, "Kind"), "solid");
    assert_eq!(value_of(&rows, "Scene"), "room");
    assert_eq!(value_of(&rows, "Parent"), "Wall 1");
    assert_eq!(value_of(&rows, "Position"), "2.00 0.00 1.00");
    assert_eq!(value_of(&rows, "Material"), "flat 0.20 0.60 0.30");
    assert_eq!(value_of(&rows, "Light"), "none");
    assert_eq!(value_of(&rows, "Textures"), "none");
    assert_eq!(value_of(&rows, "Problems"), "none");
    assert!(rows.iter().all(|row| row.2.is_none()), "a plain solid opens nothing");
}

#[test]
fn a_light_says_what_lamp_it_is() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#).expect("select");
    let rows = bill(&editor);
    assert_eq!(value_of(&rows, "Light"), "point lamp");
    assert_eq!(value_of(&rows, "colour"), "1.00 0.90 0.70");
}

#[test]
fn a_model_lists_its_mesh_materials_textures_light_rig_and_problems() {
    let mut editor = with_model();
    editor.drive(r#"{"do":"select_name","name":"Crate"}"#).expect("select");
    let rows = bill(&editor);
    assert_eq!(value_of(&rows, "Mesh"), "crate.glb");
    assert_eq!(value_of(&rows, "parts"), "2");
    assert_eq!(value_of(&rows, "triangles"), "120");
    assert_eq!(value_of(&rows, "base_color"), "wood_albedo.png");
    assert_eq!(value_of(&rows, "normal"), "unbound");
    assert_eq!(value_of(&rows, "Light"), "1 of 2 glow");
    assert_eq!(value_of(&rows, "peak"), "3.00");
    assert_eq!(value_of(&rows, "Rig"), "crate_rig");
    assert_eq!(value_of(&rows, "bones"), "2");
    assert_eq!(value_of(&rows, "open"), "1.50 s");
    assert_eq!(value_of(&rows, "Problems"), "1 unbound");
    let opens: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.2.as_deref())
        .collect();
    assert_eq!(opens, ["mesh"], "only the mesh row opens");
}

#[test]
fn a_click_on_the_mesh_row_asks_for_the_mesh_view() {
    let mut editor = with_model();
    editor.drive(r#"{"do":"select_name","name":"Crate"}"#).expect("select");
    editor.run("inspect").expect("inspect");
    let at = editor.bill_pixel("Mesh").expect("mesh row on screen");
    let err = press(&mut editor, at, 1000).expect("the editor has no mesh view yet");
    assert!(err.contains("no mesh view"), "{err}");
    assert_eq!(
        editor.take_opens(),
        [Open {
            kind: AssetKind::Mesh,
            asset: "assets/props/crate.glb".into()
        }]
    );
    assert_eq!(editor.take_opens(), []);
}

#[test]
fn a_click_on_an_information_row_does_not_request_a_viewer() {
    let mut editor = with_model();
    show_details(&mut editor);
    editor.drive(r#"{"do":"select_name","name":"Crate"}"#).expect("select");
    editor.run("inspect").expect("inspect");
    let at = editor.bill_pixel("Kind").expect("kind row on screen");
    assert_eq!(press(&mut editor, at, 1000), None);
    assert_eq!(editor.take_opens(), []);
}

#[test]
fn an_agent_opens_the_mesh_with_the_same_row() {
    let mut editor = with_model();
    editor.drive(r#"{"do":"select_name","name":"Crate"}"#).expect("select");
    let err = editor
        .drive(r#"{"do":"open","label":"Mesh"}"#)
        .expect_err("the editor has no mesh view yet");
    assert!(err.contains("no mesh view"), "{err}");
    assert_eq!(editor.take_opens().len(), 1);
    let err = editor
        .drive(r#"{"do":"open","label":"Kind"}"#)
        .expect_err("a plain row opens nothing");
    assert!(err.contains("opens nothing"), "{err}");
}

#[test]
fn a_click_in_the_viewport_selects_a_model_and_the_panel_follows() {
    let mut editor = with_model();
    let at = editor.project(Vec3::new(1.0, 0.5, 1.0)).expect("model in view");
    assert_eq!(press(&mut editor, at, 0), None);
    let rows = bill(&editor);
    assert_eq!(value_of(&rows, "Object"), "Crate");
    let ray = pick_ray(
        editor.scene(),
        Vec3::new(1.0, 5.0, 1.0),
        Vec3::new(0.0, -1.0, 0.0),
    );
    assert!(ray.handle.is_some(), "the box is a target");
}

#[test]
fn dragging_across_the_panel_changes_nothing_in_the_scene() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_viewport(VIEW);
    editor.drive(r#"{"do":"select_name","name":"Wall 1"}"#).expect("select");
    show_details(&mut editor);
    let before = editor.scene().clone();
    editor.run("inspect").expect("inspect");
    let from = editor.bill_pixel("Position").expect("position row");
    let frames = [
        (from, false),
        (from, true),
        ([from[0] + 40.0, from[1]], true),
        ([from[0] + 90.0, from[1]], true),
        ([from[0] + 90.0, from[1]], false),
    ];
    for (at, left) in frames {
        editor
            .input(&EditorInput {
                x: at[0],
                y: at[1],
                buttons: [left, false, false],
                ..EditorInput::default()
            })
            .expect("input");
    }
    assert!(*editor.scene() == before, "the panel is read only");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("undo_len").and_then(Value::as_i64), Some(0));
}

#[test]
fn the_wheel_scrolls_a_long_bill_and_a_new_selection_starts_at_the_top() {
    let mut editor = with_model();
    editor.drive(r#"{"do":"select_name","name":"Crate"}"#).expect("select");
    editor.set_viewport([1280.0, 360.0]);
    show_details(&mut editor);
    editor.run("inspect").expect("inspect");
    let top = editor.bill_pixel("Object").expect("object row");
    let last = editor.bill_pixel("Problems");
    assert!(last.is_none(), "the short window cuts the bill");
    for _ in 0..30 {
        editor
            .input(&EditorInput {
                x: top[0],
                y: top[1],
                wheel: -1.0,
                ..EditorInput::default()
            })
            .expect("wheel");
    }
    assert!(editor.bill_pixel("Problems").is_some(), "scrolled to the end");
    assert!(editor.bill_pixel("Object").is_none());
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("select");
    editor.run("inspect").expect("inspect");
    assert!(editor.bill_pixel("Object").is_some());
}

#[test]
fn p_selects_the_parent_in_the_full_window_viewport() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_viewport(VIEW);
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let names: Vec<&str> = report
        .get("leaves")
        .and_then(Value::as_array)
        .expect("leaves")
        .iter()
        .filter_map(|leaf| leaf.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(names, ["viewport"]);
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("select");
    editor
        .input(&EditorInput {
            keys: vec![genos_editor_dock::EditorKey::SelectParent],
            ..EditorInput::default()
        })
        .expect("p");
    let rows = bill(&editor);
    assert_eq!(value_of(&rows, "Object"), "Wall 1");
}

#[test]
fn select_by_kind_and_name_or_id() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_viewport(VIEW);
    editor.drive(r#"{"do":"select","kind":"solid","name":"Solid 1"}"#).expect("name");
    let selected = editor.selection();
    assert_eq!(selected.len(), 1);
    let handle = selected[0];
    let id = format!("{}:{}", handle.index(), handle.generation());
    editor.drive(&format!(r#"{{"do":"select","kind":"solid","id":"{id}"}}"#)).expect("id");
    assert_eq!(editor.selection(), selected);
    let err = editor.drive(r#"{"do":"select","kind":"light","name":"Solid 1"}"#).expect_err("wrong kind");
    assert!(err.contains("solid") && err.contains("light"), "{err}");
    assert!(editor.drive(r#"{"do":"select","kind":"ghost","name":"Solid 1"}"#).is_err());
    let report = editor.select_json();
    assert_eq!(report.get("name").and_then(Value::as_str), Some("Solid 1"));
    assert_eq!(report.get("kind").and_then(Value::as_str), Some("solid"));
    assert_eq!(value_of(&bill(&editor), "Object"), "Solid 1");
}
