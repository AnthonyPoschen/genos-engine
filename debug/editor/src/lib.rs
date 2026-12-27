//! Headless check for the editor window.
//!
//! The binary writes `metrics.json` under `./genos-debug/editor/` unless
//! `--out` names another directory. It does not open a window.

use std::fs;
use std::path::{Path, PathBuf};

use genos_editor_dock::{Editor, EditorInput};
use genos_json::Value;

/// Arguments for `genos-editor-debug`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Open the demo scene, select an object, and check the selection panel.
    pub check: bool,
    /// Directory for `metrics.json`. `None` is `./genos-debug/editor`.
    pub out: Option<PathBuf>,
    /// Print the usage text.
    pub help: bool,
}

/// Usage text. `--help` prints this and exits 0.
pub const USAGE: &str = "\
genos-editor-debug: headless editor check

  --check            find, pin, inspect a light and choose a color, discard, queue, preview and reload a drag, undo, and pick
  --out DIR          write metrics.json here (default ./genos-debug/editor)
  -h, --help         this text

GENOS_EDITOR_OUT applies only when --out was omitted. The argument wins when
both are set. A passing --check writes metrics.json and exits 0. The directory is not under $HOME unless that path was passed in.
";

/// Parse `args`, which are the process arguments after the program name.
///
/// # Errors
///
/// An unknown flag or a missing `--out` directory.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        check: false,
        out: None,
        help: false,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => options.help = true,
            "--check" => options.check = true,
            "--out" => {
                let Some(dir) = args.next() else {
                    return Err("--out needs a directory".into());
                };
                options.out = Some(PathBuf::from(dir));
            }
            other => return Err(format!("unknown argument {other}\n\n{USAGE}")),
        }
    }
    Ok(options)
}

/// Fill an omitted `--out` from `GENOS_EDITOR_OUT`.
///
/// # Errors
///
/// The variable is set and empty.
#[allow(
    clippy::disallowed_methods,
    reason = "GENOS_EDITOR_OUT mirrors --out and is read only when that argument was omitted"
)]
pub fn apply_env(options: &mut Options) -> Result<(), String> {
    if options.out.is_some() {
        return Ok(());
    }
    let Ok(value) = std::env::var("GENOS_EDITOR_OUT") else {
        return Ok(());
    };
    apply_mirror(options, Some(value))
}

/// Apply a mirrored output directory. `None` leaves `options.out` alone.
///
/// # Errors
///
/// The mirrored directory is empty.
pub fn apply_mirror(options: &mut Options, out: Option<String>) -> Result<(), String> {
    if options.out.is_some() {
        return Ok(());
    }
    let Some(dir) = out else {
        return Ok(());
    };
    if dir.is_empty() {
        return Err("GENOS_EDITOR_OUT is empty".into());
    }
    options.out = Some(PathBuf::from(dir));
    Ok(())
}

/// The directory a run writes into.
#[must_use]
pub fn output_dir(options: &Options) -> PathBuf {
    options
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from("genos-debug/editor"))
}

fn check_listener(editor: &mut Editor) -> Result<(), String> {
    use genos_json::{bool as flag, int, object, string};
    let registered = editor.agent_context(&object([("register", string("Check"))]))?;
    let agent = registered.get("agent").ok_or("missing agent id")?.clone();
    let claim = editor.agent_context(&object([("agent", agent.clone()), ("claim", int(1))]))?;
    let request = claim.get("requests").and_then(Value::as_array).and_then(|a| a.first());
    if request.and_then(|r| r.get("claimed_by")) != Some(&string("Check"))
        || claim.get("agents").and_then(|a| a.get("listening")) != Some(&int(1))
        || claim.get("recording").and_then(|r| r.get("scope")) != Some(&string("subject"))
        || editor.agent_context(&object([("events", int(1))])).is_ok()
        || editor.agent_context(&object([("ack", int(1))])).is_ok()
    {
        return Err("Ask lost its listener, claim or recording state".into());
    }
    editor.agent_context(&object([("agent", agent.clone()), ("ack", int(1))]))?;
    editor.agent_context(&object([("agent", agent), ("disconnect", flag(true))]))?;
    Ok(())
}

