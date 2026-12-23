//! Bake one rounded box per material recipe and write the full PBR set, to
//! look at a recipe or a parameter change.
//!
//! `cargo run --release -p genos-meshkernel --example material_swatches -- --help`

use std::path::PathBuf;
use std::process::ExitCode;

use genos_json::encode;
use genos_meshkernel::bake_maps::BakeOptions;
use genos_meshkernel::build_asset::{build_game_mesh, BuildMode, BuildRequest, OutputFormat};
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
  --box <metres>            Swatch size: box edge and sphere diameter (default: 0.1).
  --shape <shape>           box (rounded box), sphere, object (a turned knob with
                            chamfers and a groove) or all (a sphere over a knob)
                            (default: box).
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
    shape: Shape,
    params: Vec<String>,
    names: Vec<String>,
}

fn parse(raw: &[String]) -> Result<Option<Args>, String> {
    let mut args = Args { out: PathBuf::from("./genos-debug/material-bake"), materials: "assets/materials".to_owned(), size: 1024, edge: 0.1, shape: Shape::Box, params: Vec::new(), names: Vec::new() };
    let mut it = raw.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| it.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--out" => args.out = PathBuf::from(value("--out")?),
            "--materials" => args.materials = value("--materials")?,
            "--size" => args.size = value("--size")?.parse().map_err(|_| "--size is a whole number")?,
            "--box" => args.edge = value("--box")?.parse().map_err(|_| "--box is a number")?,
            "--shape" => args.shape = Shape::parse(&value("--shape")?)?,
            "--param" => args.params.push(value("--param")?),
            other if other.starts_with('-') => return Err(format!("unknown option {other}; run with --help")),
            other => args.names.push(other.to_owned()),
        }
    }
    Ok(Some(args))
}

/// The shapes one swatch column holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Box,
    Sphere,
    Object,
    All,
}

impl Shape {
    fn parse(text: &str) -> Result<Shape, String> {
        match text {
            "box" => Ok(Shape::Box),
            "sphere" => Ok(Shape::Sphere),
            "object" => Ok(Shape::Object),
            "all" => Ok(Shape::All),
            other => Err(format!("--shape {other:?}: box, sphere, object or all")),
        }
    }

    /// The shapes, top row first.
    fn rows(self) -> &'static [Shape] {
        match self {
            Shape::Box => &[Shape::Box],
            Shape::Sphere => &[Shape::Sphere],
            Shape::Object => &[Shape::Object],
            Shape::All => &[Shape::Sphere, Shape::Object],
        }
    }
}

/// One swatch shape, `edge` across, centred on the origin.
fn shape(kind: Shape, edge: f64) -> Result<Mesh, String> {
    match kind {
        Shape::Sphere => primitives::uv_sphere(edge * 0.5, 64, 32),
        // A turned knob: a chamfered foot, a groove, a step and a domed cap, so
        // a recipe shows its convex edge wear, its cavity dirt and its
        // pattern on flat, curved and conical faces.
        Shape::Object => {
            let r = edge * 0.5;
            let profile = [
                [0.0, 0.0],
                [r * 0.94, 0.0],
                [r, r * 0.06],
                [r, r * 0.36],
                [r * 0.94, r * 0.42],
                [r * 0.72, r * 0.42],
                [r * 0.72, r * 0.52],
                [r * 0.8, r * 0.52],
                [r * 0.8, r * 0.9],
                [r * 0.74, r * 0.96],
                [r * 0.55, r * 1.0],
                [r * 0.3, r * 1.12],
                [0.0, r * 1.16],
            ];
            let mut one = primitives::lathe(&profile, 48, false)?;
            let all: Vec<u64> = one.model.vertices.keys().copied().collect();
            one.translate_vertices(&all, [0.0, -r * 0.58, 0.0])?;
            Ok(one)
        }
        Shape::Box | Shape::All => {
            let mut one = primitives::cuboid([edge, edge, edge])?;
            let creases: Vec<([u64; 2], f64)> = one.model.faces.values().flat_map(|f| (0..f.len()).map(|i| ([f[i], f[(i + 1) % f.len()]], 2.5)).collect::<Vec<_>>()).collect();
            one.subdivide(3, &creases)?;
            Ok(one)
        }
    }
}

fn swatches(names: &[String], edge: f64, kind: Shape) -> Result<Mesh, String> {
    let mut mesh = Mesh::new();
    let mut x = 0.0;
    for name in names {
        let mut y = 0.0;
        let mut added = Vec::new();
        for row in kind.rows() {
            let mut one = shape(*row, edge)?;
            let all: Vec<u64> = one.model.vertices.keys().copied().collect();
            one.translate_vertices(&all, [x, y, 0.0])?;
            added.extend(mesh.append(&one).added_vertices);
            y -= edge * 1.6;
        }
        mesh.add_part(name, None, &added, &[])?;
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
    let mesh = swatches(&args.names, args.edge, args.shape)?;
    let source = args.out.join("source");
    mesh.save_file(&source.join("master.json"))?;
    mesh.save_file(&source.join("cage.json"))?;
    let req = BuildRequest {
        source_dir: source,
        out_dir: args.out.join("built"),
        name: Some("swatches".to_owned()),
        mode: BuildMode::Cage,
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
            finish_layers: false,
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
