use genos_json::{array, encode, float, int, object, parse, string, Value};
use std::{env, fs, path::PathBuf};

const HELP: &str = "Generate the side-handle rifle fixture from assets/test/meshes/test_rifle.json.
Usage: cargo run -p genos-weapons-debug --example side_rifle -- [--out DIR]
  --out DIR  Write meshes/test_side_rifle.json and weapons/test_side_rifle.weapon
             under DIR (default: ./genos-debug/weapons).
  -h, --help Show this help.";
const WEAPON: &str = include_str!("weapon.json");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let mut out = PathBuf::from("genos-debug/weapons");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--out" => {
                out = args
                    .next()
                    .filter(|v| !v.starts_with('-'))
                    .ok_or("--out requires DIR")?
                    .into();
            }
            _ if arg.starts_with("--out=") && arg.len() > 6 => out = arg[6..].into(),
            _ => return Err(format!("unknown argument {arg}\n{HELP}").into()),
        }
    }
    let source = fs::read_to_string("assets/test/meshes/test_rifle.json")?;
    let mesh = side_rifle(&source)?;
    let mesh_path = out.join("meshes/test_side_rifle.json");
    let weapon_path = out.join("weapons/test_side_rifle.weapon");
    fs::create_dir_all(out.join("meshes"))?;
    fs::create_dir_all(out.join("weapons"))?;
    fs::write(&mesh_path, mesh)?;
    fs::write(&weapon_path, WEAPON)?;
    println!("wrote {} {}", mesh_path.display(), weapon_path.display());
    Ok(())
}

fn field<'a>(value: &'a mut Value, key: &str) -> Result<&'a mut Value, String> {
    if let Value::Object(fields) = value {
        for (name, item) in fields {
            if name == key {
                return Ok(item);
            }
        }
    }
    Err(format!("test rifle missing {key}"))
}

fn items<'a>(value: &'a mut Value, key: &str) -> Result<&'a mut Vec<Value>, String> {
    match field(value, key)? {
        Value::Array(values) => Ok(values),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            Err(format!("expected an array for {key}"))
        }
    }
}

fn add_part(
    mesh: &mut Value,
    name: &str,
    bone: &str,
    [x0, y0, z0]: [f64; 3],
    [x1, y1, z1]: [f64; 3],
) -> Result<(), String> {
    let v = field(mesh, "next_vertex")?
        .as_i64()
        .ok_or("invalid next_vertex")?;
    let f = field(mesh, "next_face")?
        .as_i64()
        .ok_or("invalid next_face")?;
    let corners = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    let quads = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [1, 2, 6, 5],
        [0, 4, 7, 3],
    ];
    for (id, [x, y, z]) in (v..).zip(corners) {
        items(mesh, "vertices")?.push(array(vec![int(id), float(x), float(y), float(z)]));
        items(mesh, "weights")?.push(array(vec![
            int(id),
            array(vec![array(vec![string(bone), int(1)])]),
        ]));
    }
    for (id, quad) in (f..).zip(quads) {
        items(mesh, "faces")?.push(array(vec![int(id), array(quad.map(|i| int(v + i)).into())]));
    }
    let parts = items(mesh, "parts")?;
    let material = parts
        .first()
        .and_then(|part| part.get("material"))
        .cloned()
        .unwrap_or(Value::Null);
    parts.push(object([
        ("name", string(name)),
        ("parent", Value::Null),
        ("vertices", array((v..v + 8).map(int).collect())),
        ("relation", object([("kind", string("unique"))])),
        ("color", array(vec![float(0.15), float(0.15), float(0.16)])),
        ("material", material),
    ]));
    *field(mesh, "next_vertex")? = int(v + 8);
    *field(mesh, "next_face")? = int(f + 6);
    Ok(())
}

fn side_rifle(source: &str) -> Result<String, String> {
    let mut doc = parse(source)?;
    *field(&mut doc, "key")? = parse(WEAPON)?
        .get("mesh")
        .and_then(|mesh| mesh.get("key"))
        .ok_or("missing weapon mesh key")?
        .clone();
    let mesh = field(&mut doc, "mesh")?;
    add_part(
        mesh,
        "side_handle_stem",
        "charging_handle",
        [0.022, 0.036, 0.11],
        [0.040, 0.046, 0.12],
    )?;
    add_part(
        mesh,
        "side_handle_knob",
        "charging_handle",
        [0.040, 0.032, 0.105],
        [0.052, 0.050, 0.125],
    )?;
    add_part(
        mesh,
        "bolt_catch",
        "bolt_catch",
        [0.016, 0.004, 0.044],
        [0.020, 0.016, 0.056],
    )?;
    *field(mesh, "bones")? = parse(
        r#"[
        {"name": "weapon", "parent": null, "position": [0, -0.03, -0.03], "tail": [0, -0.03, 0.1], "dqs_blend": 1},
        {"name": "charging_handle", "parent": "weapon", "position": [0.031, 0.041, 0.115], "tail": [0.031, 0.041, 0.085], "dqs_blend": 1},
        {"name": "bolt_carrier", "parent": "weapon", "position": [0, 0.044, 0.06], "tail": [0, 0.044, 0.03], "dqs_blend": 1},
        {"name": "magazine", "parent": "weapon", "position": [0, 0.0129, 0.09], "tail": [0, -0.0171, 0.09], "dqs_blend": 1},
        {"name": "bolt_catch", "parent": "weapon", "position": [0.017, 0.0255, 0.0519], "tail": [0.047, 0.0255, 0.0519], "dqs_blend": 1}
    ]"#,
    )?;
    let sockets = items(&mut doc, "sockets")?;
    sockets.retain(|s| s.get("name").and_then(Value::as_str) != Some("magazine"));
    let extra = parse(
        r#"[
        {"name": "magazine", "bone": "magazine", "position": [0, 0.0129, 0.09]},
        {"name": "ejection_port", "bone": "weapon", "position": [-0.0141, 0.049, 0.095]},
        {"name": "charging_handle_grab", "bone": "charging_handle", "position": [0.046, 0.041, 0.115], "rotation": [0, 0, -90]},
        {"name": "bolt_catch_button", "bone": "bolt_catch", "position": [0.0175, 0.009, 0.05]}
    ]"#,
    )?;
    sockets.extend_from_slice(extra.as_array().ok_or("invalid sockets")?);
    Ok(fixture_json(&doc))
}

// The asset registry hashes the exact bytes, including exponents on tiny coordinates.
fn fixture_json(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let pairs = fields
                .iter()
                .map(|(name, item)| format!("{}:{}", encode(&string(name)), fixture_json(item)))
                .collect::<Vec<_>>();
            format!("{{{}}}", pairs.join(","))
        }
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(fixture_json)
                .collect::<Vec<_>>()
                .join(",")
        ),
        Value::Number(genos_json::Number::Float(x)) => format!("{x:?}"),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => encode(value),
    }
}
