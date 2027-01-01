//! Automated high-to-low game mesh asset builder (`genos-mesh-build`).
//!
//! Reads a source directory containing `master.gmesh` or `master.json` (and an
//! optional `cage.gmesh` / `cage.json`), ensures clean UVs on the low-poly
//! cage, bakes tangent-space normal, ambient occlusion, and curvature maps,
//! bakes the part materials into base colour, ORM, material ID and tint mask
//! maps, and writes the game-ready mesh and `build_report.json` into `--out`.

use std::path::PathBuf;
use std::process::ExitCode;

use genos_json::encode;
use genos_meshkernel::bake_maps::BakeOptions;
use genos_meshkernel::build_asset::{build_game_mesh, BuildMode, BuildRequest, OutputFormat};
use genos_meshkernel::material_bake::MaterialOptions;

const HELP: &str = "\
genos-mesh-build — build a game-ready mesh and PBR surface maps from a high-poly source.

In --mode virtual (default), the high-poly master geometry is preserved, UVs are
kept or unwrapped, surface material maps (<name>_albedo.png, <name>_orm.png,
<name>_material_id.png, <name>_tint_mask.png, <name>_materials.json) are baked
directly from the master's part materials, and decoupled collision
(<name>_collision.<ext>) and GI SDF (<name>_gi_proxy.<ext>) proxies are written.

In --mode cage, the master is projected onto a low-poly cage and tangent-space
normal (<name>_normal.png), AO (<name>_ao.png), and curvature
(<name>_curvature.png) maps are baked alongside the material maps.

USAGE:
  genos-mesh-build --source <dir> [OPTIONS]
  genos-mesh-build <name> [OPTIONS]

POSITIONAL:
  <name>                    Asset name shorthand: resolves --source assets/source/<name>
                            and defaults --out to assets/built/<name>.

