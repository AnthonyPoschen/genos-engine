//! Follow Settings from its shortcuts to live scene and rendering controls.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

#[path = "../../tests/scratch.rs"]
mod scratch;

use std::time::{Duration, Instant};

use genos_editor_dock::{DebugEvent, DebugWidget, Editor, EditorInput};
use genos_scene::Camera;
use genos_scene_program::LiveScene;
use genos_ui::PanelBlock;

/// The scene dropdown's id in the program's menu.
const ID_SCENE: u32 = 2000;

struct Rig {
    editor: Editor,
    live: LiveScene,
    camera: Camera,
    tools: genos_debug::Tools,
}

impl Rig {
    fn open() -> Self {
        Self::open_in(&scratch::unique_temp_dir())
    }

    fn open_in(out: &std::path::Path) -> Self {
        let live = LiveScene::open(out, "room").expect("open");
        let mut editor = Editor::new();
        editor.open_scene(live.scene().clone());
        editor.set_viewport([1280.0, 720.0]);
        editor.run("settings").expect("open Settings");
        let mut rig = Self { editor, live, camera: Camera::opening(), tools: genos_debug::Tools::new() };
        rig.frame([0.0, 0.0], false);
        rig
    }

    /// One frame: the pointer into the editor, what the controls reported
    /// into the program, and the program's rows back into Settings.
    fn frame(&mut self, at: [f32; 2], down: bool) {
        self.pump(at, down, 0.0);
    }

    fn pump(&mut self, at: [f32; 2], down: bool, wheel: f32) {
        let input = EditorInput { x: at[0], y: at[1], buttons: [down, false, false], wheel, ..EditorInput::default() };
        self.editor.input(&input).expect("input");
        let mut actions = Vec::new();
        for event in self.editor.take_debug_events() {
            match event {
                DebugEvent::Act(action) => actions.push(action),
                DebugEvent::Tab(id) => self.live.set_tab(id).expect("tab"),
                DebugEvent::Fold { id, collapsed } => self.live.set_fold(id, collapsed).expect("fold"),
            }
        }
        self.live.apply(&actions, &mut self.camera, &mut self.tools, None).expect("apply");
        let model = self.live.panel(&self.tools);
        self.editor.show_debug(model.blocks, model.tab, model.folds);
    }

    fn click(&mut self, at: [f32; 2]) {
        for down in [false, true, false] {
            self.frame(at, down);
        }
    }

    fn press(&mut self, label: &str) {
        self.click(self.find(label, None).centre());
    }

    fn wait_load(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.live.loading() {
            assert!(Instant::now() < deadline, "scene load did not finish");
            self.live.poll_load(&mut self.camera).expect("load");
            std::thread::yield_now();
        }
        self.editor.open_scene(self.live.scene().clone());
        self.frame([0.0, 0.0], false);
    }

    fn widgets(&self) -> Vec<DebugWidget> {
        self.editor.debug_widgets()
    }

    fn find(&self, text: &str, id: Option<u32>) -> DebugWidget {
        let names: Vec<String> = self.widgets().into_iter().map(|w| w.text).collect();
        let found = self
            .widgets()
            .into_iter()
            .find(|w| w.text.eq_ignore_ascii_case(text) && id.is_none_or(|id| w.id == id));
        assert!(found.is_some(), "no control {text:?} {id:?} in {names:?}");
        found.expect("control")
    }

    fn knob(&mut self, name: &str) -> f64 {
        self.live
            .host()
            .knobs()
            .into_iter()
            .find(|knob| knob.name == name)
            .expect("knob")
            .value
    }
}

