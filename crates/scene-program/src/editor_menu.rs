//! The editor's Game and scene panel keeps 16 controls, a Scope fold of the
//! seven weapon-optic rows, and a Limits tab of ten joint-limit controls for
//! the mesh viewer. The lighting program
//! keeps all of menu.txt. Nothing the editor drops may become unreachable:
//! each one still has an MCP command.

use genos_scene::Scene;

use super::menu_layout::{editor_layout, parse_menu_layout, MenuLine};
use super::LiveScene;

/// menu.txt's own rows, kept for the editor under another name.
const KEPT: [(&str, &str); 16] = [
    ("Scene", "scene"),
    ("Scene", "checkpoint"),
    ("Scene", "view"),
    ("Scene", "lighting_preset"),
    ("Scene", "sky"),
    ("Info", "review"),
    ("Pipeline", "lighting_emissive"),
    ("Reflections", "enabled"),
    ("Reflections", "water"),
    ("Output", "hdr_bloom"),
    ("Fog", "enabled"),
    ("Perf", "fps"),
    ("Perf", "stall"),
    ("Perf", "gi_passes"),
    ("Perf", "gi_work"),
    ("Fog", "fog_ms"),
];

/// The lighting menu's rows that are not the mesh viewer's, as (tab, setting).
fn lighting_rows() -> Vec<(String, String)> {
    let menu = parse_menu_layout(include_str!("../menu.txt")).expect("menu.txt");
    menu.into_iter()
        .filter(|line| {
            line.tab.as_deref() != Some("Mesh") && !matches!(line.section.as_str(), "mesh_objects" | "mesh_replay")
        })
        .map(|MenuLine { tab, setting, .. }| (tab.unwrap_or_default(), setting))
        .collect()
}

/// How a client reaches a setting the editor panel no longer shows.
enum Path {
    /// A host knob, listed and set by the `knobs` command.
    Knob,
    /// A key of a settings command: the command and the key it takes.
    Key(&'static str, String),
    /// A command of its own.
    Command(&'static str),
}

fn route(tab: &str, setting: &str, knobs: &[String]) -> Path {
    if knobs.iter().any(|name| name == setting) {
        return Path::Knob;
    }
    match setting {
        "hdr_save" => Path::Command("save_hdr_to_scene"),
        "lighting_cone_reset" => Path::Command("apply_preset"),
        "menu_wheel" => Path::Key("set_menu_settings", "wheel".into()),
        "menu_keys" => Path::Key("set_menu_settings", "keys".into()),
        "fog_dispatches" | "fog_samples" | "fog_vram" | "fog_history_accepts" => Path::Command("get_fog_stats"),
        _ if setting.starts_with("hdr_") => Path::Key("set_hdr_settings", setting["hdr_".len()..].into()),
        _ if tab == "Reflections" => Path::Key("set_reflection_settings", setting.into()),
        _ if tab == "Fog" => Path::Key("set_fog_settings", setting.into()),
        _ if setting.starts_with("net_") => Path::Key("set_net_settings", setting["net_".len()..].into()),
        _ => Path::Key("set_lighting_settings", setting.into()),
    }
}

/// Whether `command` takes `key`: the settings struct behind it knows the key.
/// An empty value is refused, but only a key it does not know says "unknown".
fn takes_key(scene: &mut Scene, command: &str, key: &str) -> bool {
    let refused = match command {
        "set_hdr_settings" => scene.hdr.set_key(key, ""),
        "set_reflection_settings" => scene.reflections.set_key(key, ""),
        "set_fog_settings" => scene.fog.set_key(key, ""),
        "set_menu_settings" => scene.menu.set_key(key, ""),
        "set_net_settings" => scene.net.set_key(key, ""),
        "set_lighting_settings" => scene.lighting.set_key(key, ""),
        _ => return false,
    };
    !refused.is_err_and(|why| why.contains("unknown"))
}

#[test]
fn the_editor_panel_keeps_sixteen_controls_on_three_tabs_and_the_limits_tab() {
    let layout = editor_layout().expect("editor layout");
    // 16 kept controls, the 11 weapon-optic rows in a Scope fold, 10 limits.
    assert_eq!(layout.len(), 37, "{layout:?}");
    let mut tabs: Vec<&str> = layout.iter().filter_map(|line| line.tab.as_deref()).collect();
    tabs.dedup();
    assert_eq!(tabs, ["Scene", "Features", "Perf", "Limits"]);
}

#[test]
fn every_control_the_editor_dropped_still_has_an_mcp_path() {
    let out = std::env::temp_dir().join(format!("genos-editor-menu-{}", std::process::id()));
    let mut live = LiveScene::open(&out, "room").expect("room");
    let knobs: Vec<String> = live.host().knobs().into_iter().map(|knob| knob.name).collect();
    let commands: Vec<String> = genos_debug::commands::specs().into_iter().map(|spec| spec.name).collect();
    let mut scene = live.scene().clone();

    let all = lighting_rows();
    let dropped: Vec<&(String, String)> =
        all.iter().filter(|(tab, setting)| !KEPT.contains(&(tab.as_str(), setting.as_str()))).collect();
    assert_eq!(all.len() - dropped.len(), KEPT.len(), "a kept row is not in menu.txt");
    assert_eq!(dropped.len(), 84, "the dropped set changed: {dropped:?}");

    let mut unreachable = Vec::new();
    for (tab, setting) in dropped {
        let found = match route(tab, setting, &knobs) {
            Path::Knob => commands.iter().any(|name| name == "knobs"),
            Path::Command(name) => commands.iter().any(|known| known == name),
            Path::Key(command, key) => commands.iter().any(|known| known == command) && takes_key(&mut scene, command, &key),
        };
        if !found {
            unreachable.push(format!("{tab}/{setting}"));
        }
    }
    assert!(unreachable.is_empty(), "no MCP path for {unreachable:?}");
    std::fs::remove_dir_all(&out).ok();
}

#[test]
fn the_lighting_menu_is_whole() {
    let rows = lighting_rows();
    assert!(rows.len() >= 77, "menu.txt lost rows: {}", rows.len());
    for (tab, setting) in [("Fog", "lighting_preset"), ("Output", "hdr_save"), ("Cascades", "lighting_cone_landscape_cache_mib"), ("Cascades", "lighting_cone_reset")] {
        assert!(rows.iter().any(|row| row.0 == tab && row.1 == setting), "{tab}/{setting} left menu.txt");
    }
}

#[test]
fn the_parity_check_refuses_a_key_no_command_takes() {
    let out = std::env::temp_dir().join(format!("genos-editor-menu-neg-{}", std::process::id()));
    let mut scene = LiveScene::open(&out, "room").expect("room").scene().clone();
    std::fs::remove_dir_all(&out).ok();
    for command in ["set_hdr_settings", "set_reflection_settings", "set_fog_settings", "set_menu_settings", "set_lighting_settings"] {
        assert!(!takes_key(&mut scene, command, "no_such_key"), "{command} took a made-up key");
    }
}
