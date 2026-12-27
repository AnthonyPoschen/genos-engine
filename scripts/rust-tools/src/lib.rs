//! Command-line maintenance tools that run without a graphics device.
pub mod baseline;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[must_use]
pub fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or(Path::new("."))
}

/// # Errors
/// Reports unreadable directories or entries.
pub fn files(base: &Path, extensions: &[&str], skip: &[&str]) -> Result<Vec<PathBuf>> {
    let mut found = vec![];
    let mut dirs = vec![base.to_owned()];
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(dir)? {
            let entry = item?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                if !skip.contains(&entry.file_name().to_str().unwrap_or("")) {
                    dirs.push(path);
                }
            } else if extensions.contains(&path.extension().and_then(|x| x.to_str()).unwrap_or(""))
                && path.is_file()
            {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

pub type Counts = BTreeMap<String, usize>;

/// # Errors
/// Reports invalid baseline rows and files whose counts changed.
pub fn compare(
    title: &str,
    label: &str,
    file: &str,
    found: &Counts,
    include: impl Fn(&str) -> bool,
) -> Result<()> {
    let mut allowed = Counts::new();
    let source = fs::read_to_string(root().join("lint").join(file))?;
    for (name, n) in baseline::parse(&source)? {
        if include(name) {
            allowed.insert(name.into(), n);
        }
    }
    let mut bad = false;
    for name in allowed.keys().chain(found.keys()).collect::<BTreeSet<_>>() {
        let count = found.get(name).copied().unwrap_or(0);
        let max = allowed.get(name).copied().unwrap_or(0);
        if max != count {
            bad = true;
            let reason = if count > max {
                "new occurrence"
            } else {
                "baseline is high"
            };
            eprintln!("{reason}: {name}: {count} {label}, baseline {max}");
        }
    }
    println!(
        "{title}: {} {label} (warn), baseline {}",
        found.values().sum::<usize>(),
        allowed.values().sum::<usize>()
    );
    if bad {
        return Err("baseline mismatch".into());
    }
    Ok(())
}

pub const SHADERS: &[&str] = &["glsl", "comp", "vert", "frag"];
