//! The docked Assets panel as a person and an agent use it: a folder tree
//! that opens and closes, a fuzzy search typed into its box, the kind filter,
//! the arrow keys, and the minimum width.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::fs;
use std::path::PathBuf;

use genos_editor_dock::{Editor, EditorInput, EditorKey};
use genos_json::Value;

const VIEW: [f32; 2] = [1280.0, 720.0];
/// Filter bar, search box and gap above the first row, as the panel lays out.
const LIST_TOP: f32 = 24.0 + 22.0 + 4.0;
const ROW_H: f32 = 20.0;

struct Pane {
    editor: Editor,
    content: [f32; 4],
    now_ms: u64,
    dir: PathBuf,
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn number(value: &Value, key: &str) -> f32 {
    value.get(key).and_then(Value::as_f64).map(|n| format!("{n}").parse().expect("a number")).expect(key)
}

fn pane(name: &str) -> Pane {
    let dir = std::env::temp_dir().join(format!("genos_dock_assets_tree_{name}"));
    let _ = fs::remove_dir_all(&dir);
    for file in [
        "assets/meshes/m4/m4_body.gmesh",
        "assets/meshes/m4/m4_body_albedo.png",
        "assets/meshes/soldier/soldier.gmesh",
        "assets/meshes/soldier/soldier_albedo.png",
        "assets/meshes/pistol.gmesh",
        "assets/textures/brick.png",
    ] {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        fs::write(&path, b"x").expect("file");
    }
    let mut editor = Editor::new();
    editor.set_assets_root(&dir);
    editor.set_viewport(VIEW);
    // These tests drive the tree itself, so the maps stay rows of their own
    // (the panel folds companion files by default; assets_pane's own test covers that).
    editor.asset_tree_call(&genos_json::parse(r#"{"companions":true}"#).expect("json")).expect("companions");
    let inspect = genos_json::parse(&editor.inspect()).expect("inspect");
    let leaf = inspect
        .get("leaves")
        .and_then(Value::as_array)
        .and_then(|leaves| leaves.iter().find(|leaf| leaf.get("name").and_then(Value::as_str) == Some("assets")))
        .expect("an assets leaf")
        .clone();
    let content = [number(&leaf, "x"), number(&leaf, "y"), number(&leaf, "w"), number(&leaf, "h")];
    Pane { editor, content, now_ms: 1000, dir }
}

impl Pane {
    fn frame(&mut self, x: f32, y: f32, left: bool, keys: Vec<EditorKey>) {
        self.now_ms += 16;
        let input = EditorInput { x, y, buttons: [left, false, false], keys, now_ms: self.now_ms, ..EditorInput::default() };
        self.editor.input(&input).expect("input");
    }

    fn click(&mut self, x: f32, y: f32) {
        self.frame(x, y, true, Vec::new());
        self.frame(x, y, false, Vec::new());
        self.now_ms += 1000;
    }

    fn click_row(&mut self, row: usize) {
        let y = self.content[1] + LIST_TOP + ROW_H * f32::from(u8::try_from(row).expect("a row")) + ROW_H / 2.0;
        self.click(self.content[0] + 60.0, y);
    }

    fn keys(&mut self, keys: Vec<EditorKey>) {
        self.frame(self.content[0] + 60.0, self.content[1] + 30.0, false, keys);
    }

    fn type_text(&mut self, text: &str) {
        self.keys(text.chars().map(EditorKey::Char).collect());
    }

    fn tree(&mut self) -> Value {
        self.editor.asset_tree_call(&genos_json::parse("{}").expect("json")).expect("tree")
    }

    /// Each row as `depth label count`, with `>` or `v` before a folder.
    fn lines(&mut self) -> Vec<String> {
        let tree = self.tree();
        tree.get("rows")
            .and_then(Value::as_array)
            .expect("rows")
            .iter()
            .map(|row| {
                let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
                let depth = usize::try_from(row.get("depth").and_then(Value::as_i64).unwrap_or(0)).unwrap_or(0);
                let mark = match (text("kind").as_str(), row.get("open").and_then(Value::as_bool)) {
                    ("folder", Some(true)) => "v ",
                    ("folder", _) => "> ",
                    _ => "",
                };
                format!("{}{mark}{} {}", "  ".repeat(depth), text("label"), row.get("count").and_then(Value::as_i64).unwrap_or(0))
            })
            .collect()
    }
}

#[test]
fn the_assets_leaf_is_wide_enough_for_the_tree_and_never_takes_half_a_small_window() {
    let mut editor = Editor::new();
    editor.set_viewport(VIEW);
    let width = |editor: &Editor, view| editor.leaf_widths(view).into_iter().find(|(title, _)| title == "Assets").map(|(_, w)| w).expect("assets");
    assert!(width(&editor, VIEW) >= 384.0, "assets {}", width(&editor, VIEW));
    editor.set_viewport([600.0, 400.0]);
    assert!(width(&editor, [600.0, 400.0]) <= 300.0, "assets {}", width(&editor, [600.0, 400.0]));
}

#[test]
fn a_click_on_a_folder_opens_and_closes_it_and_the_state_stays_for_the_session() {
    let mut pane = pane("fold");
    assert_eq!(pane.lines(), ["v assets 6", "  > meshes 5", "  > textures 1"]);
    pane.click_row(1);
    assert_eq!(pane.lines(), ["v assets 6", "  v meshes 5", "    > m4 2", "    > soldier 2", "    pistol.gmesh 1", "  > textures 1"]);
    pane.click_row(2);
    assert_eq!(pane.lines()[3], "      m4_body.gmesh 1");
    // A search and its end leave the folders as they were.
    pane.click(pane.content[0] + 60.0, pane.content[1] + 30.0);
    pane.type_text("brick");
    assert_eq!(pane.lines(), ["v assets/textures 1", "  brick.png 1"]);
    pane.keys(vec![EditorKey::Clear]);
    assert_eq!(pane.lines().len(), 8);
    pane.click_row(1);
    assert_eq!(pane.lines(), ["v assets 6", "  > meshes 5", "  > textures 1"]);
}

#[test]
fn typing_searches_with_the_kind_filter_and_letters_do_not_reach_the_editor_keys() {
    let mut pane = pane("search");
    pane.click(pane.content[0] + 60.0, pane.content[1] + 30.0);
    let tree = pane.tree();
    assert_eq!(tree.get("focus").and_then(Value::as_str), Some("search"));
    // W, E and R would change the gizmo mode if the editor saw them.
    let mode = pane.editor.gizmo_mode();
    pane.type_text("wer");
    assert_eq!(pane.editor.gizmo_mode(), mode);
    assert!(pane.lines().is_empty(), "no path has a w");
    pane.keys(vec![EditorKey::Backspace; 3]);
    pane.type_text("m4");
    assert_eq!(pane.lines(), ["v assets/meshes/m4 2", "  m4_body.gmesh 1", "  m4_body_albedo.png 1"]);
    // The Mesh filter keeps the search.
    pane.click(pane.content[0] + 70.0, pane.content[1] + 10.0);
    assert_eq!(pane.lines(), ["v assets/meshes/m4 1", "  m4_body.gmesh 1"]);
    // Down walks into the hits and selects the first asset.
    pane.click(pane.content[0] + 60.0, pane.content[1] + 30.0);
    pane.keys(vec![EditorKey::Down, EditorKey::Down]);
    let tree = pane.tree();
    assert_eq!(tree.get("selected").and_then(Value::as_str), Some("assets/meshes/m4/m4_body.gmesh"));
    // Escape clears the search, then a second Escape gives the keys back.
    pane.keys(vec![EditorKey::Clear]);
    assert_eq!(pane.tree().get("search").and_then(Value::as_str), Some(""));
    pane.keys(vec![EditorKey::Clear]);
    assert_eq!(pane.tree().get("focus").and_then(Value::as_str), Some("none"));
}

#[test]
fn the_arrow_keys_open_close_and_walk_the_tree() {
    let mut pane = pane("keys");
    pane.click_row(1);
    pane.click_row(1);
    // Focus is on the tree, the cursor on meshes (closed again).
    pane.keys(vec![EditorKey::Right]);
    assert_eq!(pane.lines()[1], "  v meshes 5");
    pane.keys(vec![EditorKey::Right, EditorKey::Right]);
    let tree = pane.tree();
    assert_eq!(tree.get("cursor").and_then(Value::as_str), Some("assets/meshes/m4"));
    assert_eq!(pane.lines()[3], "      m4_body.gmesh 1");
    pane.keys(vec![EditorKey::Down, EditorKey::Down, EditorKey::Left]);
    assert_eq!(pane.tree().get("cursor").and_then(Value::as_str), Some("assets/meshes/m4"));
    pane.keys(vec![EditorKey::Left]);
    assert_eq!(pane.lines()[2], "    > m4 2");
}

#[test]
fn an_agent_sets_the_same_state_over_the_tool_and_sees_the_same_rows() {
    let mut pane = pane("agent");
    let reply = pane
        .editor
        .asset_tree_call(&genos_json::parse(r#"{"kind":"texture","search":"alb","collapse":["assets/meshes/soldier"]}"#).expect("json"))
        .expect("tree");
    assert_eq!(reply.get("matches").and_then(Value::as_i64), Some(2));
    assert_eq!(pane.lines(), ["v assets/meshes 2", "  v m4 1", "    m4_body_albedo.png 1", "  > soldier 1"]);
    assert!(pane.editor.asset_tree_call(&genos_json::parse(r#"{"kinds":"mesh"}"#).expect("json")).is_err());
    pane.editor.drive(r#"{"do":"asset_tree","search":"","kind":"all","select":"assets/textures/brick.png"}"#).expect("drive");
    let inspect = genos_json::parse(&pane.editor.inspect()).expect("inspect");
    assert_eq!(inspect.get("selected_asset").and_then(Value::as_str), Some("assets/textures/brick.png"));
    assert_eq!(inspect.get("assets").and_then(|a| a.get("rows")).and_then(Value::as_i64), Some(4));
}
