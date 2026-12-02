//! Headless stage-1 checks: selection, debug rows, tabs, and menu labels.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{
    check_key, f_key_only, fit_tab, parse_menu, prove, setting_keys, tab_keeps_words, Editor,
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

#[test]
fn debug_rows_match_the_menu_file() {
    let text = include_str!("../../../crates/scene-program/menu.txt");
    let disk = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../scene-program/menu.txt"
    ))
    .expect("menu.txt");
    assert_eq!(text, disk);
    let pages = parse_menu(text).expect("menu");
    let editor = Editor::new();
    assert_eq!(editor.debug_settings(), setting_keys(&pages));
    assert!(editor.debug_settings().contains(&"scene".to_string()));
    assert!(editor.debug_settings().contains(&"lighting_gi".to_string()));
}

#[test]
fn menu_labels_and_f_keys_follow_the_rules() {
    assert!(f_key_only("F5"));
    assert!(f_key_only("F12"));
    assert!(!f_key_only("Ctrl+Shift+P"));
    assert!(check_key("F1").is_err());
    assert!(check_key("Ctrl+O").is_ok());
    let narrow = fit_tab("Hierarchy", 20.0);
    assert_eq!(narrow, "…");
    assert!(tab_keeps_words("Hierarchy", &narrow));
    assert!(tab_keeps_words(
        "World cache",
        &fit_tab("World cache", 200.0)
    ));
    let editor = Editor::new();
    editor.check_tabs([200.0, 160.0]).expect("tabs");
    genos_editor_dock::check_commands(
        &parse_menu(include_str!("../../../crates/scene-program/menu.txt")).expect("menu"),
    )
    .expect("commands");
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
    let leaves = report
        .get("leaves")
        .and_then(Value::as_array)
        .expect("leaves");
    let hierarchy = leaves
        .iter()
        .find(|leaf| leaf.get("name").and_then(Value::as_str) == Some("hierarchy"))
        .expect("hierarchy");
    let x = hierarchy.get("x").and_then(Value::as_f64).expect("x") + 4.0;
    let y = hierarchy.get("y").and_then(Value::as_f64).expect("y") + 4.0;
    let text = format!(r#"{{"do":"pointer","x":{x},"y":{y},"down":true}}"#);
    editor.drive(&text).expect("pointer");
    let after = genos_json::parse(&editor.inspect()).expect("json");
    let kind = after
        .get("inspector_kind")
        .and_then(Value::as_str)
        .expect("kind");
    assert_eq!(kind, "floor");
}
