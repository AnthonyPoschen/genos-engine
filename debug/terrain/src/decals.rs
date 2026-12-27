use genos_json::Value;
use genos_load::{decode_image, encode_rgb};
use genos_terrain::decals::{Decal, Paint, Tile};
use std::{fs, path::Path};

fn numbers<const N: usize>(v: &Value, key: &str) -> Result<[f64; N], String> {
    let values = v
        .get(key)
        .and_then(Value::as_array)
        .filter(|v| v.len() == N)
        .ok_or_else(|| format!("expected {N} numbers for {key}"))?;
    let mut out = [0.; N];
    for (dst, item) in out.iter_mut().zip(values) {
        *dst = item
            .as_f64()
            .ok_or_else(|| format!("invalid number in {key}"))?;
    }
    Ok(out)
}

fn integers<T: TryFrom<u64> + Copy + Default, const N: usize>(
    v: &Value,
    key: &str,
) -> Result<[T; N], String> {
    let values = v
        .get(key)
        .and_then(Value::as_array)
        .filter(|v| v.len() == N)
        .ok_or_else(|| format!("expected {N} integers for {key}"))?;
    let mut out = [T::default(); N];
    for (dst, item) in out.iter_mut().zip(values) {
        *dst = item
            .as_u64()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| format!("invalid unsigned integer in {key}"))?;
    }
    Ok(out)
}

pub(super) fn run(path: &str, output: &str) -> Result<(), String> {
    let plan = genos_json::parse(&fs::read_to_string(path).map_err(|e| e.to_string())?)?;
    let dir = Path::new(path).parent().ok_or("missing plan directory")?;
    let load = |name: &str| {
        let file = dir.join(name);
        let data = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        decode_image(&data).map_err(|e| format!("{}: {e}", file.display()))
    };
    let base = load(
        plan.get("base")
            .and_then(Value::as_str)
            .ok_or("missing base")?,
    )?;
    let size = integers(&plan, "size")?;
    let mut tile = Tile::new(
        &base,
        numbers(&plan, "repeat")?,
        numbers(&plan, "bounds")?,
        size,
    )?;
    let decals = plan
        .get("decals")
        .and_then(Value::as_array)
        .ok_or("missing decals array")?;
    for (i, d) in decals.iter().enumerate() {
        let image;
        let paint = match (d.get("image"), d.get("color")) {
            (Some(name), None) => {
                image = load(name.as_str().ok_or("expected image path")?)?;
                Paint::Image(&image)
            }
            (None, Some(_)) => Paint::Color(integers(d, "color")?),
            _ => return Err(format!("decal {i} needs exactly one of color and image")),
        };
        let yaw = d
            .get("yaw")
            .map_or(Ok(0.), |n| n.as_f64().ok_or("invalid yaw"))?;
        tile.stamp(&Decal {
            center: numbers(d, "center")?,
            size: numbers(d, "size")?,
            yaw,
            paint,
        })
        .map_err(|e| format!("decal {i}: {e}"))?;
    }
    let [w, h] = size;
    let png;
    let extension = Path::new(output).extension().and_then(|ext| ext.to_str());
    let bytes = if extension == Some("png") {
        png = encode_rgb(w, h, tile.rgb());
        &png[..]
    } else if extension == Some("rgb") {
        tile.rgb()
    } else {
        return Err("expected .png or .rgb output".into());
    };
    fs::write(output, bytes).map_err(|e| format!("{output}: {e}"))?;
    println!(r#"{{"width":{w},"height":{h},"decals":{}}}"#, decals.len());
    Ok(())
}
