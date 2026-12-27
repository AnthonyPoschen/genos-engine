use super::{classify, from_lab, lab, linear, measure, median, srgb, Sheet, Stats, DIR, SCALE};
use genos_character_outfit::{fs, json, list, num, read, Path, Result, Value, Vec3};
use num_traits::ToPrimitive;
fn patch(out: &Path, source: &Value, rect: [usize; 4]) -> Result<(Sheet, Vec<Vec3>)> {
    let input = Sheet::load(
        out.join("refs")
            .join(source["file"].as_str().ok_or("source file")?),
    )?
    .crop(rect)?;
    let w = input.width;
    let h = input.height;
    let mut image = Sheet::new(w, h, [0; 3]);
    let white = if source["white"].is_array() {
        let c: Vec3 = serde_json::from_value(source["white"].clone())?;
        Vec3::splat(source["white_albedo"].as_f64().unwrap_or(0.8)) / linear(c / 255.)
    } else {
        Vec3::ONE
    };
    let mut samples = vec![];
    for y in 0..h {
        for x in 0..w {
            let mut color = [0; 3];
            for (channel, v) in color.iter_mut().enumerate() {
                let mut values = [0; 9];
                for (i, value) in values.iter_mut().enumerate() {
                    let xx = (x + i % 3).saturating_sub(1).min(w - 1);
                    let yy = (y + i / 3).saturating_sub(1).min(h - 1);
                    *value = input.rgb[(yy * w + xx) * 3 + channel];
                }
                values.sort_unstable();
                *v = values[4];
            }
            image.rgb.as_chunks_mut::<3>().0[y * w + x] = color;
            samples.push(lab(
                linear(Vec3::from_array(color.map(f64::from)) / 255.) * white
            ));
        }
    }
    Ok((image, samples))
}
fn mean(stats: &[(&Stats, f64)], get: impl Fn(&Stats) -> f64) -> f64 {
    stats.iter().map(|(s, w)| get(s) * w).sum::<f64>() / stats.iter().map(|s| s.1).sum::<f64>()
}
fn spread(stats: &[(&Stats, f64)], get: impl Fn(&Stats) -> f64) -> f64 {
    let avg = stats.iter().map(|(s, _)| get(s)).sum::<f64>() / num(stats.len());
    (stats
        .iter()
        .map(|(s, _)| (get(s) - avg).powi(2))
        .sum::<f64>()
        / num(stats.len()))
    .sqrt()
}
fn round_to(x: f64, factor: f64) -> f64 {
    (x * factor).round_ties_even() / factor
}
fn thumb(im: &Sheet, classes: &Sheet, path: &Path) -> Result {
    let mut pair = Sheet::new(im.width * 2, im.height, [0; 3]);
    for (i, panel) in [im, classes].iter().enumerate() {
        pair.paste(panel, [i * im.width, 0], [im.width, im.height]);
    }
    let scale = (256. / num(pair.width.max(pair.height))).min(1.);
    let dims = [pair.width, pair.height].map(|v| (num(v) * scale).round().to_usize().unwrap_or(1));
    let mut sheet = Sheet::new(dims[0], dims[1], [0; 3]);
    sheet.paste(&pair, [0; 2], dims);
    sheet.write(path)
}
pub fn measure_refs(out: &Path, write: bool) -> Result {
    let refs = read(Path::new(DIR).join("camo_refs.json"))?;
    let rows = list(&refs["colors"])?;
    let palette: Vec<Vec3> = rows
        .iter()
        .map(|r| serde_json::from_value(r["lab"].clone()))
        .collect::<std::result::Result<_, _>>()?;
    let rgb: Vec<_> = palette.iter().map(|&p| srgb(from_lab(p))).collect();
    let thumbs = out.join("thumbs");
    fs::create_dir_all(&thumbs)?;
    let mut stats = vec![];
    for entry in list(&refs["patches"])? {
        let src = entry["source"].as_str().ok_or("missing source")?;
        let source = list(&refs["sources"])?
            .iter()
            .find(|s| s["id"] == src)
            .ok_or("unknown source")?;
        let rect: [usize; 4] = serde_json::from_value(entry["box"].clone())?;
        let (im, mut pixels) = patch(out, source, rect)?;
        if entry["exposure_match"] == true {
            let shift = median(&palette) - median(&pixels);
            for p in &mut pixels {
                p.x += shift;
            }
        }
        let classes: Vec<_> = pixels.iter().map(|&p| classify(p, &palette, 0.7)).collect();
        let (measured, image) = measure(
            &classes,
            im.width,
            &palette,
            &rgb,
            entry["px_per_cm"].as_f64().unwrap_or(SCALE),
        );
        println!(
            "{src}:{rect:?} coverage {:?} orient {:+.3}",
            measured.coverage, measured.orientation
        );
        thumb(
            &im,
            &image,
            &thumbs.join(format!("{src}_{}_{}.png", rect[0], rect[1])),
        )?;
        stats.push((
            measured,
            entry["weight"].as_f64().unwrap_or(1.),
            entry["scale_known"] == true,
        ));
    }
    let coverage: Vec<_> = stats
        .iter()
        .filter(|s| s.1 > 0.)
        .map(|(s, w, _)| (s, *w))
        .collect();
    let scale: Vec<_> = stats
        .iter()
        .filter(|s| s.2)
        .map(|(s, w, _)| (s, *w))
        .collect();
    if scale.is_empty() || coverage.is_empty() {
        return Err("no usable reference patches".into());
    }
    let mut result = json!({"px_per_cm":SCALE,"orientation":round_to(mean(&scale,|s|s.orientation),1e3),"orientation_spread":round_to(spread(&scale,|s|s.orientation),1e3)});
    let mut colors = vec![];
    for (i, c) in rows.iter().enumerate() {
        let name = c["name"].as_str().ok_or("unnamed color")?;
        colors.push(json!({"name":name,"lab":palette[i].map(|v|round_to(v,10.)),"linear":from_lab(palette[i]).map(|v|round_to(v,1e4)),"srgb":rgb[i]}));
        result["coverage"][name] = json!(round_to(mean(&coverage, |s| s.coverage[i]), 1e4));
        result["coverage_spread"][name] =
            json!(round_to(spread(&coverage, |s| s.coverage[i]), 1e4));
        result["blob_cm"][name] = json!(round_to(mean(&scale, |s| s.blob[i]), 100.));
        result["blobs_per_dm2"][name] = json!(round_to(mean(&scale, |s| s.density[i]), 10.));
    }
    println!("{result}");
    if write {
        result["colors"] = json!(colors);
        result["note"]=json!("Measured by soldier-tex-camo-check reference from the patches in camo_refs.json. Colours are linear albedo after the white balance to the backdrop (white_albedo).");
        let path = Path::new(DIR).join("camo_reference.json");
        fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&result)?),
        )?;
        println!("wrote {}", path.display());
    }
    Ok(())
}