OPTIONS:
  --source <dir>            Source directory containing master.gmesh or master.json
                            (env: GENOS_MESH_SOURCE).
  --out <dir>               Output directory for built mesh, PNG maps, and build_report.json
                            (env: GENOS_MESH_OUT; default: ./genos-debug/mesh-build/<name>
                            when --source is given, or assets/built/<name> with <name>).
  --name <label>            Output filename prefix (env: GENOS_MESH_NAME; default: source dir name).
  --mode <virtual|cage>     Build pipeline mode: virtual (default) or cage
                            (env: GENOS_MESH_MODE; default: virtual).
  --cage <path>             Explicit low-poly cage mesh (.gmesh or .json) for --mode cage
                            (env: GENOS_MESH_CAGE; auto-detects cage.gmesh / cage.json in source).
  --size <px>               Baked map resolution in pixels (env: GENOS_MESH_SIZE; default: 1024).
  --ao-samples <n>          Hemisphere AO samples per texel (env: GENOS_MESH_AO_SAMPLES; default: 16).
  --ao-radius <dist>        Ambient occlusion ray radius (env: GENOS_MESH_AO_RADIUS; default: auto).
  --cage-offset <dist>      Outward ray start offset along low-poly normal
                            (env: GENOS_MESH_CAGE_OFFSET; default: auto).
  --max-distance <dist>     Max ray / closest-point projection distance
                            (env: GENOS_MESH_MAX_DISTANCE; default: auto).
  --padding <px>            UV island edge dilation in pixels (env: GENOS_MESH_PADDING; default: 8).
  --target-faces <n>        Target face count when auto-building a cage without cage.gmesh/json
                            (env: GENOS_MESH_TARGET_FACES).
  --format <gmesh|json>     Output mesh format: gmesh or json
                            (env: GENOS_MESH_FORMAT; default: gmesh).
  --miss-map                Also write <name>_miss.png highlighting missed ray texels in red.
  --materials <dir>         Folder, from the working directory, where a part material name
                            is found as <dir>/<name>.recipe; references to .recipe files are
                            from the working directory too
                            (env: GENOS_MESH_MATERIALS; default: assets/materials).
  --param <m>.<p>=<value>   Override material parameter <p> of material <m> (its legend
                            name) for this build: a number, or r,g,b for tint. Repeat it
                            for more. Out-of-range values are refused.
  --finish-layers           Also write the finish layers for a runtime wear and dirt value
                            (a weapon's finish): <name>_albedo_clean.png and
                            <name>_orm_clean.png (no wear, no dirt) and <name>_finish.png
                            (R wear threshold, G dirt cavity, B material index, A coverage).
  -h, --help                Show this help text and exit.

PRECEDENCE:
  Command-line arguments always win over environment variable mirrors.
";

#[derive(Default)]
struct CliArgs {
    help: bool,
    positional_name: Option<String>,
    source: Option<String>,
    out: Option<String>,
    name: Option<String>,
    mode: Option<String>,
    cage: Option<String>,
    size: Option<String>,
    ao_samples: Option<String>,
    ao_radius: Option<String>,
    cage_offset: Option<String>,
    max_distance: Option<String>,
    padding: Option<String>,
    target_faces: Option<String>,
    format: Option<String>,
    miss_map: bool,
    materials: Option<String>,
    params: Vec<String>,
    finish_layers: bool,
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut parsed = CliArgs::default();
    let mut idx = 0_usize;
    while idx < args.len() {
        let arg = args[idx].as_str();
        let next_val = |i: &mut usize, flag: &str| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("{flag} requires a value"))
        };
        match arg {
            "-h" | "--help" => {
                parsed.help = true;
                return Ok(parsed);
            }
            "--source" => parsed.source = Some(next_val(&mut idx, "--source")?),
            "--out" => parsed.out = Some(next_val(&mut idx, "--out")?),
            "--name" => parsed.name = Some(next_val(&mut idx, "--name")?),
            "--mode" => parsed.mode = Some(next_val(&mut idx, "--mode")?),
            "--cage" => parsed.cage = Some(next_val(&mut idx, "--cage")?),
            "--size" => parsed.size = Some(next_val(&mut idx, "--size")?),
            "--ao-samples" => parsed.ao_samples = Some(next_val(&mut idx, "--ao-samples")?),
            "--ao-radius" => parsed.ao_radius = Some(next_val(&mut idx, "--ao-radius")?),
            "--cage-offset" => parsed.cage_offset = Some(next_val(&mut idx, "--cage-offset")?),
            "--max-distance" => parsed.max_distance = Some(next_val(&mut idx, "--max-distance")?),
            "--padding" => parsed.padding = Some(next_val(&mut idx, "--padding")?),
            "--target-faces" => parsed.target_faces = Some(next_val(&mut idx, "--target-faces")?),
            "--format" => parsed.format = Some(next_val(&mut idx, "--format")?),
            "--miss-map" => parsed.miss_map = true,
            "--finish-layers" => parsed.finish_layers = true,
            "--materials" => parsed.materials = Some(next_val(&mut idx, "--materials")?),
            "--param" => parsed.params.push(next_val(&mut idx, "--param")?),
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}; run with --help for usage"));
            }
            other => {
                if parsed.positional_name.is_some() {
                    return Err(format!("unexpected extra argument {other:?}"));
                }
                parsed.positional_name = Some(other.to_owned());
            }
        }
        idx += 1;
    }
    Ok(parsed)
}

#[expect(
    clippy::disallowed_methods,
    reason = "CLI env mirror read in binary main only when the CLI argument was omitted"
)]
fn with_env(cli: Option<String>, env_key: &str) -> Option<String> {
    cli.or_else(|| std::env::var(env_key).ok().filter(|v| !v.is_empty()))
}

fn parse_usize(val: Option<String>, flag: &str, default: usize) -> Result<usize, String> {
    match val {
        None => Ok(default),
        Some(s) => s
            .parse::<usize>()
            .map_err(|_| format!("{flag} must be a non-negative integer, got {s:?}")),
    }
}

fn parse_opt_u32(val: Option<String>, flag: &str) -> Result<Option<u32>, String> {
    match val {
        None => Ok(None),
        Some(s) => s
            .parse::<u32>()
            .map(Some)
            .map_err(|_| format!("{flag} must be a whole number, got {s:?}")),
    }
}

