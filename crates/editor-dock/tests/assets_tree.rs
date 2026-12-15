//! Find and the agent's asset tree share the selected asset.
//! An agent can search and expand folders without taking over Find.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::fs;
use std::path::PathBuf;

use genos_editor_dock::{Editor, EditorInput, EditorKey};
use genos_json::Value;

struct Project {
    editor: Editor,
    dir: PathBuf,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn project(name: &str) -> Project {
    let dir = std::env::temp_dir().join(format!("genos_assets_tree_{name}_{}", std::process::id()));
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
    let mut project = Project { editor, dir };
    project.tree(r#"{"companions":true}"#);
    project
}

impl Project {
    fn tree(&mut self, args: &str) -> Value {
        self.editor.asset_tree_call(&genos_json::parse(args).expect("json")).expect("tree")
    }

    /// Each row as `depth label count`, with `>` or `v` before a folder.
    fn lines(&mut self) -> Vec<String> {
        let tree = self.tree("{}");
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
fn a_search_keeps_the_previous_folder_state() {
    let mut project = project("fold");
    assert_eq!(project.lines(), ["v assets 6", "  > meshes 5", "  > textures 1"]);
    project.tree(r#"{"expand":["assets/meshes"]}"#);
    assert_eq!(project.lines(), ["v assets 6", "  v meshes 5", "    > m4 2", "    > soldier 2", "    pistol.gmesh 1", "  > textures 1"]);
    project.tree(r#"{"expand":["assets/meshes/m4"]}"#);
    let expanded = project.lines();
    assert_eq!(expanded[3], "      m4_body.gmesh 1");
    project.tree(r#"{"search":"brick"}"#);
    assert_eq!(project.lines(), ["v assets/textures 1", "  brick.png 1"]);
    project.tree(r#"{"search":""}"#);
    assert_eq!(project.lines(), expanded);
    project.tree(r#"{"collapse":["assets/meshes"]}"#);
    assert_eq!(project.lines(), ["v assets 6", "  > meshes 5", "  > textures 1"]);
}

#[test]
fn find_selects_an_asset_without_replacing_the_agents_tree_search() {
    let mut project = project("keys");
    project.tree(r#"{"kind":"texture","search":"brick"}"#);
    project.editor.drive(r#"{"do":"find","scope":"assets","query":"gmesh"}"#).expect("find");
    project.editor.input(&EditorInput {
        keys: vec![EditorKey::Down, EditorKey::Enter],
        ..EditorInput::default()
    }).expect("choose second mesh");
    let tree = project.tree("{}");
    assert_eq!(tree.get("selected").and_then(Value::as_str), Some("assets/meshes/m4/m4_body.gmesh"));
    assert_eq!(project.lines(), ["v assets/textures 1", "  brick.png 1"]);
    let inspect = genos_json::parse(&project.editor.inspect()).expect("inspect");
    let panel = inspect.get("workspace").and_then(|w| w.get("panel"));
    assert_eq!(panel.and_then(Value::as_str), Some("inspect"));
}

#[test]
fn the_agent_can_filter_search_and_select_an_asset() {
    let mut project = project("agent");
    let reply = project.tree(r#"{"kind":"texture","search":"alb","collapse":["assets/meshes/soldier"]}"#);
    assert_eq!(reply.get("matches").and_then(Value::as_i64), Some(2));
    assert_eq!(project.lines(), ["v assets/meshes 2", "  v m4 1", "    m4_body_albedo.png 1", "  > soldier 1"]);
    assert!(project.editor.asset_tree_call(&genos_json::parse(r#"{"kinds":"mesh"}"#).expect("json")).is_err());
    project.editor.drive(r#"{"do":"asset_tree","search":"","kind":"all","select":"assets/textures/brick.png"}"#).expect("drive");
    let inspect = genos_json::parse(&project.editor.inspect()).expect("inspect");
    assert_eq!(inspect.get("selected_asset").and_then(Value::as_str), Some("assets/textures/brick.png"));
    assert_eq!(inspect.get("assets").and_then(|a| a.get("rows")).and_then(Value::as_i64), Some(4));
}
