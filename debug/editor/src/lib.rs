//! Headless check for the editor window.
//!
//! The binary writes `metrics.json` under `./genos-debug/editor/` unless
//! `--out` names another directory. It does not open a window.

use std::fs;
use std::path::{Path, PathBuf};

use genos_editor_dock::Editor;
use genos_json::Value;

/// Arguments for `genos-editor-debug`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Open the demo scene, select from the tree, and check the inspector.
    pub check: bool,
    /// Directory for `metrics.json`. `None` is `./genos-debug/editor`.
    pub out: Option<PathBuf>,
    /// Planted bug. The check must fail while this is set.
    pub mutate: Option<String>,
    /// Print the usage text.
    pub help: bool,
}

/// Usage text. `--help` prints this and exits 0.
pub const USAGE: &str = "\
genos-editor-debug: headless editor check

  --check            open the demo, select a solid, edit, undo, and pick
  --out DIR          write metrics.json here (default ./genos-debug/editor)
  --mutate NAME      planted bug: split_selection
  -h, --help         this text

GENOS_EDITOR_OUT applies only when --out was omitted. The argument wins when
both are set. A passing --check writes metrics.json and exits 0. A mutation
exits non-zero. The directory is not under $HOME unless that path was passed in.
";

/// Parse `args`, which are the process arguments after the program name.
///
/// # Errors
///
/// An unknown flag, a missing `--out` directory, or an unknown `--mutate` name.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        check: false,
        out: None,
        mutate: None,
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
            "--mutate" => {
                let Some(name) = args.next() else {
                    return Err("--mutate needs a name".into());
                };
                if name != "split_selection" {
                    return Err(format!("unknown mutation {name}"));
                }
                options.mutate = Some(name);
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

/// Open the demo, undo a field edit, and pick the wall.
///
/// # Errors
///
/// The selection, the frame, a tab, or a menu label failed.
pub fn run_check(mutate: Option<&str>) -> Result<Editor, String> {
    let mut editor = Editor::new();
    if mutate == Some("split_selection") {
        editor.split_selection();
    }
    genos_editor_dock::prove(mutate == Some("split_selection"))?;
    editor.open_demo();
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
        .get("inspector_kind")
        .and_then(genos_json::Value::as_str)
        .unwrap_or("");
    if kind != "wall" {
        return Err(format!("pick kind is {kind}"));
    }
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
    let value = genos_json::object([
        ("leaves", genos_json::int(4)),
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
    let editor = run_check(options.mutate.as_deref())?;
    let path = write_metrics(&output_dir(options), &editor)?;
    Ok(format!("wrote {}\n", path.display()))
}
