//! Cook glTF files into `.gcook` records and a package manifest, and check a package.
//!
//! `genos-cook [--out DIR] [--texel METRES] [--voxels-per-side N] FILE.gltf|FILE.glb ...`
//! cooks each file into `DIR/cooked/<asset>.gcook` and `DIR/cooked/<asset>.gmat`
//! (default `target/cook`), stores the source objects under `DIR/objects/`, and
//! writes `DIR/package.manifest`. The manifest line gains ` mat=<sha256>` after
//! `gtex=` when both records exist.
//! An input whose record already matches every input hash and the settings is
//! reported `up to date` and not rebuilt.
//!
//! `--threads N` caps the threads (default every core). Assets, meshes and
//! images are spread over them; the output bytes are the same for any count.
//!
//! `--textures` also cooks every image into `DIR/cooked/<asset>.gtex` (BC7, BC5
//! for normals, full mips), with the same up-to-date rule. Off by default.
//!
//! `--source DIR` cooks one `gsrc` directory. The manifest is the source of
//! record. `.gcook`, `.gtex`, and `.gskin` (when the asset has a rig) are
//! always written. It does not take a glTF file in the same command.
//!
//! `genos-cook --verify DIR` is the load-time check: it hashes every record,
//! texture record, material record, skin record and object the manifest names,
//! decodes each record, and prints the timings. A line without `mat=` does not
//! require a `.gmat`. A skinned source also writes `DIR/cooked/<asset>.gskin`
//! and a `skin=` token.
//!
//! `genos-cook --compare FILE` cooks one file in memory and compares the loaded
//! record with a direct `load_gltf_file`, printing both times. Exit 1 on a difference.

use std::path::{Path, PathBuf};
use std::time::Instant;

use genos_bake::{BakeMode, BakeSettings};
use genos_cook::{
    check_sidecar_lods, cook, cook_asset, cook_sidecar, cook_source, cooked_path, decode, encode,
    load_cooked, load_textures, map_by_cost, package_files, textures_path, AssetCook, Manifest,
    Outcome, PackageFile, Threads,
};

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("genos-cook: {err}");
            std::process::ExitCode::FAILURE
        }
    }
}

enum Mode {
    Cook,
    Sidecar,
    Verify(PathBuf),
    Compare,
}

