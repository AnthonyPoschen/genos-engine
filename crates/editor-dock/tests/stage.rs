//! Headless stage-1 checks: selection, debug rows, tabs, and menu labels.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{
    check_key, check_label, f_key_only, fit_tab, prove, tab_keeps_words, Editor, HIERARCHY_ROW_H,
};
use genos_json::Value;

#[test]
fn a_select_shows_the_same_handle_in_the_inspector() {
    prove(false).expect("stage 1");
}

#[test]
fn a_split_selection_fails_the_check() {
    let err = prove(true).expect_err("planted split");
    assert!(err.contains("inspector"), "{err}");
}

/// One data line of `menu.txt`: tab, then setting. Comments and blanks are out.
fn menu_table(text: &str) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        assert_eq!(parts.len(), 5, "{line}");
        rows.push((parts[0].to_string(), parts[4].to_string()));
    }
    rows
}

/// The drawer's tab strip: first-seen tab order, later lines of that tab appended.
fn pages_like_the_drawer(rows: &[(String, String)]) -> Vec<(String, Vec<String>)> {
    let mut pages: Vec<(String, Vec<String>)> = Vec::new();
    for (tab, setting) in rows {
        if let Some(page) = pages.iter_mut().find(|page| &page.0 == tab) {
            page.1.push(setting.clone());
        } else {
            pages.push((tab.clone(), vec![setting.clone()]));
        }
    }
    pages
}

#[test]
fn debug_rows_match_the_menu_file() {
    let text = include_str!("../../../crates/scene-program/menu.txt");
    let disk = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../scene-program/menu.txt"
    ))
    .expect("menu.txt");
    assert_eq!(text, disk);
    let table = menu_table(text);
    let pages = pages_like_the_drawer(&table);
    let editor = Editor::new();
    let flat: Vec<String> = pages.iter().flat_map(|(_, rows)| rows.clone()).collect();
    assert_eq!(editor.debug_settings(), flat);
    assert_eq!(
        editor.page_titles(),
        pages
            .iter()
            .map(|(title, _)| title.clone())
            .collect::<Vec<_>>()
    );
    let scene = pages.iter().find(|page| page.0 == "Scene").expect("Scene");
    assert_eq!(
        scene.1,
        ["scene", "checkpoint", "view", "lighting_preset", "sky"]
    );
    assert_eq!(pages.iter().filter(|page| page.0 == "Perf").count(), 1);
    let perf = pages.iter().find(|page| page.0 == "Perf").expect("Perf");
    let effort = perf
        .1
        .iter()
        .position(|setting| setting == "lighting_full_effort")
        .expect("effort");
    let fps = perf
        .1
        .iter()
        .position(|setting| setting == "fps")
        .expect("fps");
    assert!(effort < fps, "the later Perf block stays on the Perf page");
}

#[test]
fn menu_labels_and_f_keys_follow_the_rules() {
    assert!(f_key_only("F5"));
    assert!(f_key_only("F12"));
    assert!(f_key_only("key_f1"));
    assert!(f_key_only("key_f12"));
    assert!(!f_key_only("Ctrl+Shift+P"));
    assert!(!f_key_only("Ctrl+F1"));
    assert!(check_key("F1").is_err());
    assert!(check_key("key_f5").is_err());
    assert!(check_key("Ctrl+O").is_ok());
    assert!(check_key("Ctrl+F1").is_ok());
    assert!(check_label("Save the scene.").is_err());
    assert!(check_label("Open demo").is_ok());
    assert!(check_label(&"x".repeat(25)).is_err());
    let narrow = fit_tab("Hierarchy", 20.0);
    assert_eq!(narrow, "…");
    assert!(tab_keeps_words("Hierarchy", &narrow));
    // Four cells fit "Hier" and not "Hier…". The label stays whole.
    assert_eq!(fit_tab("Hierarchy", 48.0), "…");
    assert_eq!(fit_tab("World cache", 80.0), "World…");
    assert!(tab_keeps_words(
        "World cache",
        &fit_tab("World cache", 200.0)
    ));
    let editor = Editor::new();
    editor.check_tabs([200.0, 160.0]).expect("tabs");
    genos_editor_dock::check_commands(
        &genos_editor_dock::parse_menu(include_str!("../../../crates/scene-program/menu.txt"))
            .expect("menu"),
    )
    .expect("commands");
}

#[test]
fn a_ratio_past_either_end_clamps_to_that_end() {
    assert!((genos_ui::dock::clamp_ratio(0.01) - 0.15).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(2.0) - 0.85).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(f32::INFINITY) - 0.85).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(f32::NEG_INFINITY) - 0.15).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(f32::NAN) - 0.15).abs() < 0.001);
}

#[test]
fn a_stale_handle_is_rejected_and_a_snapshot_restores() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.remember();
    let before = editor.inspect();
    editor
        .drive(r#"{"do":"select","index":99,"generation":1}"#)
        .expect_err("stale");
    editor
        .drive(r#"{"do":"select_name","name":"Light 1"}"#)
        .expect("light");
    editor.restore();
    let after = genos_json::parse(&editor.inspect()).expect("json");
    let before = genos_json::parse(&before).expect("json");
    assert_eq!(after.get("selection"), before.get("selection"));
    assert_eq!(after.get("frame"), before.get("frame"));
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let rejects = report
        .get("stale_rejects")
        .and_then(Value::as_i64)
        .expect("counter");
    assert_eq!(rejects, 1);
}

#[test]
fn a_pointer_on_a_row_selects_that_handle() {
    let mut editor = Editor::new();
    editor.open_demo();
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(
        report.get("inspector_kind").and_then(Value::as_str),
        Some("floor")
    );
    let rows = report.get("rows").and_then(Value::as_array).expect("rows");
    let solid_at = rows
        .iter()
        .position(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1"))
        .expect("solid row");
    let leaves = report
        .get("leaves")
        .and_then(Value::as_array)
        .expect("leaves");
    let hierarchy = leaves
        .iter()
        .find(|leaf| leaf.get("name").and_then(Value::as_str) == Some("hierarchy"))
        .expect("hierarchy");
    let x = hierarchy.get("x").and_then(Value::as_f64).expect("x") + 4.0;
    let row = f64::from(u32::try_from(solid_at).expect("row index"));
    let y = hierarchy.get("y").and_then(Value::as_f64).expect("y")
        + row * f64::from(HIERARCHY_ROW_H)
        + 4.0;
    let text = format!(r#"{{"do":"pointer","x":{x},"y":{y},"down":true}}"#);
    editor.drive(&text).expect("pointer");
    let after = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(
        after.get("inspector_kind").and_then(Value::as_str),
        Some("solid")
    );
    let solid = rows
        .iter()
        .find(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1"))
        .expect("solid");
    assert_eq!(
        after.get("selection").and_then(|value| value.get("index")),
        solid.get("index")
    );
    assert_eq!(
        after
            .get("inspector")
            .and_then(|value| value.get("generation")),
        solid.get("generation")
    );
}
