use crate::{Geometry, Result};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufWriter, Read, Seek, Write},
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
        if name.rsplit_once(".gcook.tmp").is_some_and(|(_, pid)| pid.parse::<u32>().is_ok()) {
            return Ok(());
        }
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
    unique_names(&files)?;
    Ok(files)
}

fn unique_names(files: &BTreeSet<PathBuf>) -> Result<()> {
    let mut names = BTreeSet::new();
    for path in files {
        if !names.insert(path.to_string_lossy().to_lowercase()) {
            return Err(format!("case-insensitive name collision: {}", path.display()).into());
        }
    }
    Ok(())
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
                .large_file(info.len() >= u64::from(u32::MAX));
            let mut magic = [0; 4];
            if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gcook")) && info.len() >= 4 {
                file.read_exact(&mut magic)?;
                file.rewind()?;
            }
            let options = if &magic == genos_load::runtime_model::MAGIC {
                options.compression_method(zip::CompressionMethod::Stored)
            } else {
                options.compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1))
            };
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

fn model(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("glb") || ext.eq_ignore_ascii_case("gltf")
    })
}

/// Select outputs from the source list so orphaned records cannot enter the archive.
pub fn prepare_geometry(
    root: &Path,
    files: &mut BTreeSet<PathBuf>,
    exclude: &[PathBuf],
    mode: Geometry,
) -> Result<Vec<PathBuf>> {
    use genos_cook::{cook_sidecar, sidecar_dependencies, Outcome, Threads};
    let cook = mode != Geometry::Verify;
    let mut outputs = BTreeSet::new();
    let mut rebuilt = 0;
    let models: Vec<_> = files.iter().filter(|path| model(path)).cloned().collect();
    let mut buffers = BTreeSet::new();
    let mut images = BTreeSet::new();
    for source in &models {
        let output = genos_load::sidecar_path_for(source);
        if !outputs.insert(output.clone()) {
            return Err(format!("multiple models produce {}", output.display()).into());
        }
        let full = root.join(source);
        if !cook && !files.contains(&output) {
            return Err(format!("{} is missing from the package", output.display()).into());
        }
        let dependencies = sidecar_dependencies(&full)
            .map_err(|e| format!("{} is invalid ({e})", source.display()))?;
        let model_buffers = if mode == Geometry::CookedOnly {
            genos_cook::sidecar_buffers(&full)?
        } else {
            Vec::new()
        };
        for dependency in dependencies {
            let path = dependency.canonicalize()?;
            let relative = path.strip_prefix(root)?;
            if !files.contains(relative) {
                return Err(format!("{} needs {} in the package", source.display(), path.display()).into());
            }
            if mode == Geometry::CookedOnly {
                if model_buffers.contains(&dependency) {
                    buffers.insert(relative.to_owned());
                } else {
                    images.insert(relative.to_owned());
                }
            }
        }
        if cook {
            if exclude.iter().any(|p| output.starts_with(p)) || root.join(&output).is_symlink() {
                return Err(format!("cannot cook excluded or linked {}", output.display()).into());
            }
            if cook_sidecar(&full, Threads::all())
                .map_err(|e| format!("{}: {e}", source.display()))?.0 == Outcome::Cooked
            {
                eprintln!("Cooked {}", output.display());
                rebuilt += 1;
            }
        } else {
            verify(&full)?;
        }
    }
    if cook {
        files.retain(|path| !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gcook")));
        eprintln!("Geometry: {rebuilt} cooked, {} reused", outputs.len() - rebuilt);
        if mode == Geometry::CookedOnly {
            buffers.retain(|path| !images.contains(path));
            files.retain(|path| !model(path) && !buffers.contains(path));
        }
        files.extend(outputs);
        unique_names(files)?;
    }
    Ok(models)
}

fn verify(path: &Path) -> Result<()> {
    genos_cook::verify_sidecar(path).map_err(|error| {
        format!("{} is invalid ({error})", genos_load::sidecar_path_for(path).display()).into()
    })
}

pub fn verify_staged(root: &Path, models: &[PathBuf], project: Option<&Path>) -> Result<()> {
    for source in models {
        if let Some(project) = project {
            let staged = root.join(genos_load::sidecar_path_for(source));
            genos_cook::verify_runtime_sidecar(&project.join(source), &staged)
                .map_err(|error| format!("{} is invalid ({error})", staged.display()))?;
        } else {
            verify(&root.join(source))?;
        }
    }
    Ok(())
}
