mod ak;
mod bake;
mod geometry;
mod grooves;
mod install;
mod m4;
mod magazine;
mod markings;
mod model;
mod pictures;
mod rig;

use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn read(path: impl AsRef<Path>) -> Result<Value> {
    let path = path.as_ref();
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(serde_json::from_slice(&bytes)?)
}
fn write(path: impl AsRef<Path>, value: &Value) -> Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec(value)?)?;
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["mag-ref", name, path] => magazine::run(name, Path::new(path))?,
        ["fit", "ak", flags @ ..] => {
            let mut docs = None;
            let mut brk = "";
            for pair in flags.chunks(2) {
                match pair {
                    ["--docs", dir] => docs = Some(Path::new(dir)),
                    ["--break", what @ ("selector" | "seat" | "sight" | "contact")] => brk = what,
                    _ => return Err("invalid AK fit argument".into()),
                }
            }
            ak::run(docs, brk)?;
        }
        ["fit", "m4", flags @ ..] => m4::run(flags)?,
        ["clay", doc, out, extra @ ..] if extra.len() <= 1 => {
            pictures::clay(doc, out, extra.first())?;
        }
        ["overlay", doc, prefix, flags @ ..] => pictures::overlay(doc, prefix, true, flags)?,
        ["iou", doc, prefix] => pictures::overlay(doc, prefix, false, &[])?,
        ["rig", weapon, doc, flags @ ..] if flags.is_empty() || flags == ["--print"] => rig::run(
            &root(),
            Path::new(weapon),
            Path::new(doc),
            !flags.is_empty(),
        )?,
        ["install", family @ ("ak" | "m4"), repo, work, names @ ..] => {
            install::run(family, Path::new(repo), Path::new(work), names)?;
        }
        ["assemble", doc, lod, names @ ..] => bake::assemble(doc, lod, names)?,
        ["recipes", repo] => bake::recipes(Path::new(repo))?,
        ["bake-ak", repo, work, names @ ..] => bake::ak(Path::new(repo), Path::new(work), names)?,
        [family @ ("ak" | "m4"), name, lod, tail @ ..] => {
            let mut photo = false;
            let mut out = PathBuf::from(format!("genos-debug/weapons/{name}_{lod}.json"));
            let mut options = tail.iter();
            while let Some(&arg) = options.next() {
                match arg {
                    "--photo" if *name == "m4_rifle" => photo = true,
                    "--out" => out = PathBuf::from(options.next().ok_or("missing output path")?),
                    _ => return Err(format!("unknown option {arg}").into()),
                }
            }
            let cmds = model::generate(family, name, lod, photo)?;
            write(&out, &Value::Array(cmds))?;
            println!("wrote {}", out.display());
        }
        ["chunks", path, doc] => {
            let list = read(path)?;
            for (i, chunk) in list
                .as_array()
                .ok_or("expected commands")?
                .chunks(1000)
                .enumerate()
            {
                write(format!("{doc}.chunk{i:03}"), &json!(chunk))?;
            }
        }
        ["report", path] => {
            let report = read(path)?;
            for field in ["high_faces", "low_faces", "total_elapsed_ms"] {
                print!("{field} {} ", report[field]);
            }
            for field in ["ray_misses", "elapsed_ms", "material_elapsed_ms"] {
                print!("{field} {} ", report["bake"][field]);
            }
            println!();
            for m in report["materials"].as_array().ok_or("missing materials")? {
                println!("{} {}", m["name"], m["texels"]);
            }
        }
        [] | ["--help" | "-h"] => println!(
            "weapon_build (ak|m4) NAME (hi|lo) [--photo] [--out FILE]
    --photo Retract the m4_rifle stock for the reference photograph
    --out FILE Write a command list (default genos-debug/weapons/NAME_LOD.json)
weapon_build rig WEAPON DOC [--print]
weapon_build assemble DOC LOD OPTION...
weapon_build install (ak|m4) ROOT WORK [NAME...]
weapon_build recipes ROOT
weapon_build bake-ak ROOT WORK [NAME...]
weapon_build clay DOC OUT [VIEWS_JSON]
weapon_build overlay DOC PREFIX [RENDER_JSON] [--fill]
weapon_build iou DOC PREFIX
weapon_build mag-ref NAME MASTER
weapon_build fit ak [--docs DIR] [--break selector|seat|sight|contact]
weapon_build fit m4 [--root DIR] [--docs DIR] [--weapon PATH] [--rifle PATH]
    [--only trigger,seat,collide,offset,sights,markings]
    [--break offset_roll|offset_pitch|shared_rail]
weapon_build chunks LIST DOC
weapon_build report BUILD_REPORT"
        ),
        _ => return Err("invalid arguments, see --help".into()),
    }
    Ok(())
}
