use crate::Result;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipWriter};

fn children(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| e.map(|f| f.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

fn walk(
    root: &Path,
    path: &Path,
    exclude: &[PathBuf],
    out: &Path,
    files: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    let full = root.join(path);
    if full.is_symlink() {
        return Err(format!("symbolic link: {}", path.display()).into());
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid filename")?;
    if name.contains([':', '\\'])
        || matches!(name.to_ascii_lowercase().as_str(), ".git" | ".hg" | ".svn")
    {
        return Err(format!("invalid package path: {}", path.display()).into());
    }
    if full.is_dir() {
        if name.starts_with(".build.") {
            return Err(format!("asset build still in progress: {}", path.display()).into());
        }
        if out.starts_with(&full) {
            return Err("output directory inside selected files".into());
        }
        for child in children(&full)? {
            let relative = child.strip_prefix(root)?;
            if !exclude.iter().any(|p| p == relative) {
                walk(root, relative, exclude, out, files)?;
            }
        }
    } else if full.is_file() {
        let mut header = [0; 64];
        let count = File::open(&full)?.read(&mut header)?;
        if header[..count].starts_with(b"version https://git-lfs.github.com/spec/") {
            return Err(format!("Git LFS pointer: {}", path.display()).into());
        }
        files.insert(path.to_owned());
    } else {
        return Err(format!("missing or non-regular file: {}", path.display()).into());
    }
    Ok(())
}

pub fn select(
    root: &Path,
    include: &[PathBuf],
    exclude: &[PathBuf],
    out: &Path,
) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    for path in include {
        if path.as_os_str().is_empty()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(format!("expected a relative path: {}", path.display()).into());
        }
        for ancestor in path.ancestors().skip(1) {
            if root.join(ancestor).is_symlink() {
                return Err(format!("symbolic link: {}", ancestor.display()).into());
            }
            if ancestor.file_name().is_some_and(|s| {
                [".git", ".hg", ".svn"]
                    .iter()
                    .any(|n| s.eq_ignore_ascii_case(n))
            }) {
                return Err("checkout metadata cannot be packaged".into());
            }
        }
        walk(root, path, exclude, out, &mut files)?;
        if !files.iter().any(|f| f.starts_with(path)) {
            return Err(format!("no files under {}", path.display()).into());
        }
    }
    let mut names = BTreeSet::new();
    for path in &files {
        if !names.insert(path.to_string_lossy().to_lowercase()) {
            return Err(format!("case-insensitive name collision: {}", path.display()).into());
        }
    }
    Ok(files)
}

fn append(
    zip: &mut ZipWriter<BufWriter<File>>,
    root: &Path,
    dir: &Path,
    prefix: &str,
) -> Result<()> {
    for path in children(dir)? {
        if path.is_dir() {
            append(zip, root, &path, prefix)?;
        } else {
            let name = path
                .strip_prefix(root)?
                .to_str()
                .ok_or("invalid filename")?
                .replace('\\', "/");
            let mut file = File::open(&path)?;
            let info = file.metadata()?;
            #[cfg(unix)]
            let mode = std::os::unix::fs::PermissionsExt::mode(&info.permissions()) & 0o777;
            #[cfg(not(unix))]
            let mode = 0o644;
            let options = SimpleFileOptions::default()
                .unix_permissions(mode)
                .large_file(info.len() >= u64::from(u32::MAX))
                .compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(1));
            zip.start_file(format!("{prefix}/{name}"), options)?;
            io::copy(&mut file, zip)?;
        }
    }
    Ok(())
}

pub fn archive(content: &Path, prefix: &str, path: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(path)?));
    append(&mut zip, content, content, prefix)?;
    zip.finish()?.flush()?;
    Ok(())
}

/// Validate only the files selected for distribution, including exclusions.
pub fn check_sidecars(root: &Path, files: &BTreeSet<PathBuf>) -> Result<()> {
    let mut checked = 0;
    for source in files {
        if !matches!(source.extension().and_then(|s| s.to_str()), Some("glb" | "gltf")) {
            continue;
        }
        let sidecar = genos_load::sidecar_path_for(source);
        let message = |reason: &str| format!(
            "{} {reason}. Run genos-cook --sidecar for {} and include the result",
            sidecar.display(), source.display()
        );
        if !files.contains(&sidecar) {
            return Err(message("is missing from the package").into());
        }
        let asset_id = genos_load::sha256(&fs::read(root.join(source))?);
        let geometry = genos_load::decode_geometry(&fs::read(root.join(&sidecar))?)
            .map_err(|error| message(&format!("is invalid ({error})")))?;
        if geometry.asset_id != asset_id {
            return Err(message("is stale").into());
        }
        if geometry.cluster_dags.is_empty() || geometry.cluster_dags.iter().all(|dag| dag.clusters.is_empty()) {
            return Err(message("contains no cluster geometry").into());
        }
        checked += 1;
    }
    eprintln!("Verified {checked} cooked geometry sidecars");
    Ok(())
}
