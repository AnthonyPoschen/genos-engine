use super::{number, wall::Segment, Grid, Outline, Point, Result, PX};
use num_traits::ToPrimitive;
use std::{fmt::Write, fs, path::Path, process::Command};

pub fn overlay(
    grid: &Grid,
    shape: &Outline,
    relief: &[f64],
    sections: &[Vec<Segment>],
    path: &Path,
) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let raster = dir.path().join("relief.rgb");
    let mut pixels = Vec::new();
    for &value in relief.iter().rev() {
        let v = (value / 1.5).clamp(-1., 1.);
        let channel = |x: f64| 128. + 127. * x.max(0.) - 60. * (-x).max(0.);
        if v.is_finite() {
            pixels.extend(
                [channel(v), 110. - 40. * v.abs(), channel(-v)]
                    .map(|x| x.to_u8().unwrap_or_default()),
            );
        } else {
            pixels.extend([25_u8; 3]);
        }
    }
    fs::write(&raster, pixels)?;
    let scale = 384. / number(grid.h.max(grid.w));
    let pos = |p: Point| (Point::new(number(grid.w), number(grid.h)) - (p - grid.lo) / PX) * scale;
    let mut draw = String::from("fill none stroke '#ff3c3c' stroke-width 2 polygon ");
    for &p in &shape.reference {
        let q = pos(p);
        write!(draw, "{:.2},{:.2} ", q.x, q.y)?;
    }
    draw.push_str("stroke-width 1 stroke none fill '#50ff50' ");
    for &p in &shape.model {
        let q = pos(p);
        write!(draw, "point {:.2},{:.2} ", q.x, q.y)?;
    }
    for (name, &p) in &shape.marks {
        let [x, y] = pos(p).to_array();
        write!(draw,"stroke yellow fill none circle {x},{y} {},{y} stroke none fill yellow text {},{} '{name:.10}' ",x+3.,x+4.,y+4.)?;
    }
    draw.push_str("fill white text 4,13 'Red ridge, blue groove. Red tracing, green model.' ");
    for (k, segments) in sections.iter().enumerate() {
        let center = segments
            .iter()
            .filter(|s| s.ear)
            .map(|s| s.start.z)
            .sum::<f64>()
            / number(segments.iter().filter(|s| s.ear).count());
        let left = 384 + 192 * k;
        let label = ["cavum", "cymba"][k];
        write!(draw,"stroke none fill white text {},14 '{label} section, top view' text {},28 'front left, out up' ",left+4,left+4)?;
        let project = |p: super::Vec3| {
            Point::new(number(left) + 96., 330.)
                - Point::new(p.z - center, p.x - 0.04) * (192. / 0.045)
        };
        for segment in segments {
            if (segment.start.z - center).abs() >= 0.022 || segment.start.x <= 0.035 {
                continue;
            }
            let color = if !segment.ear {
                "gray"
            } else if segment.back {
                "orange"
            } else {
                "yellow"
            };
            let (a, b) = (project(segment.start), project(segment.end));
            write!(
                draw,
                "stroke {color} line {:.2},{:.2} {:.2},{:.2} ",
                a.x, a.y, b.x, b.y
            )?;
        }
    }
    let font = String::from_utf8(
        Command::new("fc-match")
            .args(["-f", "%{file}", "sans"])
            .output()?
            .stdout,
    )?;
    let status = Command::new("magick")
        .args(["-depth", "8", "-size", &format!("{}x{}", grid.w, grid.h)])
        .arg(raster)
        .args([
            "-resize",
            "384x384",
            "-background",
            "#0f0f0f",
            "-extent",
            "768x384",
            "-font",
            font.trim(),
            "-pointsize",
            "10",
            "-draw",
            &draw,
        ])
        .arg(path)
        .status()?;
    if !status.success() {
        return Err("overlay drawing failed".into());
    }
    println!("{}", path.display());
    Ok(())
}