fn check_ui(editor:&mut Editor) -> Result<(),String> {
    let field = editor.ui_call(&genos_json::parse(r#"{"action":"read","binding":"selection.height"}"#)?)?;
    if field.get("writable").and_then(Value::as_bool) != Some(true) {
        return Err("selected solid has no height control".into());
    }
    let patch = genos_json::parse(r#"{"action":"apply","patch":{"components":{
        "height":{"bind":"selection.height","label":"Height","min":0.1,"max":4}}}}"#)?;
    let ui = editor.ui_call(&patch)?;
    if ui.get("effective").and_then(|v|v.get("components")) != patch.get("patch").and_then(|v|v.get("components")) {
        return Err("UI patch did not reach the workspace".into());
    }
    editor.ui_call(&genos_json::parse(r#"{"action":"apply","patch":{"components":{"height":null}}}"#)?)?;
    Ok(())
}

fn check_workspace(editor: &mut Editor) -> Result<(), String> {
    editor.drive(r#"{"do":"find","query":"solid","radius":100,"choose":0}"#)?;
    let solid = editor.scene().solid_handle(0).ok_or("missing solid")?;
    if editor.selection() != [solid] || !editor.gliding() {
        return Err("Find did not focus the solid".into());
    }
    editor.drive(r#"{"do":"ask","text":"Adjust the height"}"#)?;
    let context = editor.agent_context(&genos_json::object([]))?;
    if context.get("pinned_panels").and_then(Value::as_array) != Some(&[])
        || context.get("toolbar_ask").and_then(Value::as_bool) != Some(false)
        || context.get("renaming").and_then(Value::as_bool) != Some(false)
    {
        return Err("unexpected floating panel state after sending a request".into());
    }
    let queued = context.get("requests").and_then(Value::as_array).and_then(|a| a.first());
    if queued.and_then(|r| r.get("selection")) != context.get("selection") {
        return Err("Ask lost the selected object".into());
    }
    editor.set_terrain_cells(Some(5120.));
    editor.set_terrain_bounds([([-1, -1], [4, 5])]);
    editor.drive(r#"{"do":"cells","show_grid":true}"#)?;
    let _ = editor.paint_on_terrain(&|_| Some(0.));
    let live = editor.agent_context(&genos_json::object([]))?;
    let grid = live.get("marked_cells").ok_or("missing terrain view")?;
    if grid.get("show_grid").and_then(Value::as_bool) != Some(true)
        || grid.get("view").and_then(|v| v.get("in_view")).is_none() {
        return Err("editor.context lost the regional overlay".into());
    }
    editor.drive(r#"{"do":"cells","show_grid":false}"#)?;
    editor.drive(r#"{"do":"cells","grid":"detail","mark":[20,40]}"#)?;
    editor.drive(r#"{"do":"cells","mark":[19,40]}"#)?;
    editor.drive(r#"{"do":"cells","grid":"regional"}"#)?;
    editor.drive(r#"{"do":"cells","mark":[1,2]}"#)?;
    let marked = editor.agent_context(&genos_json::object([]))?;
    let cells = marked
        .get("marked_cells")
        .and_then(|marked| marked.get("cells"))
        .and_then(Value::as_array);
    if cells.map(<[Value]>::len) != Some(1) {
        return Err("marked cells missing from editor.context".into());
    }
    if marked.get("marked_cells").and_then(|v| v.get("detail_cells"))
        != Some(&genos_json::parse("[[19,40]]")?)
    {
        return Err("regional mark did not replace only its own detail cells".into());
    }
    check_listener(editor)?;
    check_ui(editor)?;
    editor.drive(r#"{"do":"tool","name":"Height","targets":[{"name":"Solid 1"}],
        "sliders":[{"field":"height","label":"Height","min":0.1,"max":4}]}"#)?;
    let original = editor.scene().clone();
    editor.drive(r#"{"do":"preview","action":"open","name":"Height"}"#)?;
    editor.drive(r#"{"do":"preview","action":"set","field":"height","value":2}"#)?;
    if *editor.scene() == original {
        return Err("preview did not change the solid".into());
    }
    editor.drive(r#"{"do":"preview","action":"discard"}"#)?;
    if *editor.scene() != original || editor.previewing() || !editor.take_scene_edits().is_empty() {
        return Err("discard did not restore the solid".into());
    }
    if editor.drive(r#"{"do":"workspace","panel":"dock"}"#).is_ok() {
        return Err("the retired dock layout is still available".into());
    }
    editor.set_viewport([1280.0, 720.0]);
    editor.run("settings")?;
    let view = editor.paint().viewport;
    if editor.debug_rect().is_none()
        || view.x.abs() > 0.001
        || view.y.abs() > 0.001
        || (view.w - 1280.0).abs() > 0.001
        || (view.h - 720.0).abs() > 0.001
    {
        return Err("Settings must open over the full viewport".into());
    }
    editor.run("viewport")
}

fn check_card_navigation() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_viewport([1280., 720.]);
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    editor.run("inspect")?;
    let [x, y] = editor.bill_pixel("Mode").ok_or("missing light mode")?;
    if editor.bill_pixel("Brightness").is_none() || editor.bill_pixel("Warmth").is_some()
        || editor.bill_pixel("Color").is_none()
        || editor.bill_pixel("Light settings").is_some()
    {
        return Err("expected light controls directly in Inspect".into());
    }
    let original = editor.scene().light(0).color;
    let (left, top) = (x - 209.5, y - 74.);
    // Start at Inspect, then follow each page in both directions at the same screen corner.
    for (dx, dy, page, picker) in [
        (360., 24., "inspect", false),
        (24., 24., "selection", false),
        (245., 24., "unpinned", false),
        (245., 24., "selection", false),
        (55., 70., "inspect", false),
        (85., 175., "inspect", true),
        (145., 233., "inspect", true),
        // The first outside click closes only the palette.
        (24., 24., "inspect", false),
        (24., 24., "selection", false),
    ] {
        for down in [true, false] {
            editor.input(&EditorInput {
                x: left + dx, y: top + dy, buttons: [down, false, false], ..EditorInput::default()
            })?;
        }
        let context = editor.agent_context(&genos_json::object([]))?;
        if context.get("color_picker").is_some_and(|v| !v.is_null()) != picker {
            return Err(format!("unexpected picker visibility after {dx}, {dy}"));
        }
        if picker {
            let child = context.get("submenu").ok_or("missing submenu geometry")?;
            let area = child.get("bounds").and_then(Value::as_array).ok_or("missing picker bounds")?;
            let number = |i: usize| area.get(i).and_then(Value::as_f64).ok_or("bad picker bounds");
            if child.get("mode").and_then(Value::as_str) != Some("page")
                || (number(0)? - f64::from(left)).abs() > 0.5
                || (number(1)? - f64::from(top) - 46.).abs() > 0.5
                || editor.bill_pixel("Brightness").is_some()
            {
                return Err("the picker did not replace the inspector body".into());
            }
        }
        let pins = context.get("pinned_panels").and_then(Value::as_array).ok_or("missing pins")?;
        if page == "unpinned" && pins.is_empty() {
            continue;
        }
        let pin = pins.first().ok_or_else(|| format!("lost the pin on {page}"))?;
        let bounds = pin.get("bounds").and_then(Value::as_array).ok_or("no pin bounds")?;
        if pin.get("page").and_then(Value::as_str) != Some(page)
            || bounds.first().and_then(Value::as_f64) != Some(f64::from(left))
            || bounds.get(1).and_then(Value::as_f64) != Some(f64::from(top))
        {
            return Err(format!("expected {page} at {left}, {top}, got {pin:?}"));
        }
    }
    if editor.scene().light(0).color.map(f32::to_bits) == original.map(f32::to_bits) || editor.take_scene_edits().is_empty() {
        return Err("the palette did not save the selected color".into());
    }
    editor.run("undo")?;
    if editor.scene().light(0).color.map(f32::to_bits) != original.map(f32::to_bits) {
        return Err("undo did not restore the light color".into());
    }
    Ok(())
}

/// Replay a completed gesture on the original scene as a fresh load would.
fn check_overrides() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_viewport([1280.0, 720.0]);
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    let color = editor.scene().light(0).color;
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
    editor.drive(r#"{"do":"preview","action":"set","field":"brightness","value":2}"#)?;
    if editor.scene().light(0).color.map(f32::to_bits) != color.map(|value| (value * 2.0).to_bits()) {
        return Err("the built-in light settings did not change the lamp".into());
    }
    editor.drive(r#"{"do":"preview","action":"discard"}"#)?;
    if editor.scene().light(0).color.map(f32::to_bits) != color.map(f32::to_bits) || !editor.take_scene_edits().is_empty() {
        return Err("discarding the light adjustment changed the scene".into());
    }
    editor.drive(r#"{"do":"gizmo","mode":"translate"}"#)?;
    let mut reopened = editor.scene().clone();
    let start = reopened.light_translation(0);
    let [x, y] = editor.gizmo_handle_pixel("translate.x").ok_or("missing light gizmo")?;
    let mut input = EditorInput { x, y, buttons: [true, false, false], ..EditorInput::default() };
    editor.input(&input)?;
    let mut previous = start;
    for offset in [-30.0, 60.0] {
        input.x = x + offset;
        editor.input(&input)?;
        let preview = editor.scene().light_translation(0);
        if preview == previous || !editor.take_scene_edits().is_empty() {
            return Err("the held light must move without saving a scene edit".into());
        }
        previous = preview;
    }
    input.buttons[0] = false;
    editor.input(&input)?;
    let moved = editor.scene().light_translation(0);
    editor.take_scene_edits().apply(&mut reopened)?;
    if start == moved || moved != previous || reopened.light_translation(0) != moved {
        return Err("the light's position did not survive the drag".into());
    }
    editor.run("undo")?;
    editor.take_scene_edits().apply(&mut reopened)?;
    if reopened.light_translation(0) != start {
        return Err("undo did not restore the original light".into());
    }
    Ok(())
}

/// Check the full-window editor, then undo a field edit and pick the wall.
///
/// # Errors
///
/// The selection, the frame, a tab, or a menu label failed.
pub fn run_check() -> Result<Editor, String> {
    let mut editor = Editor::workspace();
    genos_editor_dock::prove()?;
    check_card_navigation()?;
    check_overrides()?;
    editor.open_demo();
    check_workspace(&mut editor)?;
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
    let before = genos_json::parse(&editor.inspect())?;
    let before_bits = before
        .get("x_bits")
        .and_then(genos_json::Value::as_i64)
        .ok_or("inspect has no x_bits")?;
    editor.drive(r#"{"do":"set_field","field":"x","value":"4"}"#)?;
    editor.drive(r#"{"do":"command","id":"undo"}"#)?;
    let after = genos_json::parse(&editor.inspect())?;
    let after_bits = after
        .get("x_bits")
        .and_then(genos_json::Value::as_i64)
        .ok_or("inspect has no x_bits")?;
    if before_bits != after_bits {
        return Err(format!("undo left x bits {after_bits}, want {before_bits}"));
    }
    editor.drive(r#"{"do":"pick","x":2,"y":1.5,"z":5,"dx":0,"dy":0,"dz":-1}"#)?;
    let picked = genos_json::parse(&editor.inspect())?;
    let kind = picked
        .get("selection_kind")
        .and_then(genos_json::Value::as_str)
        .unwrap_or("");
    if kind != "wall" {
        return Err(format!("pick kind is {kind}"));
    }
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
    editor.drive(r#"{"do":"command","id":"frame_selection"}"#)?;
    Ok(editor)
}

/// `metrics.json` for one passing check.
#[must_use]
pub fn metrics_json(editor: &Editor) -> String {
    let report = genos_json::parse(&editor.inspect()).unwrap_or(Value::Null);
    let selection = report.get("selection").cloned().unwrap_or(Value::Null);
    let frame = report.get("frame").cloned().unwrap_or(Value::Null);
    let rows = report
        .get("debug_rows")
        .and_then(Value::as_array)
        .map_or(0, |rows| i64::try_from(rows.len()).unwrap_or(0));
    let leaves = report
        .get("leaves")
        .and_then(Value::as_array)
        .map_or(0, |rows| i64::try_from(rows.len()).unwrap_or(0));
    let value = genos_json::object([
        ("leaves", genos_json::int(leaves)),
        ("workspace", report.get("workspace").cloned().unwrap_or(Value::Null)),
        ("selection", selection),
        ("frame", frame),
        ("debug_rows", genos_json::int(rows)),
        (
            "x_bits",
            report.get("x_bits").cloned().unwrap_or(Value::Null),
        ),
        (
            "pick_tested",
            report
                .get("pick")
                .and_then(|pick| pick.get("tested"))
                .cloned()
                .unwrap_or(Value::Null),
        ),
        ("audit", genos_json::string("ok")),
    ]);
    format!("{}\n", genos_json::encode(&value))
}

/// Write `metrics.json` and return the path.
///
/// # Errors
///
/// The directory cannot be created or the file cannot be written.
pub fn write_metrics(dir: &Path, editor: &Editor) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let path = dir.join("metrics.json");
    fs::write(&path, metrics_json(editor)).map_err(|err| err.to_string())?;
    Ok(path)
}

/// Run the options. `--help` returns the usage text.
///
/// # Errors
///
/// The check failed, or the metrics file could not be written.
pub fn execute(options: &Options) -> Result<String, String> {
    if options.help {
        return Ok(USAGE.to_string());
    }
    if !options.check {
        return Err("--check is required".into());
    }
    let editor = run_check()?;
    let path = write_metrics(&output_dir(options), &editor)?;
    Ok(format!("wrote {}\n", path.display()))
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
mod tests {
    use super::{execute, Options};
    use genos_json::Value;

    #[test]
    fn a_check_records_the_framed_solid() {
        let dir = std::env::temp_dir().join(format!("genos-editor-review-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let options = Options {
            check: true,
            out: Some(dir.clone()),
            help: false,
        };
        execute(&options).expect("check");
        let text = std::fs::read_to_string(dir.join("metrics.json")).expect("metrics");
        let value = genos_json::parse(&text).expect("json");
        assert_eq!(
            value.get("leaves").and_then(Value::as_i64),
            Some(1),
            "{text}"
        );
        let frame = value.get("frame").and_then(Value::as_array).expect("frame");
        let nums: Vec<i64> = frame.iter().filter_map(Value::as_i64).collect();
        assert_eq!(nums, vec![2, 0, 1], "{text}");
        assert_eq!(
            value.get("debug_rows").and_then(Value::as_i64),
            Some(6),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
