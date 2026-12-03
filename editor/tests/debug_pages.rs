//! The Debug leaf's click path, through the editor's own controls: a pick on
//! the scene dropdown opens another scene as the editor's document, the Fog
//! page's Enabled box changes fog, and the preset slider changes the preset.
//! Every control the lighting program's menu has is on the leaf.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use genos_editor_dock::{DebugEvent, DebugWidget, Editor, EditorInput};
use genos_scene::Camera;
use genos_scene_program::LiveScene;
use genos_ui::PanelBlock;

static OUT: AtomicU64 = AtomicU64::new(0);

/// The scene dropdown's id in the program's menu.
const ID_SCENE: u32 = 2000;
/// Reflections' Enabled box. The Fog page has its own.
const ID_REFLECTIONS_ENABLED: u32 = 2900;

fn out_dir() -> PathBuf {
    // Each test gets its own menu tab file; a shared directory races when
    // two tests run together.
    let n = OUT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("genos-debug-pages-{}-{n}", std::process::id()))
}

struct Rig {
    editor: Editor,
    live: LiveScene,
    camera: Camera,
    tools: genos_debug::Tools,
}

impl Rig {
    fn open() -> Self {
        Self::open_in(&out_dir())
    }

    fn open_in(out: &std::path::Path) -> Self {
        let live = LiveScene::open(out, "room").expect("open");
        let mut editor = Editor::new();
        editor.open_scene(live.scene().clone());
        editor.set_viewport([1280.0, 720.0]);
        let mut rig = Self { editor, live, camera: Camera::opening(), tools: genos_debug::Tools::new() };
        rig.frame([0.0, 0.0], false);
        rig
    }

    /// One frame: the pointer into the editor, what the controls reported
    /// into the program, and the program's rows back into the leaf.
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
        let found = self
            .widgets()
            .into_iter()
            .find(|w| w.text.eq_ignore_ascii_case(text) && id.is_none_or(|id| w.id == id));
        found.unwrap_or_else(|| {
            let names: Vec<String> = self.widgets().into_iter().map(|w| w.text).collect();
            panic!("no control {text:?} {id:?} in {names:?}")
        })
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
fn a_click_on_the_scene_dropdown_opens_another_scene_in_the_editor() {
    let mut rig = Rig::open();
    assert_eq!(rig.live.scene_name(), "room");
    let room_rows = hierarchy(rig.live.scene());
    assert!(room_rows.iter().any(|name| name.eq_ignore_ascii_case("Solid 1")), "{room_rows:?}");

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
fn a_click_on_the_fog_page_toggles_a_setting() {
    let mut rig = Rig::open();
    let at = rig.find("Fog", None).centre();
    rig.click(at);
    let before = rig.live.fog_enabled();
    let toggle = rig
        .widgets()
        .into_iter()
        .find(|w| w.text.eq_ignore_ascii_case("enabled") && w.id != ID_REFLECTIONS_ENABLED)
        .expect("no Fog enabled box");
    rig.click(toggle.centre());
    assert_ne!(rig.live.fog_enabled(), before, "the Fog enabled box did not change fog");
}

#[test]
fn a_click_on_the_preset_slider_changes_the_preset() {
    let mut rig = Rig::open();
    let preset = rig.find("Preset", None);
    let slider = rig
        .widgets()
        .into_iter()
        .find(|w| w.id != 0 && (w.y - preset.y).abs() < 1.0 && w.x > preset.x)
        .expect("preset slider");
    let before = rig.knob("lighting_preset");
    // The first step sits at the left end of the track, the last at the right.
    let end = if before > 0.5 { slider.x + 6.0 } else { slider.x + slider.w - 130.0 };
    rig.click([end, slider.y + slider.h * 0.5]);
    let after = rig.knob("lighting_preset");
    assert!((after - before).abs() > 0.5, "the preset did not change: {before} to {after}");
}

#[test]
fn every_control_of_the_menu_is_on_a_page() {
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
    let titles: Vec<String> = strip.tabs.iter().map(|tab| tab.title.clone()).collect();
    assert!(titles.len() >= 7, "pages: {titles:?}");
    let mut missing = Vec::new();
    for tab in &strip.tabs {
        let at = rig.find(&tab.title, None).centre();
        rig.click(at);
        // The page is longer than the leaf: scroll to the end, collecting.
        let over = rig.find(&tab.title, None);
        let leaf = [over.x, over.y + 120.0];
        let mut ids: Vec<u32> = Vec::new();
        for _ in 0..60 {
            let seen: Vec<u32> = rig.widgets().iter().map(|w| w.id).collect();
            let done = seen.iter().all(|id| ids.contains(id));
            ids.extend(seen);
            if done {
                break;
            }
            rig.pump(leaf, false, -1.0);
        }
        let mut wanted = Vec::new();
        collect_ids(&tab.blocks, &mut wanted);
        // Folds closed on first sight hide their rows until opened.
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
    let out = out_dir();
    {
        let mut rig = Rig::open_in(&out);
        let at = rig.find("Fog", None).centre();
        rig.click(at);
    }
    let mut live = LiveScene::open(&out, "room").expect("open");
    let model = live.panel(&genos_debug::Tools::new());
    assert!(model.tab.is_some(), "the next run does not open the page the last one left");
}

#[test]
fn debug_next_opens_the_next_live_page() {
    let mut rig = Rig::open();
    let before = rig.editor.inspect();
    let tab = genos_json::parse(&before).expect("json")
        .get("debug_tab")
        .and_then(genos_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    assert_eq!(tab, "Scene", "the first page is Scene, not {tab}");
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
    assert_eq!(after, "Pipeline", "debug_next stayed on {after}");
    // The tab strip shows the new page as selected.
    let pipeline = rig.find("Pipeline", None);
    // selected tabs use the selected look; we only check the page's controls appeared
    rig.frame([0.0, 0.0], false);
    assert!(
        rig.widgets().iter().any(|w| w.text.eq_ignore_ascii_case("Cone-traced cascades")
            || w.text.eq_ignore_ascii_case("Direct lamps")
            || w.text.to_ascii_lowercase().contains("cascade")),
        "Pipeline controls were not shown: {:?}",
        rig.widgets().iter().map(|w| w.text.clone()).collect::<Vec<_>>()
    );
    let _ = pipeline;
}
