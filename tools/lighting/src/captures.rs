use crate::{
    byte, count, files,
    frame::{depth, linear, luma, Frame},
    number, rounded, Result,
};
use genos_json::{float, object, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
/// # Errors
/// The log or its companion report cannot be read.
pub fn report(path: &Path, dir: &Path) -> Result<String> {
    let mut text = String::from_utf8_lossy(&fs::read(path)?).into_owned();
    let extra = dir.join("report.md");
    if path != extra && extra.exists() {
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(&fs::read(extra)?));
    }
    Ok(text)
}
#[must_use]
pub fn marks(text: &str) -> Vec<(&str, usize)> {
    text.lines()
        .filter_map(|line| {
            let (tag, frame) = line.split_once("MARK ")?.1.split_once(" frame=")?;
            Some((
                tag,
                frame
                    .split(|c: char| !c.is_ascii_digit())
                    .next()?
                    .parse()
                    .ok()?,
            ))
        })
        .collect()
}
pub type Row<'a> = BTreeMap<&'a str, usize>;
#[must_use]
pub fn rows<'a>(text: &'a str, kind: &str) -> Vec<Row<'a>> {
    text.lines()
        .filter_map(|line| {
            let (_, fields) = line.split_once(kind)?.1.split_once(" frame ")?;
            let mut words = fields.split_whitespace();
            let frame = words.next()?.parse().ok()?;
            let mut row = BTreeMap::from([("frame", frame)]);
            while let (Some(k), Some(v)) = (words.next(), words.next()) {
                if let Ok(value) = v.parse() {
                    row.insert(k, value);
                }
            }
            Some(row)
        })
        .collect()
}
/// # Errors
/// The capture directory cannot be read.
pub fn find(dir: &Path, tag: &str, kind: &str) -> Result<Option<PathBuf>> {
    Ok(files(dir, "png", false)?.into_iter().rev().find(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.starts_with(&format!("{tag}-")) && n.ends_with(&format!("-{kind}.png"))
        })
    }))
}
/// # Errors
/// The directory cannot be created or the file cannot be written.
pub fn save(path: &Path, data: impl AsRef<[u8]>) -> Result {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, data)?;
    Ok(())
}
/// # Errors
/// A capture cannot be decoded or the heatmap cannot be saved.
pub fn darker(
    live: &Path,
    other: &Path,
    dist: Option<&Path>,
    alb: Option<&Path>,
    mask: Option<(&Frame, bool)>,
    heat: Option<&Path>,
) -> Result<Value> {
    let a = crate::image(live)?;
    let b = crate::image(other)?;
    let codes = Frame::from_rgb(&a, luma);
    let mut other_codes = Frame::from_rgb(&b, luma);
    let mut other_linear = Frame::from_rgb(&b, linear);
    if other_codes.size() != codes.size() {
        let channels =
            [0, 1, 2].map(|i| Frame::from_rgb(&b, |p| f64::from(p[i])).resize(&codes, false));
        let rgb: Vec<_> = (0..codes.v.len())
            .map(|i| channels.each_ref().map(|f| byte(f.v[i])))
            .collect();
        other_codes = Frame::make(codes.w, codes.h, |x, y| luma(&rgb[y * codes.w + x]));
        other_linear = Frame::make(codes.w, codes.h, |x, y| linear(&rgb[y * codes.w + x]));
    }
    let near = dist
        .filter(|p| p.exists())
        .map(|p| Frame::load(p, depth))
        .transpose()?
        .map(|f| f.resize(&codes, true));
    let red = alb
        .map(|p| Frame::load(p, |v| f64::from(v[0] >= 115 && v[1] < 90 && v[2] < 90)))
        .transpose()?
        .map(|f| f.resize(&codes, true));
    let selected = mask.map(|(m, axis)| (m.resize(&codes, true), axis));
    let (mut n, mut dark, mut apart, mut sum, mut abs, mut ly, mut oy) = (0, 0, 0, 0., 0., 0., 0.);
    let mut rgb = vec![];
    for (i, &v) in codes.v.iter().enumerate() {
        let use_pixel = near.as_ref().is_none_or(|f| f.v[i] < 6.)
            && red.as_ref().is_none_or(|f| f.v[i] > 0.)
            && selected
                .as_ref()
                .is_none_or(|(m, axis)| (m.v[i] > 0.) == *axis);
        let gap = other_codes.v[i].round_ties_even() - v.round_ties_even();
        if use_pixel {
            n += 1;
            dark += usize::from(gap >= 20.);
            apart += usize::from(gap.abs() >= 20.);
            sum += gap;
            abs += gap.abs();
            ly += linear(&a.pixels[4 * i..]);
            oy += other_linear.v[i];
        }
        if heat.is_some() {
            rgb.extend(if use_pixel && gap.abs() >= 20. {
                [220, 30, 30]
            } else {
                [byte(v); 3]
            });
        }
    }
    if let Some(path) = heat {
        save(path, genos_load::encode_rgb(a.width, a.height, &rgb))?;
    }
    let avg = |x, d| {
        if n > 0 {
            float(rounded(x / number(n), d))
        } else {
            Value::Null
        }
    };
    Ok(object([
        ("red_near_pixels", count(n)),
        ("darker_by_20", count(dark)),
        ("apart_by_20", count(apart)),
        ("share_apart_20", avg(number(apart), 4)),
        ("share", avg(number(dark), 4)),
        ("mean_code_delta", avg(sum, 2)),
        ("mean_abs_codes", avg(abs, 2)),
        ("near_luma_live", avg(ly, 4)),
        ("near_luma_other", avg(oy, 4)),
    ]))
}
