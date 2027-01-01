use super::{json, model::num, read, root, Result, Value};
use num_traits::ToPrimitive;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn render(doc: &str, cmd: &Value) -> Result<()> {
    let status = Command::new(root().join("target/release/examples/mesh_do"))
        .arg(doc)
        .arg(cmd.to_string())
        .arg("--no-save")
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        return Err("render_view failed".into());
    }
    Ok(())
}
fn save(cmd: &mut Command, pixels: &[u8]) -> Result<()> {
    let mut child = cmd.stdin(Stdio::piped()).spawn()?;
    child
        .stdin
        .take()
        .ok_or("missing value")?
        .write_all(pixels)?;
    if !child.wait()?.success() {
        return Err("ImageMagick write failed".into());
    }
    Ok(())
}
pub fn rgb(path: &Path, width: Option<usize>) -> Result<(usize, usize, Vec<u8>)> {
    let mut cmd = Command::new("magick");
    cmd.arg(path);
    if let Some(w) = width {
        cmd.args(["-sample", &format!("{w}x")]);
    }
    let output = cmd.args(["-depth", "8", "ppm:-"]).output()?;
    if !output.status.success() {
        return Err(format!("image read failed: {}", path.display()).into());
    }
    let mut lines = output.stdout.splitn(4, |&x| x == b'\n');
    if lines.next() != Some(b"P6") {
        return Err("expected RGB image".into());
    }
    let mut size =
        std::str::from_utf8(lines.next().ok_or("missing dimensions")?)?.split_whitespace();
    let w: usize = size.next().ok_or("width")?.parse()?;
    let h: usize = size.next().ok_or("height")?.parse()?;
    if lines.next() != Some(b"255") {
        return Err("expected 8-bit pixels".into());
    }
    let bytes = lines.next().ok_or("missing pixels")?;
    if bytes.len() != w * h * 3 {
        return Err("wrong pixel count".into());
    }
    Ok((w, h, bytes.to_vec()))
}
pub fn clay(doc: &str, out: &str, spec: Option<&&str>) -> Result<()> {
    let views = if let Some(s) = spec {
        serde_json::from_str(s)?
    } else {
        read(root().join("assets/source/ak/build/views.json"))?
    };
    let views = views.as_array().ok_or("expected views array")?;
    fs::create_dir_all(format!("{out}.parts"))?;
    let mut cmd = Command::new("magick");
    cmd.args([
        "-size",
        &format!("768x{}", 384 * views.len().div_ceil(2)),
        "xc:#141418",
        "-font",
        &font()?,
        "-pointsize",
        "11",
        "-fill",
        "#ffdc50",
    ]);
    for (i, v) in views.iter().enumerate() {
        let png = format!("{out}.parts/{i}.png");
        render(
            doc,
            &json!({"command":"render_view","yaw":v[1],"pitch":v[2],"center":v[3],"extent":v[4],"size":384,"png":png,"hard_edges":40}),
        )?;
        let (x, y) = (i % 2 * 384, i / 2 * 384);
        cmd.args([
            &png,
            "-geometry",
            &format!("+{x}+{y}"),
            "-composite",
            "-annotate",
            &format!("+{}+{}", x + 4, y + 14),
            v[0].as_str().ok_or("view label")?,
        ]);
    }
    if !cmd.arg(out).status()?.success() {
        return Err("clay sheet failed".into());
    }
    Ok(())
}

