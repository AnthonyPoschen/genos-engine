//! Draw a recipe's camouflage print on a flat, upright piece of cloth, to
//! measure it against reference photographs (`tools/character/soldier_tex/camo_check.py`).
//!
//! `cargo run --release -p genos-meshkernel --example camo_swatch -- --help`

use std::path::PathBuf;
use std::process::ExitCode;

use genos_assets::recipe::{Camo, Recipe};
use genos_meshkernel::material_bake::camo_base;
use genos_meshkernel::raster::png_rgba;

const HELP: &str = "\
camo_swatch — draw a recipe's camo print on a flat upright cloth (x right, y up).

USAGE:
  camo_swatch [OPTIONS] <material>

POSITIONAL:
  <material>              Recipe name (found as <materials>/<name>.recipe).

OPTIONS:
  --materials <dir>       Recipe folder (default: assets/materials).
  --out <dir>             Output folder (default: ./genos-debug/camo-swatch).
  --width <cm>            Cloth width in centimetres (default: 60).
  --height <cm>           Cloth height in centimetres (default: 60).
  --px-per-cm <n>         Pixels per centimetre (default: 10).
  --origin <x,y,z>        The cloth's lower-left corner in metres (default: 0,0,0).
  -h, --help              Show this help text and exit.

It writes <out>/<material>_swatch.png (sRGB, the print only: no tint, weave,
wear or dirt) and <out>/<material>_colors.json (the flat colours, linear RGB:
base_color, then each layer's colour).
";

struct Args {
    name: String,
    materials: String,
    out: PathBuf,
    width: f64,
    height: f64,
    px_per_cm: f64,
    origin: [f64; 3],
}

fn parse(raw: &[String]) -> Result<Option<Args>, String> {
    let mut args = Args { name: String::new(), materials: "assets/materials".to_owned(), out: PathBuf::from("./genos-debug/camo-swatch"), width: 60.0, height: 60.0, px_per_cm: 10.0, origin: [0.0; 3] };
    let mut it = raw.iter();
    let number = |flag: &str, v: Option<&String>| -> Result<f64, String> { v.ok_or_else(|| format!("{flag} needs a value"))?.parse::<f64>().map_err(|_| format!("{flag} is a number")) };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--materials" => it.next().ok_or("--materials needs a value")?.clone_into(&mut args.materials),
            "--out" => args.out = PathBuf::from(it.next().ok_or("--out needs a value")?),
            "--width" => args.width = number("--width", it.next())?,
            "--height" => args.height = number("--height", it.next())?,
            "--px-per-cm" => args.px_per_cm = number("--px-per-cm", it.next())?,
            "--origin" => {
                let text = it.next().ok_or("--origin needs x,y,z")?;
                let parts: Vec<f64> = text.split(',').map(str::parse::<f64>).collect::<Result<_, _>>().map_err(|_| "--origin is x,y,z in metres")?;
                args.origin = <[f64; 3]>::try_from(parts.as_slice()).map_err(|_| "--origin is x,y,z in metres")?;
            }
            other if other.starts_with('-') => return Err(format!("unknown option {other}; run with --help")),
            other => other.clone_into(&mut args.name),
        }
    }
    if args.name.is_empty() {
        return Err("name a material; run with --help".into());
    }
    if !(args.width > 0.0 && args.height > 0.0 && args.px_per_cm > 0.0) {
        return Err("--width, --height and --px-per-cm are above 0".into());
    }
    Ok(Some(args))
}

fn srgb8(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    // The first step above s * 255 - 0.5 is the nearest whole value.
    let target = s * 255.0 - 0.5;
    u8::try_from((0..=255_u8).map(f64::from).take_while(|t| *t < target).count()).unwrap_or(255)
}

fn pixels(len_cm: f64, px_per_cm: f64) -> Result<usize, String> {
    let target = len_cm * px_per_cm;
    if target > 20_000.0 {
        return Err(format!("{target} pixels is too many"));
    }
    let (mut n, mut f) = (0_usize, 0.0_f64);
    while f + 0.5 < target {
        n += 1;
        f += 1.0;
    }
    Ok(n)
}

fn run() -> Result<(), String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let Some(args) = parse(&raw)? else {
        print!("{HELP}");
        return Ok(());
    };
    let path = format!("{}/{}.recipe", args.materials, args.name);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let recipe = Recipe::parse(&text).map_err(|e| format!("{path}: {e}"))?;
    let (wide, high) = (pixels(args.width, args.px_per_cm)?, pixels(args.height, args.px_per_cm)?);
    let step = 0.01 / args.px_per_cm;
    let mut rgba = vec![255_u8; wide * high * 4];
    let mut fy = 0.0_f64;
    for row in 0..high {
        // Row 0 is the top of the cloth.
        let y = args.origin[1] + (args.height * 0.01) - (fy + 0.5) * step;
        let mut fx = 0.0_f64;
        for col in 0..wide {
            let x = args.origin[0] + (fx + 0.5) * step;
            let color = camo_base(&recipe, [x, y, args.origin[2]]);
            let at = (row * wide + col) * 4;
            for k in 0..3 {
                rgba[at + k] = srgb8(color[k]);
            }
            fx += 1.0;
        }
        fy += 1.0;
    }
    std::fs::create_dir_all(&args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;
    let png = args.out.join(format!("{}_swatch.png", args.name));
    std::fs::write(&png, png_rgba(&rgba, wide, high)).map_err(|e| format!("{}: {e}", png.display()))?;
    let mut colors = vec![recipe.base_color];
    match &recipe.camo {
        Some(Camo::Layers(layers)) => colors.extend(layers.iter().map(|l| l.color)),
        Some(Camo::Bands { colors: bands, .. }) => colors.clone_from(bands),
        None => {}
    }
    let list: Vec<String> = colors.iter().map(|c| format!("[{}, {}, {}]", c[0], c[1], c[2])).collect();
    let json = args.out.join(format!("{}_colors.json", args.name));
    std::fs::write(&json, format!("[{}]\n", list.join(", "))).map_err(|e| format!("{}: {e}", json.display()))?;
    println!("{} ({wide} x {high} px, {} px/cm)\n{}", png.display(), args.px_per_cm, json.display());
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("camo_swatch: {e}");
            ExitCode::from(2)
        }
    }
}
