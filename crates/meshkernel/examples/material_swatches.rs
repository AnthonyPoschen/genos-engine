//! Bake one rounded box per material recipe and write the full PBR set, to
//! look at a recipe or a parameter change.
//!
//! `cargo run --release -p genos-meshkernel --example material_swatches -- --help`

use std::path::PathBuf;
use std::process::ExitCode;

use genos_json::encode;
use genos_meshkernel::bake_maps::BakeOptions;
use genos_meshkernel::build_asset::{build_game_mesh, BuildRequest, OutputFormat};
use genos_meshkernel::material_bake::MaterialOptions;
use genos_meshkernel::{primitives, MaterialRef, Mesh};

const HELP: &str = "\
material_swatches — bake one rounded box per material recipe into one PBR set.

USAGE:
  material_swatches [OPTIONS] [<material>...]

POSITIONAL:
  <material>                Recipe names to bake (found as <materials>/<name>.recipe).
                            Default: every .recipe file in the materials folder.

OPTIONS:
  --out <dir>               Output folder (default: ./genos-debug/material-bake).
  --materials <dir>         Recipe folder (default: assets/materials).
  --size <px>               Map size in pixels (default: 1024).
  --box <metres>            Box edge length (default: 0.1).
  --param <m>.<p>=<value>   A material parameter override, as genos-mesh-build takes it.
  -h, --help                Show this help text and exit.

It writes <out>/source/master.json and cage.json, then the build outputs in <out>/built:
swatches_albedo.png, _normal.png, _orm.png, _material_id.png, _tint_mask.png,
_materials.json and build_report.json.
";

struct Args {
    out: PathBuf,
    materials: String,
    size: usize,
    edge: f64,
    params: Vec<String>,
    names: Vec<String>,
}

fn parse(raw: &[String]) -> Result<Option<Args>, String> {
    let mut args = Args { out: PathBuf::from("./genos-debug/material-bake"), materials: "assets/materials".to_owned(), size: 1024, edge: 0.1, params: Vec::new(), names: Vec::new() };
    let mut it = raw.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| it.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--out" => args.out = PathBuf::from(value("--out")?),
            "--materials" => args.materials = value("--materials")?,
            "--size" => args.size = value("--size")?.parse().map_err(|_| "--size is a whole number")?,
            "--box" => args.edge = value("--box")?.parse().map_err(|_| "--box is a number")?,
            "--param" => args.params.push(value("--param")?),
            other if other.starts_with('-') => return Err(format!("unknown option {other}; run with --help")),
            other => args.names.push(other.to_owned()),
        }
    }
    Ok(Some(args))
}

fn swatches(names: &[String], edge: f64) -> Result<Mesh, String> {
    let mut mesh = Mesh::new();
    let mut x = 0.0;
    for name in names {
        let mut one = primitives::cuboid([edge, edge, edge])?;
        let creases: Vec<([u64; 2], f64)> = one.model.faces.values().flat_map(|f| (0..f.len()).map(|i| ([f[i], f[(i + 1) % f.len()]], 2.5)).collect::<Vec<_>>()).collect();
        one.subdivide(3, &creases)?;
        let all: Vec<u64> = one.model.vertices.keys().copied().collect();
        one.translate_vertices(&all, [x, 0.0, 0.0])?;
        let change = mesh.append(&one);
        mesh.add_part(name, None, &change.added_vertices, &[])?;
        mesh.set_part_material(name, Some(MaterialRef::Name(name.clone())))?;
        x += edge * 2.0;
    }
    Ok(mesh)
}

fn run() -> Result<(), String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let Some(mut args) = parse(&raw)? else {
        print!("{HELP}");
        return Ok(());
    };
    if args.names.is_empty() {
        let mut found: Vec<String> = std::fs::read_dir(&args.materials)
            .map_err(|e| format!("{}: {e}", args.materials))?
            .filter_map(Result::ok)
            .filter_map(|e| e.path().file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".recipe")).map(str::to_owned))
            .collect();
        found.sort();
        args.names = found;
    }
    let mesh = swatches(&args.names, args.edge)?;
    let source = args.out.join("source");
    mesh.save_file(&source.join("master.json"))?;
    mesh.save_file(&source.join("cage.json"))?;
    let req = BuildRequest {
        source_dir: source,
        out_dir: args.out.join("built"),
        name: Some("swatches".to_owned()),
        cage_path: None,
        // AO reaches half a box: the next box is a box away, so it does not
        // shade this one (the default radius is a quarter of the whole row).
        bake: BakeOptions { size: args.size, ao_radius: Some(args.edge * 0.5), ..BakeOptions::default() },
        target_faces: None,
        format: OutputFormat::Json,
        materials: MaterialOptions {
            root: PathBuf::from("."),
            materials_dir: args.materials.clone(),
            params: args.params.iter().map(|p| MaterialOptions::parse_param(p)).collect::<Result<_, _>>()?,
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
            eprintln!("material_swatches: {err}");
            ExitCode::FAILURE
        }
    }
}