fn run() -> Result<(), String> {
    let mut settings = BakeSettings {
        mode: BakeMode::OnLoad,
        ..BakeSettings::default()
    };
    let mut out = PathBuf::from("target/cook");
    let mut mode = Mode::Cook;
    let mut check_lods = false;
    let mut incompatible = None;
    let mut files = Vec::new();
    let mut textures = false;
    let mut source = None;
    let mut threads = Threads::all();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg.starts_with("--")
            && !matches!(arg.as_str(), "--sidecar" | "--threads" | "--check-lods")
        {
            incompatible = Some(arg.clone());
        }
        let mut value = |name: &str| {
            args.next()
                .filter(|v| !v.starts_with("--"))
                .ok_or(format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--out" => out = value("--out")?.into(),
            "--texel" => settings.card_texel = parse(&value("--texel")?)?,
            "--voxels-per-side" => settings.voxels_per_side = parse(&value("--voxels-per-side")?)?,
            "--verify" => mode = Mode::Verify(value("--verify")?.into()),
            "--compare" => mode = Mode::Compare,
            "--sidecar" => mode = Mode::Sidecar,
            "--check-lods" => check_lods = true,
            "--textures" => textures = true,
            "--source" => source = Some(PathBuf::from(value("--source")?)),
            "--threads" => {
                threads = Threads(
                    std::num::NonZeroUsize::new(parse(&value("--threads")?)?)
                        .ok_or("--threads needs at least 1")?,
                );
            }
            "-h" | "--help" => {
                println!("genos-cook [--out DIR] [--texel METRES] [--voxels-per-side N] [--textures] [--threads N] FILE ...\n  writes DIR/cooked/<asset>.gcook, DIR/cooked/<asset>.gmat, and mat= on the manifest\nA skinned source also writes DIR/cooked/<asset>.gskin and a skin= manifest token.\ngenos-cook --sidecar [--check-lods] [--threads N] FILE ...\n  writes per-primitive Nanite Cluster DAG sidecar <file>.gcook next to each .glb/.gltf.\n  --check-lods checks new and cached sidecars. Each placed mesh over {} triangles\n  needs fewer root triangles or a cheaper authored level for each node name.\ngenos-cook --source DIR [--out DIR] [--texel METRES] [--voxels-per-side N] [--threads N]\n--source cooks a gsrc directory and always writes .gcook, .gmat, .gtex, and .gskin when the asset has a rig.\ngenos-cook --verify DIR\ngenos-cook --compare FILE ...", genos_load::ClusterLimits::default().max_triangles);
                return Ok(());
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            file => files.push(PathBuf::from(file)),
        }
    }
    if check_lods {
        if !matches!(mode, Mode::Sidecar) {
            return Err("--check-lods requires --sidecar".into());
        }
        if let Some(option) = incompatible {
            return Err(format!("--check-lods cannot be combined with {option}"));
        }
    }
    match mode {
        Mode::Verify(dir) => verify(&dir),
        Mode::Compare => compare(&files, &settings),
        Mode::Sidecar => cook_sidecars(&files, threads, check_lods),
        Mode::Cook => match source {
            Some(dir) if files.is_empty() => cook_one_source(&dir, &out, &settings, threads),
            Some(_) => Err("--source does not take a glTF file".into()),
            None => cook_all(&files, &out, &settings, textures, threads),
        },
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e3
}

fn what(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Cooked => "cooked",
        Outcome::UpToDate => "up to date",
    }
}

fn cook_one_source(
    dir: &Path,
    out: &Path,
    settings: &BakeSettings,
    threads: Threads,
) -> Result<(), String> {
    let total = Instant::now();
    let start = Instant::now();
    let AssetCook {
        record,
        textures,
        materials,
        skin,
    } = cook_source(dir, out, settings, threads).map_err(|err| err.to_string())?;
    let (outcome, path) = record;
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    println!(
        "{}: {} {} ({size} bytes) {:.2} ms",
        dir.display(),
        what(outcome),
        path.display(),
        ms(start),
    );
    let gtex = textures
        .map(|(outcome, path)| report_textures(dir, outcome, &path))
        .transpose()?;
    let (mat_outcome, mat_path) = materials;
    let mat = report_materials(dir, mat_outcome, &mat_path)?;
    let skin_hash = skin
        .map(|(_, path)| std::fs::read(&path).map(|bytes| genos_load::sha256(&bytes)))
        .transpose()
        .map_err(|err| err.to_string())?;
    let cooked = load_cooked(&path).map_err(|err| err.to_string())?;
    let text = package_files(&[PackageFile {
        cooked: &cooked,
        gtex,
        mat: Some(mat),
        skin: skin_hash,
    }])
    .text();
    genos_load::write_atomic(&out.join("package.manifest"), text.as_bytes())
        .map_err(|err| err.to_string())?;
    println!(
        "package: 1 assets, {} threads, {:.2} ms",
        threads.get(),
        ms(total)
    );
    Ok(())
}

fn cook_sidecars(files: &[PathBuf], threads: Threads, check_lods: bool) -> Result<(), String> {
    if files.is_empty() {
        return Err("no input files (try --help)".into());
    }
    let mut files = files.to_vec();
    files.sort();
    files.dedup();
    let total = Instant::now();
    let mut failures = Vec::new();
    for file in &files {
        let start = Instant::now();
        let (outcome, path) = match cook_sidecar(file, threads) {
            Ok(result) => result,
            Err(e) if check_lods => {
                failures.push(format!("{}: {e}", file.display()));
                continue;
            }
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        if check_lods {
            if let Err(error) = check_sidecar_lods(file) {
                failures.push(error);
            }
        }
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        println!(
            "{}: {} {} ({size} bytes) {:.2} ms",
            file.display(),
            what(outcome),
            path.display(),
            ms(start),
        );
    }
    println!(
        "sidecars: {} files, {} threads, {:.2} ms",
        files.len(),
        threads.get(),
        ms(total),
    );
    if !failures.is_empty() {
        return Err(failures.join("\n"));
    }
    Ok(())
}

fn cook_all(
    files: &[PathBuf],
    out: &Path,
    settings: &BakeSettings,
    textures: bool,
    threads: Threads,
) -> Result<(), String> {
    if files.is_empty() {
        return Err("no input files (try --help)".into());
    }
    let mut files = files.to_vec();
    files.sort();
    files.dedup();
    let total = Instant::now();
    let cooked = map_by_cost(
        &files,
        threads,
        |f| std::fs::metadata(f).map_or(0, |m| usize::try_from(m.len()).unwrap_or(usize::MAX)),
        |file| {
            let start = Instant::now();
            cook_asset(file, out, settings, textures, threads)
                .map(|c| (c, ms(start)))
                .map_err(|e| format!("{}: {e}", file.display()))
        },
    );
    let mut records = Vec::new();
    for (file, result) in files.iter().zip(cooked) {
        let (
            AssetCook {
                record,
                textures,
                materials,
                skin,
            },
            cook_ms,
        ) = result?;
        let (outcome, path) = record;
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        println!(
            "{}: {} {} ({size} bytes) {cook_ms:.2} ms",
            file.display(),
            what(outcome),
            path.display(),
        );
        let gtex = textures
            .map(|(outcome, path)| report_textures(file, outcome, &path))
            .transpose()?;
        let (mat_outcome, mat_path) = materials;
        let mat = report_materials(file, mat_outcome, &mat_path)?;
        let skin_hash = skin
            .map(|(_, path)| std::fs::read(&path).map(|bytes| genos_load::sha256(&bytes)))
            .transpose()
            .map_err(|e| e.to_string())?;
        records.push((
            load_cooked(&path).map_err(|e| e.to_string())?,
            gtex,
            mat,
            skin_hash,
        ));
    }
    let entries: Vec<PackageFile<'_>> = records
        .iter()
        .map(|(cooked, gtex, mat, skin)| PackageFile {
            cooked,
            gtex: *gtex,
            mat: Some(*mat),
            skin: *skin,
        })
        .collect();
    let text = package_files(&entries).text();
    genos_load::write_atomic(&out.join("package.manifest"), text.as_bytes())
        .map_err(|e| e.to_string())?;
    println!(
        "package: {} assets, {} threads, {:.2} ms",
        records.len(),
        threads.get(),
        ms(total)
    );
    Ok(())
}

/// Print a texture record's size and checked-load time; return its file hash.
fn report_textures(file: &Path, outcome: Outcome, path: &Path) -> Result<[u8; 32], String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let start = Instant::now();
    let t = genos_cook::decode_textures(&bytes).map_err(|e| e.to_string())?;
    let load_ms = ms(start);
    let texels: u64 = t
        .textures
        .iter()
        .map(|t| u64::from(t.ktx2.width) * u64::from(t.ktx2.height))
        .sum();
    println!(
        "{}: textures {} {} ({} images, {texels} base texels, {} bytes), checked load {load_ms:.2} ms",
        file.display(),
        what(outcome),
        path.display(),
        t.textures.len(),
        bytes.len()
    );
    Ok(genos_load::sha256(&bytes))
}

/// Print a material record's size and return its file hash.
fn report_materials(file: &Path, outcome: Outcome, path: &Path) -> Result<[u8; 32], String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let record = genos_load::decode_materials(&bytes).map_err(|e| e.to_string())?;
    println!(
        "{}: materials {} {} ({} materials, {} shades, {} bytes)",
        file.display(),
        what(outcome),
        path.display(),
        record.materials.len(),
        record.primitive_shade.len(),
        bytes.len()
    );
    Ok(genos_load::sha256(&bytes))
}

