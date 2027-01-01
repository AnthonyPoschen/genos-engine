mod ambient;
mod atlas;
mod bake;
mod body;
mod finishes;
mod forms;
mod math;
mod motion;
mod preview;
mod rig;
#[cfg(test)]
mod tests;

use genos_tools::{root, Result};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn read<T: DeserializeOwned>(name: &str) -> Result<T> {
    let path = root()
        .join("assets/source/dunlin/patterns")
        .join(format!("{name}.json"));
    serde_json::from_slice(&fs::read(&path)?).map_err(|e| format!("{}: {e}", path.display()).into())
}
const HELP: &str = "Build Dunlin from the patterns in assets/source/dunlin.
Usage: dunlin [--out DIR] [--mesh-do PATH] [--size 2048|4096] [--clay]
  --out DIR       Destination (default ./genos-debug/dunlin)
  --mesh-do PATH  Genos mesh tool (default target/release/examples/mesh_do)
  --size PIXELS   Side of the square atlas (default 4096)
  --clay          Build only dunlin_clay.gmesh in a scratch folder
  -h, --help      Show this help";
fn main() -> Result<()> {
    let mut out = PathBuf::from("genos-debug/dunlin");
    let mut tool = PathBuf::from("target/release/examples/mesh_do");
    let mut size = 4096;
    let mut clay = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--out" => out = args.next().ok_or("missing output folder")?.into(),
            "--mesh-do" => tool = args.next().ok_or("missing mesh_do path")?.into(),
            "--size" => {
                size = args.next().ok_or("missing size")?.parse()?;
                if !matches!(size, 2048 | 4096) {
                    return Err("expected 2048 or 4096".into());
                }
            }
            "--clay" => clay = true,
            _ => return Err(format!("unknown argument {arg}\n{HELP}").into()),
        }
    }
    fs::create_dir_all(&out)?;
    let dest = out.join(if clay {
        "dunlin_clay.gmesh"
    } else {
        "dunlin.gmesh"
    });
    let mut key = None;
    if root()
        .join("assets/characters/dunlin")
        .canonicalize()
        .ok()
        .as_ref()
        == Some(&out.canonicalize()?)
    {
        if clay {
            return Err("use a scratch directory for clay".into());
        }
        let manifest: Value = serde_json::from_slice(&fs::read(out.join("dunlin.manifest"))?)?;
        key = Some(
            manifest["files"]
                .as_array()
                .ok_or("missing files")?
                .iter()
                .find(|f| f["path"] == "assets/characters/dunlin/dunlin.gmesh")
                .and_then(|f| f.get("key"))
                .ok_or("missing native mesh key")?
                .clone(),
        );
    }
    let body = body::Body::build()?;
    let clips = motion::animate(&body.rig.bones);
    let uv = if clay {
        Vec::new()
    } else {
        let uv = bake::run(&body, &out, size)?;
        preview::export(&body, &uv, &clips, &out, size)?;
        uv
    };
    let mut doc = body.document(&uv, &clips)?;
    if let Some(key) = key {
        doc["key"] = key;
    }
    native(&doc, &tool, &dest, body.faces.len())
}
fn native(doc: &Value, tool: &Path, dest: &Path, triangles: usize) -> Result<()> {
    let dest = std::env::current_dir()?.join(dest);
    let tool = if tool.components().count() > 1 {
        std::env::current_dir()?.join(tool)
    } else {
        tool.to_path_buf()
    };
    let mut cmds = Vec::new();
    for (view, crop) in [("front", [67, 0, 492, 1024]), ("side", [583, 0, 360, 1024])] {
        cmds.push(json!({"command":"reference_set","name":format!("dunlin_{view}"),"view":view,"path":"assets/source/dunlin/uniform.png","crop":crop,"mirror":view=="side","source":"generated: Dunlin, U.S. Army, Iraq 2003. See assets/source/dunlin/CREDITS.md","licence":"own (generated for this project)"}));
    }
    cmds.push(json!({"command":"save","path":dest}));
    let dir = tempfile::tempdir()?;
    let src = dir
        .path()
        .join(dest.file_stem().ok_or("missing asset name")?)
        .with_extension("json");
    fs::write(&src, serde_json::to_vec(doc)?)?;
    let status = Command::new(&tool)
        .current_dir(root())
        .arg(src)
        .arg(serde_json::to_string(&cmds)?)
        .arg("--no-save")
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(format!("mesh_do failed: {status}").into());
    }
    let readback = Command::new(&tool)
        .current_dir(root())
        .arg(dest)
        .arg("--no-save")
        .output()?;
    let result: Value = serde_json::from_slice(&readback.stdout)?;
    if !readback.status.success()
        || result["failures"] != json!([])
        || result["triangles"] != triangles
    {
        return Err(format!("native verification failed: {result}").into());
    }
    println!("{result}");
    Ok(())
}