fn hierarchy(scene: &genos_scene::Scene) -> Vec<String> {
    let mut editor = Editor::new();
    editor.open_scene(scene.clone());
    let json = genos_json::parse(&editor.inspect()).expect("json");
    let rows = json
        .get("rows")
        .and_then(genos_json::Value::as_array)
        .expect("rows");
    rows.iter()
        .filter_map(|row| {
            row.get("name")
                .and_then(genos_json::Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

#[test]
fn settings_home_toggles_the_live_fps_counter_without_opening_a_page() {
    let mut rig = Rig::open();
    let labels: Vec<String> = rig.widgets().into_iter().map(|w| w.text).collect();
    for visible in ["FPS counter", "Scene", "Rendering", "Performance", "Meshes", "Changes"] {
        assert!(labels.iter().any(|s| s == visible), "missing {visible} in {labels:?}");
    }
    for hidden in ["Sun", "Features", "Perf", "Limits", "Preset", "Back"] {
        assert!(!labels.iter().any(|s| s == hidden), "unexpected {hidden} in {labels:?}");
    }

    let original = rig.live.scene().fps_counter.effective().enabled;
    for expected in [!original, original] {
        rig.press("FPS counter");
        assert_eq!(rig.live.scene().fps_counter.effective().enabled, expected);
        rig.find("Performance", None);
    }
}

#[test]
fn a_click_on_the_scene_dropdown_opens_another_scene_in_the_editor() {
    let mut rig = Rig::open();
    assert_eq!(rig.live.scene_name(), "room");
    let room_rows = hierarchy(rig.live.scene());
    assert!(room_rows.iter().any(|name| name.eq_ignore_ascii_case("Solid 1")), "{room_rows:?}");

    rig.press("Scene");
    let at = rig.find("room", Some(ID_SCENE)).centre();
    rig.click(at);
    let choice = rig.find("bounce_corner", Some(ID_SCENE));
    rig.click(choice.centre());
    rig.wait_load();
    assert_eq!(rig.live.scene_name(), "bounce_corner", "the dropdown did not switch scene");
    let rows = hierarchy(rig.live.scene());
    assert_ne!(rows, room_rows, "the editor hierarchy still shows the room: {rows:?}");
}

#[test]
fn rendering_toggles_live_fog() {
    let mut rig = Rig::open();
    rig.press("Rendering");
    let before = rig.live.fog_enabled();
    rig.press("Fog");
    assert_ne!(rig.live.fog_enabled(), before, "the Fog switch did not change fog");
}

#[test]
fn a_click_on_the_preset_slider_changes_the_preset() {
    let mut rig = Rig::open();
    rig.press("Scene");
    let preset = rig.find("Preset", None);
    let slider = rig
        .widgets()
        .into_iter()
        .find(|w| w.id != 0 && (w.y - preset.y).abs() < 1.0 && w.x > preset.x)
        .expect("preset slider");
    let before = rig.knob("lighting_preset");
    // The first step sits at the left end of the track, the last at the right.
    let end = if before > 0.5 { slider.x + 3.0 } else { slider.x + slider.w - 3.0 };
    rig.click([end, slider.y + slider.h * 0.5]);
    let after = rig.knob("lighting_preset");
    assert!((after - before).abs() > 0.5, "the preset did not change: {before} to {after}");
}

#[test]
fn every_available_menu_control_is_reachable_from_settings() {
    let mut rig = Rig::open();
    let model = rig.live.panel(&rig.tools);
    let PanelBlock::Tabs(strip) = model
        .blocks
        .iter()
        .find(|block| matches!(block, PanelBlock::Tabs(_)))
        .expect("tab strip")
    else {
        unreachable!("matched a strip");
    };
    // The FPS switch is available directly on the home page.
    let home: Vec<u32> = rig.widgets().into_iter().map(|w| w.id).collect();
    let mut missing = Vec::new();
    for tab in &strip.tabs {
        let mut wanted = Vec::new();
        collect_ids(&tab.blocks, &mut wanted);
        let label = match tab.title.as_str() {
            "Features" => "Rendering",
            "Perf" => "Performance",
            "Limits" if wanted.is_empty() => {
                assert!(!rig.widgets().iter().any(|w| w.text == "Joint limits"));
                continue;
            }
            "Limits" if wanted.len() == 1 => "Scene",
            "Limits" => "Joint limits",
            title => title,
        };
        rig.press(label);
        // Scroll through the page to include controls below the fold.
        let [x, y, w, h] = rig.editor.debug_rect().expect("open Settings page");
        let panel = [x + w / 2.0, y + h / 2.0];
        let mut ids = home.clone();
        for _ in 0..60 {
            let seen: Vec<u32> = rig.widgets().iter().map(|w| w.id).collect();
            let done = seen.iter().all(|id| ids.contains(id));
            ids.extend(seen);
            if done {
                break;
            }
            rig.pump(panel, false, -1.0);
        }
        rig.press("Back");
        rig.find("FPS counter", None);
        for id in wanted {
            if !ids.contains(&id) {
                missing.push((tab.title.clone(), id));
            }
        }
    }
    assert!(missing.is_empty(), "controls with no place on a page: {missing:?}");
}

fn collect_ids(blocks: &[PanelBlock], out: &mut Vec<u32>) {
    let rows = |rows: &[genos_ui::PanelRow], out: &mut Vec<u32>| {
        for row in rows {
            out.extend(row.buttons.iter().map(|b| b.id));
            out.extend(row.checks.iter().map(|c| c.id));
            out.extend(row.slider.iter().map(|s| s.id));
            out.extend(row.dropdown.iter().map(|d| d.id));
        }
    };
    for block in blocks {
        match block {
            PanelBlock::Rows(page) => rows(page, out),
            PanelBlock::Section(section) => {
                if !section.collapsed {
                    rows(&section.rows, out);
                    collect_ids(&section.blocks, out);
                }
            }
            PanelBlock::Tabs(strip) => {
                for tab in &strip.tabs {
                    collect_ids(&tab.blocks, out);
                }
            }
        }
    }
}

#[test]
fn the_open_page_is_kept_for_the_next_run() {
    let out = scratch::unique_temp_dir();
    {
        let mut rig = Rig::open_in(&out);
        rig.press("Performance");
    }
    let mut live = LiveScene::open(&out, "room").expect("open");
    let model = live.panel(&genos_debug::Tools::new());
    assert_eq!(live.scene().menu.tab, "Perf");
    assert!(model.tab.is_some(), "the next run lost the selected page");
}

#[test]
fn debug_next_opens_the_next_live_page() {
    let mut rig = Rig::open();
    rig.press("Scene");
    let before = rig.editor.inspect();
    let tab = genos_json::parse(&before).expect("json")
        .get("debug_tab")
        .and_then(genos_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    assert_eq!(tab, "Scene");
    rig.editor.run("debug_next").expect("debug_next");
    // The event still has to reach the program so the next run keeps the page.
    let events = rig.editor.take_debug_events();
    assert!(
        events.iter().any(|event| matches!(event, DebugEvent::Tab(_))),
        "debug_next did not open a page: {events:?}"
    );
    // put the event back through the same path the window uses
    for event in events {
        if let DebugEvent::Tab(id) = event {
            rig.live.set_tab(id).expect("tab");
        }
    }
    let after = genos_json::parse(&rig.editor.inspect()).expect("json")
        .get("debug_tab")
        .and_then(genos_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    assert_eq!(after, "Features", "debug_next stayed on {after}");
    rig.frame([0.0, 0.0], false);
    assert!(rig.widgets().iter().any(|w| w.text.eq_ignore_ascii_case("Water")), "Features switches were not shown");
}

#[test]
fn a_tab_the_editor_no_longer_has_opens_the_first_page() {
    let out = scratch::unique_temp_dir();
    std::fs::create_dir_all(out.join("menu")).expect("menu dir");
    std::fs::write(out.join("menu").join("tab.txt"), "Pipeline\n").expect("old tab");
    let mut rig = Rig::open_in(&out);
    rig.frame([0.0, 0.0], false);
    let tab = genos_json::parse(&rig.editor.inspect()).expect("json")
        .get("debug_tab")
        .and_then(genos_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    assert_eq!(tab, "Scene", "an old saved tab left the panel on {tab:?}");
    rig.find("Scene", None);
}
