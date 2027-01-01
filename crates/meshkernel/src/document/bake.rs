//! Document commands: `bake_maps` and `build_game_mesh`.

use std::path::{Path, PathBuf};

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

fn handle(mesh: &mut Mesh, name: &str, command: &Value, lookup: &super::registry::Lookup<'_>) -> Result<Value, String> {
    let _ = lookup;
    run(mesh, name, command)?.ok_or_else(|| format!("{name} is not a native command"))
}

const BAKE_MAPS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "high_doc", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "high_path", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "cage_offset", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "max_distance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "ao_samples", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "ao_radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "padding", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "out_dir", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "prefix", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "normal_png", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "ao_png", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "curvature_png", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "miss_png", ty: super::registry::ParamType::Text, required: false },
];
const BUILD_GAME_MESH_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "source_dir", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "out_dir", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "mode", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "cage", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "ao_samples", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "ao_radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "cage_offset", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "max_distance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "padding", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "target_faces", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "format", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "miss_map", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "load_result", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "materials", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "params", ty: super::registry::ParamType::Object, required: false },
];

/// Bake commands. Both are lock-exempt, matching the old exempt list.
pub(super) static COMMANDS: &[super::registry::Command] = &[
    super::registry::Command { name: "bake_maps", params: BAKE_MAPS_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Exempt, doc: "Bake normal, AO and curvature maps from a high mesh.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "build_game_mesh", params: BUILD_GAME_MESH_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Exempt, doc: "Write the game mesh and its maps.", light: false, history: super::registry::History::None, handler: handle },
];


use crate::bake_maps::{bake_maps, BakeOptions};
use crate::build_asset::{build_game_mesh, write_png, BuildMode, BuildRequest, OutputFormat};
use crate::multires::Level;

const BAKE_FIELDS: &[&str] = &[
    "command",
    "high_doc",
    "high_path",
    "size",
    "cage_offset",
    "max_distance",
    "ao_samples",
    "ao_radius",
    "padding",
    "out_dir",
    "prefix",
    "normal_png",
    "ao_png",
    "curvature_png",
    "miss_png",
];

const BUILD_FIELDS: &[&str] = &[
    "command",
    "source_dir",
    "out_dir",
    "name",
    "mode",
    "cage",
    "size",
    "ao_samples",
    "ao_radius",
    "cage_offset",
    "max_distance",
    "padding",
    "target_faces",
    "format",
    "miss_map",
    "load_result",
    "materials",
    "params",
];

pub(super) fn run(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "bake_maps" => bake_maps_command(mesh, command)?,
        "build_game_mesh" => build_game_mesh_command(mesh, command)?,
        _ => return Ok(None),
    }))
}

/// Run `bake_maps` with an already-resolved high-poly [`Mesh`] (used when
/// `high_doc` names another open document in [`Documents`]).
///
/// # Errors
/// Returns an error if arguments are invalid, baking fails, or PNGs cannot be written.
pub fn bake_maps_with_high(low: &Mesh, high: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, BAKE_FIELDS)?;
    run_bake_with_high(low, high, command)
}

/// Run `bake_maps` on an open document `low_name` inside `docs`, resolving
/// `high_doc` against the same [`Documents`] store when provided.
///
/// # Errors
/// Returns an error if either document is not open, arguments are invalid, or baking fails.
pub fn bake_maps_in_store(
    docs: &Documents,
    low_name: &str,
    command: &Value,
) -> Result<Value, String> {
    only(command, BAKE_FIELDS)?;
    let low = docs.value(low_name)?;
    if let Some(high_name) = command.get("high_doc").and_then(Value::as_str) {
        if command.get("high_path").is_some() {
            return Err("give high_doc or high_path, not both".into());
        }
        let high = docs.value(high_name)?;
        return run_bake_with_high(low, high, command);
    }
    bake_maps_command(low, command)
}

