mod decals;
mod trace;
use genos_terrain::collision::{Hull, Obstacles};
use genos_terrain::{pack, pack_with_albedo, Terrain, CELL_M, PAYLOAD_OFFSET, SPACING_M, VERSION};
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;

const HELP: &str = "genos-terrain-view
  pack INPUT.r16 OUTPUT.terrain --cells NX NZ --origin X Z --height-m MIN MAX
       [--albedo FILE.rgb]
  decals PLAN.json OUTPUT.png|OUTPUT.rgb
  grade SCENE.grades.json X Z BASE_Y
  metrics FILE.terrain
  lod INSET.terrain BASE_SPACING OFFSET_Y EYE_X EYE_Y EYE_Z
  dump FILE.terrain X Z
  sample FILE.terrain X Z LOCAL_X LOCAL_Z
  support MODEL.glb X Y Z TERRAIN_Y
  sweep MODEL.glb X Y Z END_X END_Y END_Z
  trace MODEL.glb RULES.json CLASS X Y Z END_X END_Y END_Z
  -h, --help

Pack a little-endian grid of unsigned 16-bit samples into a new file.
Each of the 256*NZ + 1 rows contains 256*NX + 1 samples in increasing X order.
Rows follow increasing Z. MIN and MAX map 0 and 65535 to heights in metres.
NX and NZ count world cells. X and Z are signed world cell coordinates.
The origin identifies the cell at the first sample.
Albedo uses the same grid, with three sRGB bytes per sample in RGB order.

Decals bakes ordered XZ stamps onto a repeating base image. Image paths are
relative to the plan. The plan gives base, repeat [metres], bounds [xmin,zmin,xmax,zmax],
size [width,height] in pixels and decals with center, size in metres, optional yaw
in radians and either color [R,G,B,A] bytes or image path. Output is RGB8.
Grade reports the authored plane, blend and resulting height at map X Z in metres.
BASE_Y is the unmodified height. Anchors use their saved position.
Metrics reads the header and checks the file length.
LOD reports each inset cell's sample stride and blend on arrival.
Use the regional sample spacing, vertical offset and camera position in metres. Dump reads one cell.
Sample returns a bilinear height at local coordinates from 0 to 256 metres.
It reports the nearest sRGB sample or null.
Support reports physical support_y, character walking_y and the tyre surface.
Supply the eye, body or wheel hub X Y Z and the bare terrain height in world metres.
Sweep tests a walker against the model's .solid nodes and reports the
.ground triangle count and hit index. Supply start and end at the feet in world metres.
Trace follows a read-only effect through named pieces using game rules for CLASS.
It reports the remaining fraction, direction and any blocking surface.
Results go to stdout as JSON.";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Err(error) = run(&args) {
        eprintln!("genos-terrain-view: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn obstacles(path: &str) -> Result<Obstacles, String> {
    let mut index = Obstacles::default();
    index.add_model(&genos_load::load_gltf_file(path).map_err(|e| e.to_string())?)?;
    index.build();
    Ok(index)
}

fn metres(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("invalid metre value {value}"))
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [cmd, path, x, z, y] if cmd == "grade" => {
            use genos_json::{array, encode, float, object};
            let p = [metres(x)?, metres(z)?];
            let base = metres(y)?;
            let mut grades = genos_terrain::grade::Grades::load(Path::new(path))?;
            grades.modifiers.sort_by_key(|m| m.priority);
            let layers = grades
                .modifiers
                .iter()
                .filter(|m| m.weight(p) > 0.)
                .map(|m| {
                    object([
                        ("id", genos_json::string(&m.id)),
                        ("target", float(m.plane(p).into())),
                        ("weight", float(m.weight(p).into())),
                        ("spacing", float(m.spacing.into())),
                        ("priority", genos_json::int(m.priority.into())),
                    ])
                })
                .collect();
            println!(
                "{}",
                encode(&object([
                    ("height", float(grades.height(p, base).into())),
                    ("layers", array(layers))
                ]))
            );
        }
        [cmd, path, output] if cmd == "decals" => decals::run(path, output)?,
        [flag] if flag == "--help" || flag == "-h" => println!("{HELP}"),
        [cmd, input, output, options @ ..] if cmd == "pack" => {
            pack_grid(Path::new(input), Path::new(output), options)?;
            metrics(&Terrain::open(Path::new(output))?);
        }
        [cmd, path, rules, class, xyz @ ..] if cmd == "trace" && xyz.len() == 6 => {
            trace::run(path, rules, class, xyz)?;
        }
        [cmd, path, x, y, z, terrain] if cmd == "support" => {
            let mut at = genos_math::Vec3::new(metres(x)?, metres(y)?, metres(z)?);
            let terrain = metres(terrain)?;
            let index = obstacles(path)?;
            at.y = index.support_height(at, terrain);
            let contact = index.surface_contact(at);
            let source = contact.source();
            let surface = contact.surface.map_or_else(
                || "null".to_owned(),
                |surface| format!(r#""{}""#, surface.as_str()),
            );
            println!(
                r#"{{"deck_triangles":{},"support_y":{},"walking_triangles":{},"walking_y":{},"surface":{surface},"surface_source":"{source}"}}"#,
                index.deck_triangles(),
                at.y,
                index.walking_triangles(),
                index.walking_height(at, at.y)
            );
        }
        [cmd, path, coordinates @ ..] if cmd == "sweep" && coordinates.len() == 6 => {
            let point = |start: usize| -> Result<Hull, String> {
                let [x, y] = pair(&coordinates[start], &coordinates[start + 1], "position")?;
                let z = coordinates[start + 2]
                    .parse()
                    .map_err(|_| "invalid Z position")?;
                Ok(Hull::walker(genos_math::Vec3::new(x, y, z)))
            };
            let index = obstacles(path)?;
            let hit = index.sweep(point(0)?, point(3)?);
            let time = hit.map_or_else(|| "null".to_owned(), |hit| hit.time.to_string());
            let face = hit
                .and_then(|h| h.triangle)
                .map_or_else(|| "null".into(), |i| i.to_string());
            println!(
                r#"{{"solid_triangles":{},"ground_triangles":{},"hit_fraction":{time},"triangle":{face}}}"#,
                index.triangles(),
                index.ground_triangles()
            );
        }
        [cmd, path, args @ ..] if cmd == "lod" && args.len() == 5 => {
            let read = |i: usize| metres(&args[i]);
            let data = Terrain::open(Path::new(path))?;
            let lod = genos_terrain::InsetLod::new(&data, read(0)?, read(1)?)?;
            let eye = [read(2)?, read(3)?, read(4)?];
            let mut cells = Vec::new();
            if lod.visible(eye, false) {
                for z in 0..lod.divisions() {
                    for x in 0..lod.divisions() {
                        let step = lod.step(eye, [x, z], 0);
                        let blend = lod.blend(eye, [x, z], step);
                        cells.push(format!(r#"{{"local":[{x},{z}],"step":{step},"blend":{blend}}}"#));
                    }
                }
            }
            println!(r#"{{"cells":[{}]}}"#, cells.join(","));
        }
        [cmd, path] if cmd == "metrics" => metrics(&Terrain::open(Path::new(path))?),
        [cmd, path, x, z] if cmd == "dump" => {
            dump(&Terrain::open(Path::new(path))?, pair(x, z, "cell")?)?;
        }
        [cmd, path, x, z, local_x, local_z] if cmd == "sample" => {
            let cell = pair(x, z, "cell")?;
            let local = pair(local_x, local_z, "local coordinates")?;
            let tile = Terrain::open(Path::new(path))?.load_cell(cell)?;
            let height = tile.height_at(local[0], local[1]).ok_or_else(|| {
                format!("local coordinates {local:?} outside 0..={CELL_M} metres")
            })?;
            let color = tile
                .albedo_at(local[0], local[1])
                .map_or_else(|| "null".into(), |rgb| format!("{rgb:?}"));
            println!(
                r#"{{"cell":{cell:?},"local_m":{local:?},
  "height_m":{height},"albedo_srgb":{color}}}"#
            );
        }
        _ => return Err(format!("invalid arguments\n{HELP}")),
    }
    Ok(())
}