fn parse_opt_f64(val: Option<String>, flag: &str) -> Result<Option<f64>, String> {
    match val {
        None => Ok(None),
        Some(s) => s
            .parse::<f64>()
            .map(Some)
            .map_err(|_| format!("{flag} must be a number, got {s:?}")),
    }
}

fn run() -> Result<(), String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let cli = parse_args(&raw)?;
    if cli.help {
        print!("{HELP}");
        return Ok(());
    }

    let source_opt = with_env(cli.source, "GENOS_MESH_SOURCE");
    let (source_dir, used_shorthand) = match (&source_opt, &cli.positional_name) {
        (Some(dir), _) => (PathBuf::from(dir), false),
        (None, Some(asset)) => (PathBuf::from("assets").join("source").join(asset), true),
        (None, None) => {
            return Err("missing --source <dir> (or positional <name>); run with --help".into());
        }
    };

    let name = with_env(cli.name, "GENOS_MESH_NAME").or_else(|| {
        cli.positional_name.clone().or_else(|| {
            source_dir
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
    });
    let label = name.clone().unwrap_or_else(|| "asset".to_owned());

    let out_dir = match with_env(cli.out, "GENOS_MESH_OUT") {
        Some(dir) => PathBuf::from(dir),
        None if used_shorthand => PathBuf::from("assets").join("built").join(&label),
        None => PathBuf::from("./genos-debug/mesh-build").join(&label),
    };

    let mode = match with_env(cli.mode, "GENOS_MESH_MODE") {
        None => BuildMode::Virtual,
        Some(s) => BuildMode::parse(&s)?,
    };
    let cage_path = with_env(cli.cage, "GENOS_MESH_CAGE").map(PathBuf::from);
    let size = parse_usize(with_env(cli.size, "GENOS_MESH_SIZE"), "--size", 1024)?;
    let ao_samples = parse_usize(
        with_env(cli.ao_samples, "GENOS_MESH_AO_SAMPLES"),
        "--ao-samples",
        16,
    )?;
    let padding = parse_usize(with_env(cli.padding, "GENOS_MESH_PADDING"), "--padding", 8)?;
    let ao_radius = parse_opt_f64(with_env(cli.ao_radius, "GENOS_MESH_AO_RADIUS"), "--ao-radius")?;
    let cage_offset = parse_opt_f64(
        with_env(cli.cage_offset, "GENOS_MESH_CAGE_OFFSET"),
        "--cage-offset",
    )?;
    let max_distance = parse_opt_f64(
        with_env(cli.max_distance, "GENOS_MESH_MAX_DISTANCE"),
        "--max-distance",
    )?;
    let target_faces = parse_opt_u32(
        with_env(cli.target_faces, "GENOS_MESH_TARGET_FACES"),
        "--target-faces",
    )?;
    let format = match with_env(cli.format, "GENOS_MESH_FORMAT") {
        None => OutputFormat::Gmesh,
        Some(s) => OutputFormat::parse(&s)?,
    };

    let req = BuildRequest {
        source_dir,
        out_dir,
        name,
        mode,
        cage_path,
        bake: BakeOptions {
            size,
            cage_offset,
            max_distance,
            ao_samples,
            ao_radius,
            padding,
            write_miss_map: cli.miss_map,
        },
        target_faces,
        format,
        materials: MaterialOptions {
            root: PathBuf::from("."),
            materials_dir: with_env(cli.materials, "GENOS_MESH_MATERIALS").unwrap_or_else(|| "assets/materials".to_owned()),
            params: cli.params.iter().map(|p| MaterialOptions::parse_param(p).map_err(|e| format!("--param {e}"))).collect::<Result<_, _>>()?,
            finish_layers: cli.finish_layers,
        },
    };

    let built = build_game_mesh(&req)?;
    println!("{}", encode(&built.report.to_json()));
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("genos-mesh-build: {err}");
            ExitCode::FAILURE
        }
    }
}
