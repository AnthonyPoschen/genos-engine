use genos_json::{int, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[must_use]
pub fn args(help: &str) -> Option<Vec<String>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.iter().any(|x| x == "--help" || x == "-h") {
        println!("{help}");
        return None;
    }
    Some(args)
}
pub fn flag(args: &mut Vec<String>, key: &str) -> bool {
    if let Some(i) = args.iter().position(|x| x == key) {
        args.remove(i);
        true
    } else {
        false
    }
}
/// # Errors
/// A requested option lacks a value.
pub fn option(args: &mut Vec<String>, key: &str, default: &str) -> Result<String> {
    if let Some(i) = args.iter().position(|x| x == key) {
        args.remove(i);
        if i >= args.len() {
            return Err(format!("{key} needs a value").into());
        }
        return Ok(args.remove(i));
    }
    Ok(default.into())
}
#[must_use]
pub fn count(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}
#[must_use]
pub fn number(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}
#[must_use]
pub fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / number(v.len().max(1))
}
#[must_use]
pub fn rounded(x: f64, d: i32) -> f64 {
    let scale = 10f64.powi(d);
    (x * scale).round_ties_even() / scale
}
/// # Errors
/// A directory cannot be read.
pub fn files(dir: &Path, ext: &str, recursive: bool) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            if recursive {
                out.extend(files(&path, ext, true)?);
            }
        } else if path.extension().is_some_and(|x| x == ext) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}
/// # Errors
/// The image cannot be read or decoded.
pub fn image(path: &Path) -> Result<genos_load::Image> {
    genos_load::decode_image(&fs::read(path)?)
        .map_err(|e| format!("{}: {e:?}", path.display()).into())
}
pub mod frame;
pub mod grid;
pub fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n == 0 {
        return 0.;
    }
    f64::midpoint(values[n / 2], values[(n - 1) / 2])
}
#[must_use]
pub fn byte(x: f64) -> u8 {
    x.round_ties_even()
        .clamp(0., 255.)
        .to_string()
        .parse()
        .unwrap_or(0)
}
pub mod captures;
pub mod driver;
pub mod voxels;