fn bake_maps_command(low: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, BAKE_FIELDS)?;
    let high_doc = command.get("high_doc").and_then(Value::as_str);
    let high_path = command.get("high_path").and_then(Value::as_str);
    if command.get("high_doc").is_some() && high_doc.is_none() {
        return Err("high_doc is a document name".into());
    }
    if command.get("high_path").is_some() && high_path.is_none() {
        return Err("high_path is a file path".into());
    }
    match (high_doc, high_path) {
        (Some(_), Some(_)) => Err("give high_doc or high_path, not both".into()),
        (None, Some(path)) => {
            let high = Mesh::load_file(Path::new(path))?;
            run_bake_with_high(low, &high, command)
        }
        (Some("self"), None) => run_bake_with_high(low, low, command),
        (Some("multires"), None) => {
            if low.multires.is_none() {
                return Err("high_doc \"multires\" requires a multires level on this mesh".into());
            }
            let mut high = low.clone();
            let _ = high.multires_level(Level::High);
            run_bake_with_high(low, &high, command)
        }
        (Some(name), None) => {
            let candidate = Path::new(name);
            if candidate.is_file() {
                let high = Mesh::load_file(candidate)?;
                return run_bake_with_high(low, &high, command);
            }
            Err(format!(
                "high_doc {name:?} requires resolving against an open document store, or pass high_path"
            ))
        }
        (None, None) => Err("bake_maps needs high_doc or high_path".into()),
    }
}

fn run_bake_with_high(low: &Mesh, high: &Mesh, command: &Value) -> Result<Value, String> {
    let size = usize::try_from(count(command, "size", 512)?).unwrap_or(512);
    let cage_offset = opt_number(command, "cage_offset")?;
    let max_distance = opt_number(command, "max_distance")?;
    let ao_samples = usize::try_from(count(command, "ao_samples", 16)?).unwrap_or(16);
    let ao_radius = opt_number(command, "ao_radius")?;
    let padding = usize::try_from(count(command, "padding", 8)?).unwrap_or(8);

    let out_dir = match command.get("out_dir") {
        None => PathBuf::from("./genos-debug/bake"),
        Some(v) => PathBuf::from(v.as_str().ok_or("out_dir is a directory path")?),
    };
    let prefix = match command.get("prefix") {
        None => "bake",
        Some(v) => v.as_str().ok_or("prefix is text")?,
    };
    let normal_path = opt_path(command, "normal_png")?
        .unwrap_or_else(|| out_dir.join(format!("{prefix}_normal.png")));
    let ao_path = opt_path(command, "ao_png")?
        .unwrap_or_else(|| out_dir.join(format!("{prefix}_ao.png")));
    let curv_path = opt_path(command, "curvature_png")?
        .unwrap_or_else(|| out_dir.join(format!("{prefix}_curvature.png")));
    let miss_path = opt_path(command, "miss_png")?;

    let opts = BakeOptions {
        size,
        cage_offset,
        max_distance,
        ao_samples,
        ao_radius,
        padding,
        write_miss_map: miss_path.is_some(),
    };

    let result = bake_maps(low, high, &opts)?;
    write_png(&normal_path, &result.normal_rgb, result.size)?;
    write_png(&ao_path, &result.ao_rgb, result.size)?;
    write_png(&curv_path, &result.curvature_rgb, result.size)?;

    let mut fields = vec![
        ("size".to_owned(), size_val(result.size)),
        ("texels_baked".to_owned(), size_val(result.texels_baked)),
        ("ray_misses".to_owned(), size_val(result.ray_misses)),
        (
            "max_distance_hit".to_owned(),
            float((result.max_distance_hit * 1.0e6).round() / 1.0e6),
        ),
        ("elapsed_ms".to_owned(), id(result.elapsed_ms)),
        ("normal_png".to_owned(), string(normal_path.display().to_string())),
        ("ao_png".to_owned(), string(ao_path.display().to_string())),
        (
            "curvature_png".to_owned(),
            string(curv_path.display().to_string()),
        ),
    ];

    if let (Some(mp), Some(miss_rgb)) = (&miss_path, &result.miss_rgb) {
        write_png(mp, miss_rgb, result.size)?;
        fields.push(("miss_png".to_owned(), string(mp.display().to_string())));
    }

    Ok(Value::Object(fields))
}