fn pair<T: FromStr>(a: &str, b: &str, name: &str) -> Result<[T; 2], String> {
    let parse = |v: &str| v.parse().map_err(|_| format!("invalid {name} value '{v}'"));
    Ok([parse(a)?, parse(b)?])
}

fn pack_grid(input: &Path, output: &Path, options: &[String]) -> Result<(), String> {
    let (mut cells, mut origin, mut heights) = (None, None, None);
    let mut albedo = None;
    let mut options = options.iter();
    while let Some(flag) = options.next() {
        let Some(a) = options.next() else {
            return Err(format!("missing argument for {flag}"));
        };
        if flag == "--albedo" && albedo.is_none() {
            albedo = Some(Path::new(a));
            continue;
        }
        let b = options
            .next()
            .ok_or_else(|| format!("{flag} needs two arguments"))?;
        match flag.as_str() {
            "--cells" if cells.is_none() => cells = Some(pair(a, b, flag)?),
            "--origin" if origin.is_none() => origin = Some(pair(a, b, flag)?),
            "--height-m" if heights.is_none() => heights = Some(pair(a, b, flag)?),
            _ => return Err(format!("unknown or repeated pack option '{flag}'")),
        }
    }
    let origin = origin.ok_or("missing --origin X Z")?;
    let cells = cells.ok_or("missing --cells NX NZ")?;
    let heights = heights.ok_or("missing --height-m MIN MAX")?;
    match albedo {
        Some(path) => pack_with_albedo(input, path, output, origin, cells, heights),
        None => pack(input, output, origin, cells, heights),
    }
}

fn metrics(terrain: &Terrain) {
    let origin = terrain.origin();
    let cells = terrain.cells();
    let height = terrain.height_m();
    let stride = terrain.cell_bytes();
    let albedo = if terrain.has_albedo() {
        "rgb8_srgb"
    } else {
        "none"
    };
    let bytes = terrain.file_bytes();
    println!(
        r#"{{
  "version":{VERSION},"origin":{origin:?},"cells":{cells:?},
  "cell_m":{CELL_M},"spacing_m":{SPACING_M},"height_m":{height:?},
  "encoding":"unorm16_le","albedo_encoding":"{albedo}",
  "payload_offset":{PAYLOAD_OFFSET},"cell_bytes":{stride},"file_bytes":{bytes}
}}"#
    );
}

fn dump(terrain: &Terrain, cell: [i32; 2]) -> Result<(), String> {
    let tile = terrain.load_cell(cell)?;
    let offset = terrain.offset(cell).ok_or("invalid cell offset")?;
    let bytes = tile.bytes().len();
    let hash = tile
        .bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let mut min = f32::MAX;
    let mut max = f32::MIN;
    for z in 0..=CELL_M / SPACING_M {
        for x in 0..=CELL_M / SPACING_M {
            let h = tile.height(x, z);
            min = min.min(h);
            max = max.max(h);
        }
    }
    println!(
        r#"{{
  "cell":{cell:?},"offset":{offset},"bytes":{bytes},
  "hash_fnv1a64":"{hash:016x}","min_m":{min},"max_m":{max}
}}"#
    );
    Ok(())
}