fn neighbors(i: usize, w: usize, n: usize) -> impl Clone + Iterator<Item = usize> {
    [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w]
        .into_iter()
        .filter(move |&k| k < n && (k.abs_diff(i) == w || k / w == i / w))
}
fn morph(mask: &[bool], w: usize, erode: bool) -> Vec<bool> {
    (0..mask.len())
        .map(|i| {
            let mut near = neighbors(i, w, mask.len());
            if erode {
                mask[i] && near.clone().count() == 4 && near.all(|j| mask[j])
            } else {
                mask[i] || near.any(|j| mask[j])
            }
        })
        .collect()
}
fn fill(mask: &mut [bool], w: usize, limit: usize) {
    let mut seen = mask.to_vec();
    for start in 0..mask.len() {
        if seen[start] {
            continue;
        }
        let mut group = vec![start];
        seen[start] = true;
        let mut border = false;
        let mut pos = 0;
        while pos < group.len() {
            let i = group[pos];
            pos += 1;
            let near = neighbors(i, w, mask.len());
            for j in near {
                if !seen[j] {
                    seen[j] = true;
                    group.push(j);
                }
            }
            border |= i < w || i + w >= mask.len() || i % w == 0 || i % w == w - 1;
        }
        if !border && group.len() <= limit {
            for i in group {
                mask[i] = true;
            }
        }
    }
}
fn iou(a: &[bool], b: &[bool]) -> f64 {
    let mut union = 0;
    let mut common = 0;
    for (&x, &y) in a.iter().zip(b) {
        union += usize::from(x || y);
        common += usize::from(x && y);
    }
    common.to_f64().unwrap_or_default() / union.max(1).to_f64().unwrap_or_default()
}
pub fn overlay(doc: &str, prefix: &str, ak: bool, flags: &[&str]) -> Result<()> {
    let (w, h, grey, [z, y, extent]) = reference(ak)?;
    let png = format!("{prefix}_render.png");
    let mut cmd = json!({"command":"render_view","yaw":-90,"pitch":0,"center":[0,y,z],"extent":extent,"size":w,"png":png});
    for &flag in flags {
        if flag != "--fill" {
            let extra: Value = serde_json::from_str(flag)?;
            cmd.as_object_mut()
                .ok_or("expected mut")?
                .extend(extra.as_object().ok_or("expected render options")?.clone());
        }
    }
    render(doc, &cmd)?;
    let (_, height, rendered) = rgb(Path::new(&png), Some(w))?;
    let top = height.checked_sub(h).ok_or("short render")? / 2;
    let pixels = &rendered[top * w * 3..(top + h) * w * 3];
    let mut model: Vec<_> = pixels
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            (0..3)
                .map(|i| u32::from(p[i].abs_diff(pixels[i])))
                .sum::<u32>()
                > 30
        })
        .collect();
    let mut photo: Vec<_> = grey
        .iter()
        .map(|&v| v < if ak { 150 } else { 200 })
        .collect();
    photo = morph(&morph(&photo, w, true), w, false);
    if !ak {
        fill(&mut photo, w, 150);
    } else if flags.contains(&"--fill") {
        fill(&mut photo, w, usize::MAX);
    }
    let score = iou(&model, &photo);
    let mut out = Command::new("magick");
    out.args(["-size", &format!("{w}x{h}"), "-depth", "8", "rgb:-"]);
    let mut image = Vec::with_capacity(3 * w * h);
    if ak {
        let inner = morph(&morph(&model, w, true), w, true);
        for i in 0..grey.len() {
            image.extend(if model[i] == inner[i] {
                [(f64::from(grey[i]) * 0.8).to_u8().unwrap_or_default(); 3]
            } else {
                [255, 30, 30]
            });
        }
        out.args([
            "-resize",
            &format!("768x{}!", h * 768 / w),
            "-font",
            &font()?,
            "-pointsize",
            "11",
            "-fill",
            "yellow",
            "-annotate",
            "+6+14",
            &format!("IoU {score:.3} (photo dark < 150)"),
        ]);
        println!("iou {score:.3}");
    } else {
        for (&a, &b) in photo.iter().zip(&model) {
            image.extend(match (a, b) {
                (true, true) => [90, 200, 90],
                (true, false) => [220, 60, 60],
                (false, true) => [60, 110, 230],
                _ => [30; 3],
            });
        }
        fill(&mut photo, w, usize::MAX);
        fill(&mut model, w, usize::MAX);
        println!(
            "IoU {score:.4} (openings kept), IoU {:.4} with openings filled in both",
            iou(&model, &photo)
        );
    }
    save(out.arg(format!("{prefix}_overlay.png")), &image)
}

fn font() -> Result<String> {
    let output = Command::new("fc-match")
        .args(["-f", "%{file}", "sans"])
        .output()?;
    if !output.status.success() {
        return Err("cannot resolve a sans font".into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn reference(ak: bool) -> Result<(usize, usize, Vec<u8>, [f64; 3])> {
    let src = root().join("assets/source");
    let lm = read(src.join("ak/references/landmarks.json"))?;
    let path = if ak {
        src.join("ak")
            .join(lm["photo"].as_str().ok_or("expected str")?)
    } else {
        src.join("m4/references/side_m4a1_peo_soldier.jpg")
    };
    let (w, h, bytes) = rgb(&path, None)?;
    let grey: Vec<_> = bytes
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            ((19595 * u32::from(p[0]) + 38470 * u32::from(p[1]) + 7471 * u32::from(p[2]) + 32768)
                >> 16)
                .to_u8()
                .unwrap_or_default()
        })
        .collect();
    let (cx, cy) = (
        w.to_f64().unwrap_or_default() / 2.,
        h.to_f64().unwrap_or_default() / 2.,
    );
    let (z, y, scale) = if ak {
        let ppm = num(&lm["px_per_mm"]) * 1000.;
        (
            (cx - num(&lm["origin_px"][0])) / ppm,
            (num(&lm["origin_px"][1]) - cy) / ppm,
            ppm,
        )
    } else {
        let r = |x: f64| (x * 1e5).round() / 1e5;
        (
            r(0.526 - (1004.5 - cx) / 1256.),
            r(0.044 - (cy - 132.3) / 1256.),
            1256.,
        )
    };
    Ok((w, h, grey, [z, y, cx / scale]))
}
