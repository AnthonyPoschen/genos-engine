use super::{fs, Path, Result};
use genos_character::document;
use serde_json::json;
use std::{fmt::Write, process::Command};

fn canvas(size: &str) -> Result<Command> {
    let mut cmd = Command::new("magick");
    let font = String::from_utf8(
        Command::new("fc-match")
            .args(["-f", "%{file}", "sans"])
            .output()?
            .stdout,
    )?;
    cmd.args([
        "-size",
        size,
        "xc:#181818",
        "-font",
        font.trim(),
        "-pointsize",
        "11",
        "-fill",
        "#ffdc5a",
    ]);
    Ok(cmd)
}
fn finish(cmd: &mut Command, out: &Path) -> Result<()> {
    if !cmd.arg(out).status()?.success() {
        return Err("could not save contact sheet".into());
    }
    println!("{}", out.display());
    Ok(())
}
pub fn ear(doc: &Path, out: &Path, label: &str) -> Result<()> {
    fs::create_dir_all(out)?;
    let dir = out.canonicalize()?;
    let ear = [0.07, 0.122, -0.03];
    let head = [0., 0.135, 0.];
    let views = [
        ("side", 90, ear, 0.045),
        ("side_curv", 90, ear, 0.045),
        ("side_flat", 90, ear, 0.045),
        ("q_front", 40, ear, 0.05),
        ("q_back", 140, ear, 0.05),
        ("back", 180, [0.05, 0.122, -0.03], 0.05),
        ("head_side", 90, head, 0.14),
        ("head_qback", 135, head, 0.14),
        ("head_back", 180, head, 0.14),
    ];
    let mut commands = vec![];
    let mut cmd = canvas("768x768")?;
    for (i, (name, yaw, center, extent)) in views.into_iter().enumerate() {
        let path = dir.join(format!("{name}.png"));
        let mut render = json!({"command":"render_view","part":"head","size":256,"png":path,"yaw":yaw,"center":center,"extent":extent});
        if matches!(i, 1 | 7) {
            render["shading"] = "curvature".into();
        }
        if i == 2 {
            render["hard_edges"] = 1.into();
        }
        commands.push(render);
        let (x, y) = (i % 3 * 256, i / 3 * 256);
        cmd.arg(path).args([
            "-geometry",
            &format!("+{x}+{y}"),
            "-composite",
            "-annotate",
            &format!("+{}+{}", x + 4, y + 14),
            &format!("{label} {name}"),
        ]);
    }
    document::batch(doc, &commands, None)?;
    finish(&mut cmd, &dir.join("ear_sheet.png"))
}
pub fn clay(before: &Path, after: &Path, out: &Path, label: &str) -> Result<()> {
    let folder = out.with_file_name(format!(
        "{}_views",
        out.file_stem().ok_or("missing output")?.to_string_lossy()
    ));
    fs::create_dir_all(&folder)?;
    let dir = folder.canonicalize()?;
    let mut cmd = canvas("768x638")?;
    cmd.args(["-annotate", "+6+14", label]);
    let views = [
        ("front", 0, 0),
        ("three-quarter", 40, 0),
        ("side", 90, 0),
        ("low side", 65, -25),
        ("side curvature", 90, 0),
        ("back three-quarter", 125, -5),
    ];
    for (j, (tag, path)) in [("before", before), ("after", after)]
        .into_iter()
        .enumerate()
    {
        let mut commands = vec![];
        for (i, (name, yaw, pitch)) in views.into_iter().enumerate() {
            let png = dir.join(format!("{tag}_{}.png", name.replace(' ', "_")));
            let mut render = json!({"command":"render_view","size":384,"png":png,"yaw":yaw,"pitch":pitch,"center":[0.,1.575,0.03],"extent":0.105});
            if i == 4 {
                render["shading"] = "curvature".into();
            }
            commands.push(render);
            let (x, y) = ((i % 2 * 2 + j) * 192, 20 + i / 2 * 206);
            cmd.arg("(").arg(png).args([
                "-resize",
                "192x192",
                ")",
                "-geometry",
                &format!("+{x}+{}", y + 14),
                "-composite",
                "-annotate",
                &format!("+{}+{}", x + 4, y + 11),
                &format!("{tag}: {name}"),
            ]);
        }
        document::batch(path, &commands, None)?;
    }
    finish(&mut cmd, out)
}

pub fn trace(photo: &Path, [x0, y0, x1, y1]: [usize; 4], threshold: f64, out: &Path) -> Result<()> {
    if x1 <= x0 || y1 <= y0 {
        return Err("empty crop".into());
    }
    let (width, height) = (x1 - x0, y1 - y0);
    let output = Command::new("magick")
        .arg(photo)
        .args([
            "-crop",
            &format!("{width}x{height}+{x0}+{y0}"),
            "+repage",
            "-grayscale",
            "Rec601Luma",
            "-depth",
            "8",
            "gray:-",
        ])
        .output()?;
    if !output.status.success() || output.stdout.len() != width * height {
        return Err("expected crop within image bounds".into());
    }
    let pixels = blur_scan(output.stdout, width, height);
    let rows: Vec<_> = pixels
        .chunks_exact(width)
        .map(|row| row.iter().rposition(|&v| f64::from(v) < threshold))
        .collect();
    let mut csv = String::from("row,col\n");
    for (i, &col) in rows.iter().enumerate() {
        let Some(x) = col else { continue };
        let mut local: Vec<_> = rows[i.saturating_sub(4)..(i + 5).min(height)]
            .iter()
            .flatten()
            .copied()
            .collect();
        local.sort_unstable();
        let count = local.len();
        if (2 * x).abs_diff(local[count / 2] + local[(count - 1) / 2]) <= 8 {
            writeln!(csv, "{},{}", y0 + i, x0 + x)?;
        }
    }
    fs::write(out, csv)?;
    Ok(())
}

// Three extended box passes per axis for sigma 2.5. With radius two,
// variance 2.5²/3 gives weights 83/420 on the five interior samples
// and 5/840 at each end. Quantize between passes, as for an 8-bit photo.
fn blur_scan(mut src: Vec<u8>, width: usize, height: usize) -> Vec<u8> {
    let mut dst = src.clone();
    for (rows, cols, stride, step) in [(height, width, width, 1), (width, height, 1, width)] {
        for _ in 0..3 {
            for row in 0..rows {
                let base = row * stride;
                for col in 0..cols {
                    let read = |offset: isize| {
                        u32::from(
                            src[base + col.saturating_add_signed(offset).min(cols - 1) * step],
                        )
                    };
                    let sum = (-2..=2).map(read).sum::<u32>() * 166 + (read(-3) + read(3)) * 5;
                    dst[base + col * step] = u8::try_from((sum + 420) / 840).unwrap_or_default();
                }
            }
            std::mem::swap(&mut src, &mut dst);
        }
    }
    src
}
