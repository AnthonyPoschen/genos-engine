//! Headless check for the editor dock, the curve editor, and the node wires.
//!
//! The binary writes `metrics.json` under `./genos-debug/ui/` unless `--out`
//! names another directory. It does not open a window and it does not call Vulkan.

use std::fs;
use std::path::{Path, PathBuf};

use genos_ui::Proof;

/// Arguments for `genos-ui-debug`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Run the fixed dock, key, and wire script.
    pub check: bool,
    /// Directory for `metrics.json`. `None` is `./genos-debug/ui`.
    pub out: Option<PathBuf>,
    /// Planted bug. The check must fail while this is set.
    pub mutate: Option<String>,
    /// Print the usage text.
    pub help: bool,
}

/// Usage text. `--help` prints this and exits 0.
pub const USAGE: &str = "\
genos-ui-debug: headless editor-shell check

  --check            lay out the dock, move a key, undo it, and rewire a port
  --out DIR          write metrics.json here (default ./genos-debug/ui)
  --mutate NAME      planted bug: skip_undo
  -h, --help         this text

GENOS_UI_OUT applies only when --out was omitted. The argument wins when both
are set. A passing --check writes metrics.json and exits 0. A mutation exits
non-zero. The directory is not under $HOME unless that path was passed in.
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
                if name != "skip_undo" {
                    return Err(format!("unknown mutation {name}"));
                }
                options.mutate = Some(name);
            }
            other => return Err(format!("unknown argument {other}\n\n{USAGE}")),
        }
    }
    Ok(options)
}

/// Fill an omitted `--out` from `GENOS_UI_OUT`.
///
/// # Errors
///
/// The variable is set and empty.
#[allow(
    clippy::disallowed_methods,
    reason = "GENOS_UI_OUT mirrors --out and is read only when that argument was omitted"
)]
pub fn apply_env(options: &mut Options) -> Result<(), String> {
    if options.out.is_some() {
        return Ok(());
    }
    let Ok(value) = std::env::var("GENOS_UI_OUT") else {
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
        return Err("GENOS_UI_OUT is empty".into());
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
        .unwrap_or_else(|| PathBuf::from("genos-debug/ui"))
}

/// Run the shell script.
///
/// # Errors
///
/// The dock, the clear target, the undo, or the wire check failed.
pub fn run_check(mutate: Option<&str>) -> Result<Proof, String> {
    genos_ui::DockShell::prove(mutate == Some("skip_undo"))
}

/// `metrics.json` for one passing check.
#[must_use]
pub fn metrics_json(proof: &Proof) -> String {
    let value = genos_json::object([
        ("panels", genos_json::int(i64::from(proof.panels))),
        (
            "clear",
            genos_json::array(vec![
                genos_json::float(f64::from(proof.clear[0])),
                genos_json::float(f64::from(proof.clear[1])),
                genos_json::float(f64::from(proof.clear[2])),
            ]),
        ),
        ("key_time", genos_json::float(f64::from(proof.key_time))),
        ("wires", genos_json::int(i64::from(proof.wires))),
        ("undo", genos_json::int(i64::from(proof.undo))),
        ("audit", genos_json::string("ok")),
    ]);
    format!("{}\n", genos_json::encode(&value))
}

/// Write `metrics.json` under `dir`.
///
/// # Errors
///
/// The directory or the file could not be created.
pub fn write_metrics(dir: &Path, body: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let path = dir.join("metrics.json");
    fs::write(&path, body).map_err(|err| err.to_string())?;
    Ok(path)
}

/// Run one invocation. The string is the text to print.
///
/// # Errors
///
/// The check failed. The message is the reason.
pub fn execute(options: &Options) -> Result<String, String> {
    if options.help {
        return Ok(USAGE.to_string());
    }
    if !options.check {
        return Err("pass --check or --help".into());
    }
    let proof = run_check(options.mutate.as_deref())?;
    let body = metrics_json(&proof);
    let path = write_metrics(&output_dir(options), &body)?;
    Ok(format!("wrote {}\n{body}", path.display()))
}
