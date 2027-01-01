use genos_character_outfit::filters::{linear, srgb};
use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::tex::DIR;
use genos_character_outfit::{
    args, centre, flag, fs, json, list, num, option, percentile, read, save, Mat3, Path, PathBuf,
    Result, Vec3,
};
use num_traits::ToPrimitive;
use std::process::{Command, ExitCode};
mod measure;
mod reference;
use measure::{classify, measure, Stats};
const SCALE: f64 = 7.8;
fn lab(color: Vec3) -> Vec3 {
    let xyz = Mat3::from_cols_array(&[
        0.4124, 0.2126, 0.0193, 0.3576, 0.7152, 0.1192, 0.1805, 0.0722, 0.9505,
    ]) * color
        / Vec3::new(0.9505, 1., 1.089);
    let f = xyz.map(|v| {
        if v > 0.008_856 {
            v.cbrt()
        } else {
            7.787 * v + 16. / 116.
        }
    });
    Vec3::new(116. * f.y - 16., 500. * (f.x - f.y), 200. * (f.y - f.z))
}
fn from_lab(color: Vec3) -> Vec3 {
    let y = (color.x + 16.) / 116.;
    let xyz = Vec3::new(y + color.y / 500., y, y - color.z / 200.).map(|t| {
        if t.powi(3) > 0.008_856 {
            t.powi(3)
        } else {
            (t - 16. / 116.) / 7.787
        }
    }) * Vec3::new(0.9505, 1., 1.089);
    (Mat3::from_cols_array(&[
        3.2406, -0.9689, 0.0557, -1.5372, 1.8758, -0.204, -0.4986, 0.0415, 1.057,
    ]) * xyz)
        .clamp(Vec3::ZERO, Vec3::ONE)
}
fn median(p: &[Vec3]) -> f64 {
    percentile(p.iter().map(|c| c.x).collect(), 0.5)
}
fn fetch(out: &Path) -> Result {
    let refs = read(Path::new(DIR).join("camo_refs.json"))?;
    let dir = out.join("refs");
    fs::create_dir_all(&dir)?;
    for src in list(&refs["sources"])? {
        let path = dir.join(src["file"].as_str().ok_or("source file")?);
        if path.exists() {
            continue;
        }
        let result = Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--max-time",
                "60",
                "--user-agent",
                "genos-asset-research/1.0 (reference lookup)",
                src["download"].as_str().ok_or("download URL")?,
            ])
            .output()?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).to_string().into());
        }
        fs::write(&path, result.stdout)?;
        println!("fetched {}", path.display());
    }
    Ok(())
}
fn resize(im: &Sheet, scale: f64) -> (usize, Vec<Vec3>) {
    let [w, h] = [im.width, im.height].map(|n| {
        (num(n) * SCALE / scale)
            .round_ties_even()
            .to_usize()
            .unwrap_or_default()
            .max(8)
    });
    let range = |i: usize, n: usize, m: usize| {
        let start = (2 * i * n + m) / (2 * m);
        let end = (2 * (i + 1) * n + m) / (2 * m);
        start.min(n - 1)..end.max(start + 1).min(n)
    };
    let pixels = im.rgb.as_chunks::<3>().0;
    let mut result = vec![];
    for y in 0..h {
        for x in 0..w {
            let mut rows = vec![];
            for yy in range(y, im.height, h) {
                rows.push(
                    centre(
                        range(x, im.width, w)
                            .map(|xx| Vec3::from_array(pixels[yy * im.width + xx].map(f64::from))),
                    )
                    .round(),
                );
            }
            result.push(lab(linear(centre(rows).round() / 255.)));
        }
    }
    (w, result)
}
fn check(path: &str, colors: &Path, scale: f64, label: &str, out: &Path) -> Result<bool> {
    let reference = read(Path::new(DIR).join("camo_reference.json"))?;
    let rows = list(&reference["colors"])?;
    let names = rows
        .iter()
        .map(|r| r["name"].as_str().ok_or("missing color"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let palette: Vec<Vec3> = rows
        .iter()
        .map(|r| serde_json::from_value(r["lab"].clone()))
        .collect::<std::result::Result<_, _>>()?;
    let rgb: Vec<[u8; 3]> = rows
        .iter()
        .map(|r| serde_json::from_value(r["srgb"].clone()))
        .collect::<std::result::Result<_, _>>()?;
    let flat: Vec<Vec3> = serde_json::from_value(read(colors)?)?;
    if flat.is_empty() || scale <= 0. {
        return Err("invalid palette or resolution".into());
    }
    let flat: Vec<_> = flat.into_iter().map(lab).collect();
    let shift = median(&palette) - median(&flat);
    let shifted: Vec<_> = flat.iter().map(|&p| p + Vec3::X * shift).collect();
    let labels: Vec<_> = shifted
        .iter()
        .map(|&p| classify(p, &palette, 0.7))
        .collect();
    let (w, pixels) = resize(&Sheet::load(path)?, scale);
    let classes: Vec<_> = pixels
        .iter()
        .map(|&p| labels[classify(p, &flat, 1.)])
        .collect();
    let (stats, image) = measure(&classes, w, &palette, &rgb, SCALE);
    let mut failures = 0;
    let mut lines = vec![];
    let mut measured = json!({"orientation":stats.orientation});
    let mut record = |line: String, pass: bool| {
        failures += usize::from(!pass);
        lines.push(format!("{line}  {}", if pass { "PASS" } else { "FAIL" }));
    };
    for (i, &name) in names.iter().enumerate() {
        let ref_share = reference["coverage"][name].as_f64().ok_or("coverage")?;
        let value = stats.coverage[i];
        record(
            format!(
                "coverage {name:11} {:5.1}% ref {:5.1}%",
                value * 100.,
                ref_share * 100.
            ),
            (value - ref_share).abs() <= 0.05,
        );
        measured["coverage"][name] = json!(value);
        measured["blob_cm"][name] = json!(stats.blob[i]);
        measured["blobs_per_dm2"][name] = json!(stats.density[i]);
    }
    for (i, &name) in names.iter().enumerate() {
        if reference["coverage"][name].as_f64().unwrap_or(0.) < 0.04 || stats.coverage[i] < 0.04 {
            continue;
        }
        let size = reference["blob_cm"][name].as_f64().ok_or("blob size")?;
        let ratio = stats.blob[i] / size.max(1e-6);
        record(
            format!(
                "blob size {name:10} {:5.2} cm ref {size:5.2} cm (x{ratio:.2})",
                stats.blob[i]
            ),
            (ratio - 1.).abs() <= 0.4,
        );
    }
    let direction = reference["orientation"].as_f64().ok_or("orientation")?;
    record(
        format!("orientation {:+.3} ref {direction:+.3}", stats.orientation),
        (stats.orientation - direction).abs() <= 0.08,
    );
    for (i, &k) in labels.iter().enumerate() {
        lines.push(format!(
            "colour {i} -> {:11} dE76 {:5.1} (exposure shift {shift:+.1} L)",
            names[k],
            shifted[i].distance(palette[k])
        ));
    }
    let verdict = if failures == 0 { "PASS" } else { "FAIL" };
    lines.push(format!("{label}: {verdict} ({failures} failed)"));
    println!("{}", lines.join("\n"));
    fs::create_dir_all(out)?;
    save(
        out.join(format!("check_{label}.json")),
        &json!({"swatch":path,"measured":measured,"verdict":verdict,"lines":lines}),
    )?;
    image.write(out.join(format!("classes_{label}.png")))?;
    Ok(failures == 0)
}
fn main() -> Result<ExitCode> {
    let Some(mut a)=args("soldier-tex-camo-check fetch | reference [--write] | check SWATCH --px-per-cm N --colors FILE [--name LABEL] [--out genos-debug/soldier/camo]")else{return Ok(ExitCode::SUCCESS)};
    let out = option(&mut a, "--out", PathBuf::from("genos-debug/soldier/camo"))?;
    let write = flag(&mut a, "--write");
    let scale = option(&mut a, "--px-per-cm", 0_f64)?;
    let colors = option(&mut a, "--colors", PathBuf::new())?;
    let label = option(&mut a, "--name", String::new())?;
    match a.as_slice() {
        [cmd] if cmd == "fetch" => fetch(&out)?,
        [cmd] if cmd == "reference" => reference::measure_refs(&out, write)?,
        [cmd, path] if cmd == "check" && scale > 0. && !colors.as_os_str().is_empty() => {
            let name = if label.is_empty() {
                Path::new(path)
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .ok_or("invalid swatch name")?
            } else {
                &label
            };
            if !check(path, &colors, scale, name, &out)? {
                return Ok(ExitCode::FAILURE);
            }
        }
        _ => {
            eprintln!("expected fetch, reference or check SWATCH --px-per-cm N --colors FILE");
            return Ok(2.into());
        }
    }
    Ok(ExitCode::SUCCESS)
}