fn verify(dir: &Path) -> Result<(), String> {
    let start = Instant::now();
    let text = std::fs::read_to_string(dir.join("package.manifest")).map_err(|e| e.to_string())?;
    let m = Manifest::parse(&text).map_err(|e| e.to_string())?;
    let n = m.verify(dir).map_err(|e| e.to_string())?;
    let checked = ms(start);
    let load = Instant::now();
    let mut triangles = 0;
    let mut images = 0;
    let mut materials = 0;
    for line in &m.lines {
        let id = line.split(' ').next().unwrap_or_default();
        let path = cooked_path(dir, &unhex(id)?);
        let c = load_cooked(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if line.split(' ').any(|part| part.starts_with("gtex=")) {
            let tex = textures_path(dir, &unhex(id)?);
            images += load_textures(&tex)
                .map_err(|e| format!("{}: {e}", tex.display()))?
                .textures
                .len();
        }
        if line.split(' ').any(|part| part.starts_with("mat=")) {
            let mat = genos_load::materials_path(dir, &unhex(id)?);
            materials += genos_load::decode_materials(
                &std::fs::read(&mat).map_err(|e| format!("{}: {e}", mat.display()))?,
            )
            .map_err(|e| format!("{}: {e}", mat.display()))?
            .materials
            .len();
        }
        triangles += c
            .meshes
            .iter()
            .flat_map(|mesh| &mesh.mesh.primitives)
            .map(|p| p.indices.len() / 3)
            .sum::<usize>();
    }
    println!(
        "verify: {n} assets ok, {triangles} triangles, {images} cooked images, {materials} materials, hash check {checked:.2} ms, decode {:.2} ms",
        ms(load)
    );
    Ok(())
}

fn compare(files: &[PathBuf], settings: &BakeSettings) -> Result<(), String> {
    let mut same = true;
    for file in files {
        let start = Instant::now();
        let mut phases = genos_load::LoadPhases::default();
        let direct =
            genos_load::load_gltf_file_phased(file, &mut phases).map_err(|e| e.to_string())?;
        let direct_ms = ms(start);
        let pms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
        let doc = genos_load::import_file(file).map_err(|e| e.to_string())?;
        let bytes = encode(&cook(&doc, settings).map_err(|e| e.to_string())?);
        let start = Instant::now();
        let loaded = decode(&bytes).map_err(|e| e.to_string())?;
        let cooked_ms = ms(start);
        let meshes: Vec<_> = loaded.meshes.iter().map(|m| m.mesh.clone()).collect();
        let ok = meshes == direct.meshes && loaded.instances == direct.instances;
        same &= ok;
        println!(
            "{}: {} direct {direct_ms:.2} ms (import {:.2}, decode {:.2}, meshes {:.2}, mips {:.2}), cooked {cooked_ms:.2} ms, {} bytes",
            file.display(),
            if ok { "same" } else { "DIFFERENT" },
            pms(phases.import),
            pms(phases.decode),
            pms(phases.meshes),
            pms(phases.mips),
            bytes.len()
        );
    }
    if same {
        Ok(())
    } else {
        Err("cooked geometry differs from the direct import".into())
    }
}

fn unhex(s: &str) -> Result<[u8; 32], String> {
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = s
            .get(i * 2..i * 2 + 2)
            .and_then(|d| u8::from_str_radix(d, 16).ok())
            .ok_or("bad asset id in manifest")?;
    }
    Ok(out)
}

fn parse<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad number {s}"))
}