fn build_game_mesh_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, BUILD_FIELDS)?;
    let source_dir = PathBuf::from(text(command, "source_dir")?);
    let name = match command.get("name") {
        None => None,
        Some(v) => Some(v.as_str().ok_or("name is text")?.to_owned()),
    };
    let asset_label = name
        .clone()
        .or_else(|| {
            source_dir
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "asset".to_owned());
    let out_dir = match command.get("out_dir") {
        None => PathBuf::from("./genos-debug/mesh-build").join(&asset_label),
        Some(v) => PathBuf::from(v.as_str().ok_or("out_dir is a directory path")?),
    };
    let mode = match command.get("mode") {
        None => BuildMode::Virtual,
        Some(v) => BuildMode::parse(v.as_str().ok_or("mode is virtual or cage")?)?,
    };
    let cage_path = opt_path(command, "cage")?;
    let size_px = usize::try_from(count(command, "size", 1024)?).unwrap_or(1024);
    let ao_samples = usize::try_from(count(command, "ao_samples", 16)?).unwrap_or(16);
    let padding = usize::try_from(count(command, "padding", 8)?).unwrap_or(8);
    let target_faces = if command.get("target_faces").is_some() {
        Some(count(command, "target_faces", 0)?)
    } else {
        None
    };
    let format = match command.get("format") {
        None => OutputFormat::Gmesh,
        Some(v) => OutputFormat::parse(v.as_str().ok_or("format is gmesh or json")?)?,
    };
    let miss_map = command.get("miss_map").and_then(Value::as_bool) == Some(true);
    let load_result = command.get("load_result").and_then(Value::as_bool) == Some(true);

    let req = BuildRequest {
        source_dir,
        out_dir,
        name,
        mode,
        cage_path,
        bake: BakeOptions {
            size: size_px,
            cage_offset: opt_number(command, "cage_offset")?,
            max_distance: opt_number(command, "max_distance")?,
            ao_samples,
            ao_radius: opt_number(command, "ao_radius")?,
            padding,
            write_miss_map: miss_map,
        },
        target_faces,
        format,
        materials: material_options(command)?,
    };

    let built = build_game_mesh(&req)?;
    if load_result {
        *mesh = built.low_mesh;
    }
    Ok(built.report.to_json())
}

/// `materials` (the folder) and `params` (`{"<material>.<parameter>": value}`).
fn material_options(command: &Value) -> Result<crate::material_bake::MaterialOptions, String> {
    let mut opts = crate::material_bake::MaterialOptions::default();
    if let Some(dir) = command.get("materials").filter(|v| !v.is_null()) {
        dir.as_str().ok_or("materials is a folder path")?.clone_into(&mut opts.materials_dir);
    }
    if let Some(params) = command.get("params").filter(|v| !v.is_null()) {
        let Value::Object(pairs) = params else {
            return Err("params is {\"<material>.<parameter>\": a number or [r, g, b]}".into());
        };
        for (name, value) in pairs {
            let text = match value.as_array() {
                Some(list) => list.iter().map(|v| v.as_f64().map(|f| f.to_string()).ok_or_else(|| format!("params {name}: numbers"))).collect::<Result<Vec<_>, _>>()?.join(","),
                None => value.as_f64().ok_or_else(|| format!("params {name}: a number or [r, g, b]"))?.to_string(),
            };
            opts.params.push(crate::material_bake::MaterialOptions::parse_param(&format!("{name}={text}")).map_err(|e| format!("params {e}"))?);
        }
    }
    Ok(opts)
}

fn opt_number(command: &Value, key: &str) -> Result<Option<f64>, String> {
    match command.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("{key} is a number")),
    }
}

fn opt_path(command: &Value, key: &str) -> Result<Option<PathBuf>, String> {
    match command.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(|s| Some(PathBuf::from(s)))
            .ok_or_else(|| format!("{key} is a file path")),
    }
}

fn size_val(n: usize) -> Value {
    size(n)
}
