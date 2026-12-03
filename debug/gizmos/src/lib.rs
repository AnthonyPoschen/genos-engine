//! Headless checks for editor gizmos.
//!
//! The binary writes `metrics.json`, `overlay.svg`, and `review.txt` under
//! `./genos-debug/gizmos/` unless `--out` names another directory. It does
//! not open a window. The scene picker is `--scene`.

mod pose;
mod scene_file;

use std::fs;
use std::path::{Path, PathBuf};

use genos_gizmo::{self_check, svg, CheckReport, Session};
use scene_file::{run_scene, scene_svg, SceneRun};

/// Arguments for `genos-gizmos`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Run the fixed check and the shipped scenes.
    pub check: bool,
    /// Directory for the files. `None` is `./genos-debug/gizmos`.
    pub out: Option<PathBuf>,
    /// A scene file, or a name under `debug/scenes/gizmos/`.
    pub scene: Option<String>,
    /// Planted bug. The check must fail while this is set.
    pub mutate: Option<String>,
    /// Repeat the scene this many times. Each pass starts from the file.
    pub loop_count: u32,
    /// Print the usage text.
    pub help: bool,
}

/// Usage text. `--help` prints this and exits 0.
pub const USAGE: &str = "\
genos-gizmos: headless editor-gizmo check

  --check            axis, ring, vision, undo, multi-select, and the scene files
  --scene NAME       a file, or debug/scenes/gizmos/NAME.gizmo
  --out DIR          write metrics.json, overlay.svg, and review.txt here
                     (default ./genos-debug/gizmos)
  --loop N           run the scene N times, each pass from the start
  --mutate NAME      planted bug: axis_free
  -h, --help         this text

GENOS_GIZMOS_OUT applies only when --out was omitted. The argument wins.

A passing --check writes the three files and exits 0. A mutation exits non-zero.
The scene picker is --scene. This binary has no window, so it has no hotkey.
";

/// What a person looks at in the SVG.
pub const REVIEW: &str = "\
Editor gizmos, headless.

Look at overlay.svg. The strokes are the handles. Red, green, and blue are
the three axes. A vision subject adds a translucent cone and a range arrow.

What to test:
- translate.x moves only along X. Y and Z stay put.
- rotate.y, seen from above, turns the yaw by the drag angle.
- vision.range writes the range scalar. Undo puts the old range back.
- Two selected poses take the same translation delta.
- A corner of the picture hits nothing.

The planted fault is --mutate axis_free. An axis drag then leaves the axis
and --check fails.
";

const SCENES: [(&str, &str); 4] = [
    (
        "translate",
        include_str!("../../../debug/scenes/gizmos/translate.gizmo"),
    ),
    (
        "rotate",
        include_str!("../../../debug/scenes/gizmos/rotate.gizmo"),
    ),
    (
        "vision",
        include_str!("../../../debug/scenes/gizmos/vision.gizmo"),
    ),
    (
        "multi",
        include_str!("../../../debug/scenes/gizmos/multi.gizmo"),
    ),
];

/// Parse `args`, which are the process arguments after the program name.
///
/// # Errors
///
/// An unknown flag, a missing value, or an unknown `--mutate` name.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        check: false,
        out: None,
        scene: None,
        mutate: None,
        loop_count: 1,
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
            "--scene" => {
                let Some(name) = args.next() else {
                    return Err("--scene needs a name".into());
                };
                options.scene = Some(name);
            }
            "--loop" => {
                let Some(value) = args.next() else {
                    return Err("--loop needs an integer".into());
                };
                options.loop_count = value
                    .parse()
                    .map_err(|_| format!("--loop needs an integer, got {value}"))?;
            }
            "--mutate" => {
                let Some(name) = args.next() else {
                    return Err("--mutate needs a name".into());
                };
                if name != "axis_free" {
                    return Err(format!("unknown mutation {name}"));
                }
                options.mutate = Some(name);
            }
            other => return Err(format!("unknown argument {other}\n\n{USAGE}")),
        }
    }
    Ok(options)
}

/// Fill `--out` from `GENOS_GIZMOS_OUT` when the argument was omitted.
///
/// # Errors
///
/// The variable is set and empty.
#[allow(
    clippy::disallowed_methods,
    reason = "GENOS_GIZMOS_OUT mirrors --out and is read only when that argument was omitted"
)]
pub fn apply_env(options: &mut Options) -> Result<(), String> {
    if options.out.is_none() {
        if let Ok(value) = std::env::var("GENOS_GIZMOS_OUT") {
            if value.is_empty() {
                return Err("GENOS_GIZMOS_OUT is empty".into());
            }
            options.out = Some(PathBuf::from(value));
        }
    }
    Ok(())
}

/// The directory a run writes into.
#[must_use]
pub fn output_dir(options: &Options) -> PathBuf {
    options
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from("genos-debug/gizmos"))
}

/// The shipped scenes, compiled into the binary.
#[must_use]
pub fn shipped_scenes() -> &'static [(&'static str, &'static str)] {
    &SCENES
}

