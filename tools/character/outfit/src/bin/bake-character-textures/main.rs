//! Bake skin and gear directly at covered UV samples, then extend island borders.
mod geometry;
mod skin;
use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::tex::uvs;
use genos_character_outfit::{
    args, fs, id, json, num, option, read, Body, Path, Result, Set, Value, Vec3,
};
use geometry::{raster, Sample};
use glam::Vec4;
use num_traits::ToPrimitive;
use skin::{Anatomy, Skin};
fn body_data(doc: &mut Value) -> Result<Body> {
    if doc["mesh"].is_null() {
        *doc = json!({"mesh":doc.take()});
    }
    if doc["mesh"]["parts"].is_null() {
        doc["mesh"]["parts"] = json!([]);
    }
    let mut body = Body::parse(doc)?;
    if let Some(groups) = doc["mesh"]["groups"]["list"].as_array() {
        for group in groups {
            if let (Some(name), Some(rows)) = (group[0].as_str(), group[1].as_array()) {
                body.parts
                    .entry(name.trim().to_owned())
                    .or_insert(rows.iter().map(|r| id(&r[0])).collect::<Result<_>>()?);
            }
        }
    }
    let existing = body.vertices.iter().copied().collect::<Set>();
    for ids in body.parts.values_mut() {
        ids.retain(|i| existing.contains(i));
        ids.sort_unstable();
        ids.dedup();
    }
    body.faces
        .retain(|(_, face)| face.len() >= 3 && face.iter().all(|i| existing.contains(i)));
    if body.vertices.is_empty() || body.faces.is_empty() {
        return Err("mesh has no geometry".into());
    }
    Ok(body)
}
fn optional(a: &mut Vec<String>, key: &str) -> Result<Option<Sheet>> {
    let path = option(a, key, String::new())?;
    if path.is_empty() {
        Ok(None)
    } else {
        Sheet::load(path).map(Some)
    }
}
// A widened triangle filter also antialiases when a supplied map is larger.
fn resize(data: &[f64], width: usize, height: usize, size: usize) -> Vec<f64> {
    let scale = num(width) / num(size);
    let support = scale.max(1.);
    let mut out = vec![0.; size * height];
    for x in 0..size {
        let center = (num(x) + 0.5) * scale - 0.5;
        let lo = (center - support).ceil().to_usize().unwrap_or_default();
        let hi = (center + support)
            .floor()
            .to_usize()
            .unwrap_or_default()
            .min(width - 1);
        for y in 0..height {
            let mut total = 0.;
            let mut sum = 0.;
            for i in lo..=hi {
                let weight = (1. - (num(i) - center).abs() / support).max(0.);
                total += weight;
                sum += data[y * width + i] * weight;
            }
            out[x * height + y] = (sum / total).round();
        }
    }
    out
}
fn gray(image: Option<Sheet>, size: usize) -> Option<Vec<f64>> {
    let image = image?;
    let data = image
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            let [red, green, blue] = p.map(f64::from);
            ((19595. * red + 38470. * green + 7471. * blue) / 65536.).round()
        })
        .collect::<Vec<_>>();
    let rows = resize(&data, image.width, image.height, size);
    Some(resize(&rows, image.height, size, size))
}
fn pad(pixels: &mut [Vec4], mask: &mut [bool], size: usize) {
    for _ in 0..14 {
        let mut fill = vec![];
        for i in 0..pixels.len() {
            if mask[i] {
                continue;
            }
            let mut sum = Vec4::ZERO;
            let mut count = 0.;
            for j in [
                i + size,
                i.wrapping_sub(size),
                if i % size == size - 1 { i } else { i + 1 },
                if i % size == 0 { i } else { i - 1 },
            ] {
                if mask.get(j) == Some(&true) {
                    sum += pixels[j];
                    count += 1.;
                }
            }
            if count > 0. {
                pixels[i] = sum / count;
                fill.push(i);
            }
        }
        if fill.is_empty() {
            break;
        }
        for i in fill {
            mask[i] = true;
        }
    }
}
fn write_maps(paths: [String; 2], size: usize, pixels: &[Vec4]) -> Result {
    let mut albedo = Vec::with_capacity(3 * pixels.len());
    let mut roughness = Vec::with_capacity(pixels.len());
    for &pixel in pixels {
        let [red, green, blue, rough] = pixel
            .to_array()
            .map(|v| (v * 255. + 0.5).to_u8().unwrap_or_default());
        albedo.extend([red, green, blue]);
        roughness.push(rough);
    }
    let [rgb, gray] = paths;
    Sheet {
        width: size,
        height: size,
        rgb: albedo,
    }
    .write(rgb)?;
    if let Some(parent) = Path::new(&gray).parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::File::create(gray)?;
    let dim = u32::try_from(size)?;
    let mut png = png::Encoder::new(file, dim, dim);
    png.set_color(png::ColorType::Grayscale);
    let mut writer = png.write_header()?;
    writer.write_image_data(&roughness)?;
    writer.finish()?;
    Ok(())
}
fn main() -> Result {
    let Some(mut a)=args("bake-character-textures --mesh DOC.json --out-albedo RGB.png --out-roughness GRAY.png [--size 1024 (64..4096)] [--ao PNG] [--curvature PNG] [--front-ref IMAGE] [--side-ref IMAGE] [--ref-strength 0.65] [--stubble 0.25] [--skin-tone fair|neutral|tan|deep]")else{return Ok(())};
    let size = option(&mut a, "--size", 1024usize)?;
    if !(64..=4096).contains(&size) {
        return Err("--size must be between 64 and 4096".into());
    }
    let path = option(&mut a, "--mesh", String::new())?;
    let rgb = option(&mut a, "--out-albedo", String::new())?;
    let gray_path = option(&mut a, "--out-roughness", String::new())?;
    if path.is_empty() || rgb.is_empty() || gray_path.is_empty() {
        return Err("expected --mesh, --out-albedo and --out-roughness".into());
    }
    let tone = match option(&mut a, "--skin-tone", "neutral".to_owned())?.as_str() {
        "fair" => Vec3::new(0.86, 0.72, 0.64),
        "neutral" => Vec3::new(0.80, 0.64, 0.54),
        "tan" => Vec3::new(0.71, 0.54, 0.43),
        "deep" => Vec3::new(0.45, 0.31, 0.24),
        _ => return Err("unknown skin tone".into()),
    };
    let skin = Skin {
        tone,
        stubble: option(&mut a, "--stubble", 0.25f64)?.clamp(0., 1.),
        strength: option(&mut a, "--ref-strength", 0.65f64)?,
        front: optional(&mut a, "--front-ref")?,
        side: optional(&mut a, "--side-ref")?,
    };
    let ao = gray(optional(&mut a, "--ao")?, size);
    let curvature = gray(optional(&mut a, "--curvature")?, size);
    if !a.is_empty() {
        return Err(format!("unknown arguments {a:?}").into());
    }
    let mut doc = read(&path)?;
    let body = body_data(&mut doc)?;
    let uv = uvs(&doc)?;
    if uv.is_empty() {
        return Err("mesh has no UVs".into());
    }
    let head = Anatomy::new(&body);
    let shade = |i: usize, mut s: Sample| {
        if let Some(map) = &ao {
            s.ao = map[i] / 255.;
        }
        if let Some(map) = &curvature {
            s.curvature = map[i] / 255.;
        }
        skin.shade(s, &head)
    };
    let background = Sample {
        ao: 1.,
        curvature: 0.5,
        head: f64::from(!body.parts.contains_key("head")),
        ..Sample::default()
    };
    let count = size * size;
    let mut pixels = vec![shade(0, background); count];
    let mut valid = vec![false; count];
    raster(&body, &uv, size, |i, s| {
        pixels[i] = shade(i, s);
        valid[i] = true;
    });
    let coverage = num(valid.iter().filter(|&&v| v).count()) * 100. / num(count);
    pad(&mut pixels, &mut valid, size);
    if ao.is_some() || curvature.is_some() {
        for (i, &covered) in valid.iter().enumerate() {
            if !covered {
                pixels[i] = shade(i, background);
            }
        }
    }
    let name = Path::new(&path)
        .file_name()
        .ok_or("invalid mesh path")?
        .to_string_lossy();
    let message = format!(
        "Baked {size}x{size} textures for {name} (UV coverage {coverage:.1}%): {rgb}, {gray_path}"
    );
    write_maps([rgb, gray_path], size, &pixels)?;
    println!("{message}");
    Ok(())
}
