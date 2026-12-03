//! The Debug leaf's pointer path: a click on the SCENE dropdown picks another
//! scene, and the editor opens that scene as its document. A click on another
//! page still changes a setting.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use genos_editor_dock::Editor;
use genos_scene::Camera;
use genos_scene_program::DebugDock;
use genos_ui::dock::{self, Leaf};
use genos_ui::{Pointer, Rect};

static OUT: AtomicU64 = AtomicU64::new(0);

fn out_dir() -> PathBuf {
    // Each test gets its own menu tab file; a shared directory races when
    // the FOG test and the SCENE test run together.
    let n = OUT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("genos-debug-pages-{}-{n}", std::process::id()))
}

fn debug_rect(viewport: [f32; 2]) -> [f32; 4] {
    let placed = dock::layout(
        &dock::editor_tree(),
        Rect {
            x: 0.0,
            y: 0.0,
            w: viewport[0],
            h: viewport[1],
        },
    );
    let leaf = placed
        .leaves
        .iter()
        .find(|item| item.leaf == Leaf::Bottom)
        .expect("debug leaf");
    let c = leaf.content;
    [c.x, c.y, c.w, c.h]
}

fn pointer(at: [f32; 2], down: bool) -> Pointer {
    Pointer {
        x: at[0],
        y: at[1],
        down,
        ..Pointer::default()
    }
}

fn click(
    dock: &mut DebugDock,
    rect: [f32; 4],
    at: [f32; 2],
    camera: &mut Camera,
    tools: &mut genos_debug::Tools,
) {
    for down in [false, true, true, false] {
        dock.feed(rect, pointer(at, down), camera, tools)
            .expect("feed");
    }
}

fn wait_load(dock: &mut DebugDock, camera: &mut Camera) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while dock.loading() {
        assert!(Instant::now() < deadline, "scene load did not finish");
        dock.poll_load(camera).expect("load");
        std::thread::yield_now();
    }
}

fn widget<'a>(dock: &'a DebugDock, text: &str) -> &'a genos_scene_program::DebugWidget {
    let found = dock
        .widgets()
        .iter()
        .find(|widget| widget.text.eq_ignore_ascii_case(text));
    assert!(found.is_some(), "no widget {text:?} in {:#?}", names(dock));
    found.expect("widget")
}

fn names(dock: &DebugDock) -> Vec<String> {
    dock.widgets()
        .iter()
        .map(|widget| widget.text.clone())
        .filter(|text| !text.is_empty())
        .collect()
}

fn named<'a>(dock: &'a DebugDock, text: &str) -> Vec<&'a genos_scene_program::DebugWidget> {
    dock.widgets()
        .iter()
        .filter(|widget| widget.text.eq_ignore_ascii_case(text))
        .collect()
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
    let viewport = [1280.0, 720.0];
    let rect = debug_rect(viewport);
    let mut dock = DebugDock::open(&out_dir(), "room").expect("open");
    let mut camera = Camera::opening();
    let mut tools = genos_debug::Tools::new();
    dock.feed(
        rect,
        pointer([rect[0] + 8.0, rect[1] + 8.0], false),
        &mut camera,
        &mut tools,
    )
    .expect("layout");
    assert_eq!(dock.scene_name(), "room");
    let room_rows = hierarchy(dock.scene());
    assert!(
        room_rows
            .iter()
            .any(|name| name.eq_ignore_ascii_case("Solid 1")),
        "{room_rows:?}"
    );

    let at = *named(&dock, "room").last().expect("scene dropdown");
    let at = at.centre();
    click(&mut dock, rect, at, &mut camera, &mut tools);
    let choice = dock
        .widgets()
        .iter()
        .find(|item| item.text == "bounce_corner");
    assert!(
        choice.is_some(),
        "bounce_corner was not in the open list: {:?}",
        names(&dock)
    );
    let choice = choice.expect("bounce_corner");
    let picked = choice.text.clone();
    let pick_at = choice.centre();
    click(&mut dock, rect, pick_at, &mut camera, &mut tools);
    wait_load(&mut dock, &mut camera);
    assert_eq!(
        dock.scene_name(),
        picked,
        "the dropdown did not switch scene"
    );
    let rows = hierarchy(dock.scene());
    assert_ne!(
        rows, room_rows,
        "the editor hierarchy still shows the room: {rows:?}"
    );
}

#[test]
fn a_click_on_the_fog_page_toggles_a_setting() {
    let viewport = [1280.0, 720.0];
    let rect = debug_rect(viewport);
    let mut dock = DebugDock::open(&out_dir(), "room").expect("open");
    let mut camera = Camera::opening();
    let mut tools = genos_debug::Tools::new();
    dock.feed(
        rect,
        pointer([rect[0] + 8.0, rect[1] + 8.0], false),
        &mut camera,
        &mut tools,
    )
    .expect("layout");
    let at = widget(&dock, "FOG").centre();
    click(&mut dock, rect, at, &mut camera, &mut tools);
    let before = dock.fog_enabled();
    // 2900 is Reflections enabled; the Fog switch is a different id.
    let toggle = dock.widgets().iter().find(|item| {
        item.text.eq_ignore_ascii_case("enabled") && item.id != 2900 && item.w >= 20.0
    });
    assert!(
        toggle.is_some(),
        "no FOG enabled checkbox: {:?}",
        names(&dock)
    );
    let at = toggle.expect("fog enabled").centre();
    click(&mut dock, rect, at, &mut camera, &mut tools);
    assert_ne!(
        dock.fog_enabled(),
        before,
        "the FOG enabled toggle did not change"
    );
}