/// Run `--check`, or one scene when `--scene` is set.
///
/// # Errors
///
/// The check failed, the scene failed, or `axis_free` was set.
pub fn run_check(options: &Options) -> Result<CheckReport, String> {
    let axis_free = options.mutate.as_deref() == Some("axis_free");
    let report = self_check(axis_free)?;
    let persisted = pose::scale_persists()?;
    if (persisted - report.scale_x).abs() > 0.05 {
        return Err(format!(
            "the scene kept scale {persisted}, the drag wrote {}",
            report.scale_x
        ));
    }
    for (name, text) in SCENES {
        let scene = run_scene(text, axis_free).map_err(|err| format!("{name}: {err}"))?;
        if scene.expects == 0 {
            return Err(format!("{name} checked nothing"));
        }
    }
    if let Some(name) = &options.scene {
        let text = read_scene(name)?;
        let times = options.loop_count.max(1);
        for _ in 0..times {
            run_scene(&text, axis_free).map_err(|err| format!("{name}: {err}"))?;
        }
    }
    Ok(report)
}

/// `metrics.json` for one check.
#[must_use]
pub fn metrics_json(report: &CheckReport) -> String {
    format!(
        "{{\n  \"axis_delta_x\": {axis:.6},\n  \"axis_off_axis\": {off:.6},\n  \"ring_degrees\": {ring:.6},\n  \"range_after\": {range:.6},\n  \"range_undone\": {undone:.6},\n  \"angle_after\": {angle:.6},\n  \"multi_delta\": {multi:.6},\n  \"scale_x\": {scale:.6},\n  \"screen_px\": {screen:.6},\n  \"strokes\": {strokes},\n  \"triangles\": {triangles},\n  \"stale_rejects\": {stale},\n  \"picks\": {picks},\n  \"misses\": {misses}\n}}\n",
        axis = report.axis_delta_x,
        off = report.axis_off_axis,
        ring = report.ring_degrees,
        range = report.range_after,
        undone = report.range_undone,
        angle = report.angle_after,
        multi = report.multi_delta,
        scale = report.scale_x,
        screen = report.screen_px,
        strokes = report.strokes,
        triangles = report.triangles,
        stale = report.stale_rejects,
        picks = report.picks,
        misses = report.misses,
    )
}

/// Write `metrics.json`, `overlay.svg`, and `review.txt`.
///
/// # Errors
///
/// The directory or a file could not be created.
pub fn write_outputs(dir: &Path, metrics: &str, overlay: &str) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    fs::write(dir.join("metrics.json"), metrics).map_err(|err| err.to_string())?;
    fs::write(dir.join("overlay.svg"), overlay).map_err(|err| err.to_string())?;
    fs::write(dir.join("review.txt"), REVIEW).map_err(|err| err.to_string())?;
    Ok(())
}

/// The SVG `--check` writes: the vision scene, which has a cone and an arrow.
///
/// # Errors
///
/// The vision scene does not parse.
pub fn check_overlay() -> Result<String, String> {
    scene_svg(SCENES[2].1)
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
    if !options.check && options.scene.is_none() {
        return Err("pass --check, --scene, or --help".into());
    }
    if options.scene.is_some() && !options.check {
        return execute_scene(options);
    }
    let report = run_check(options)?;
    let body = metrics_json(&report);
    let overlay = check_overlay()?;
    let dir = output_dir(options);
    write_outputs(&dir, &body, &overlay)?;
    Ok(format!("wrote {}/metrics.json\n{body}", dir.display()))
}

fn execute_scene(options: &Options) -> Result<String, String> {
    let name = options.scene.as_deref().unwrap_or("");
    let text = read_scene(name)?;
    let axis_free = options.mutate.as_deref() == Some("axis_free");
    let mut last = SceneRun {
        strokes: 0,
        triangles: 0,
        expects: 0,
    };
    let times = options.loop_count.max(1);
    for _ in 0..times {
        last = run_scene(&text, axis_free)?;
    }
    let overlay = scene_svg(&text)?;
    let dir = output_dir(options);
    let body = format!(
        "{{\n  \"scene\": \"{name}\",\n  \"loops\": {times},\n  \"expects\": {},\n  \"strokes\": {},\n  \"triangles\": {}\n}}\n",
        last.expects, last.strokes, last.triangles
    );
    write_outputs(&dir, &body, &overlay)?;
    Ok(format!("wrote {}/metrics.json\n{body}", dir.display()))
}

fn read_scene(name: &str) -> Result<String, String> {
    if let Some((_, text)) = SCENES.iter().find(|(scene, _)| *scene == name) {
        return Ok((*text).to_string());
    }
    let named = Path::new(name);
    let path = if name.contains('/')
        || named
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gizmo"))
    {
        PathBuf::from(name)
    } else {
        PathBuf::from("debug/scenes/gizmos").join(format!("{name}.gizmo"))
    };
    fs::read_to_string(&path).map_err(|err| format!("could not read {}: {err}", path.display()))
}

/// A session with nothing selected draws no strokes. The probe for an empty picture.
#[must_use]
pub fn empty_overlay_strokes() -> usize {
    Session::standard().overlay().strokes.len()
}

/// Keep the SVG helper referenced for a caller that already has an overlay.
#[must_use]
pub fn strokes_svg(overlay: &genos_gizmo::Overlay, width: f32, height: f32) -> String {
    svg(overlay, width, height)
}
