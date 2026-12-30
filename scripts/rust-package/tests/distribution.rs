use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use zip::ZipArchive;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn package(root: &Path, extra: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_genos-package"))
        .current_dir(root)
        .args([
            "--bin",
            "sample",
            "--features",
            "player",
            "--out",
            "dist",
            "--steam",
            "123",
            "456",
        ])
        .args(extra)
        .output()?)
}

fn project() -> Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new().prefix("game project ").tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("assets/source"))?;
    fs::write(root.join("assets/intro"), "Ready")?;
    fs::write(root.join("assets/source/full.wav"), "Source")?;
    fs::write(
        root.join("Cargo.toml"),
        r#"
[package]
name = "sample"
version = "0.1.0"
edition = "2021"
[features]
player = []
[[bin]]
name = "sample"
path = "main.rs"
required-features = ["player"]
"#,
    )?;
    fs::write(
        root.join("main.rs"),
        r#"fn main() -> std::io::Result<()> {
        let exe = std::env::current_exe()?;
        let root = exe.parent().unwrap();
        let resources = if cfg!(target_os="macos") { root.join("../Resources") } else { root.to_owned() };
        print!("{}", std::fs::read_to_string(resources.join("assets/intro"))?);
        Ok(())
    }"#,
    )?;
    assert!(Command::new("cargo")
        .current_dir(root)
        .args(["generate-lockfile", "--offline"])
        .status()?
        .success());
    Ok(dir)
}

#[test]
fn movable_zip_and_steam_content_survive_a_failed_build() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    let output = package(root, &["--exclude", "assets/source"])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let release = fs::read_dir(root.join("dist"))?
        .next()
        .ok_or("no release")??
        .path();
    let vdf = fs::read_to_string(release.join("app_build.vdf"))?;
    assert!(vdf.contains("\"AppID\" \"123\"") && vdf.contains("\"456\""));
    assert!(vdf.contains("\"ContentRoot\" \"content\"") && !vdf.contains("SetLive"));
    let archive = release
        .join(release.file_name().ok_or("missing name")?)
        .with_extension("zip");
    let original = fs::read(&archive)?;
    let mut zip = ZipArchive::new(std::io::Cursor::new(&original))?;
    let names = zip.file_names().map(|name| name.map(std::borrow::Cow::into_owned))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    assert!(!names.iter()
        .any(|name| name.ends_with("full.wav") || name.ends_with("app_build.vdf")));
    let other = tempfile::tempdir()?;
    assert!(names.iter().any(|name| name.ends_with("/LiberationSans-OFL.txt")));
    zip.extract(other.path())?;
    let exe = if cfg!(windows) {
        "sample.exe"
    } else if cfg!(target_os = "macos") {
        "sample.app/Contents/MacOS/sample"
    } else {
        "sample"
    };
    for game in [other.path().join("sample"), release.join("content")] {
        let output = Command::new(game.join(exe))
            .current_dir(other.path())
            .output()?;
        assert!(output.status.success());
        assert_eq!(output.stdout, b"Ready");
    }
    fs::write(root.join("main.rs"), "compile_error!(\"Broken client\");")?;
    let failed = package(root, &[])?;
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("Broken client"));
    assert_eq!(fs::read(archive)?, original);
    Ok(())
}

#[test]
fn reject_incomplete_and_external_content() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    let reject = |path: &str, error: &str| -> Result<()> {
        let out = package(root, &["--include", path])?;
        let stderr = String::from_utf8(out.stderr)?;
        assert!(!out.status.success() && stderr.contains(error), "{stderr}");
        Ok(())
    };
    fs::write(
        root.join("assets/intro"),
        "version https://git-lfs.github.com/spec/v1\n",
    )?;
    reject("assets", "Git LFS pointer")?;
    reject("missing", "missing")?;
    reject("../private", "relative path")?;
    fs::create_dir(root.join("assets/.build.123"))?;
    reject("assets", "build still in progress")?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("assets"), root.join("link"))?;
        reject("link", "symbolic link")?;
        reject("link/intro", "symbolic link")?;
    }
    Ok(())
}

#[test]
fn checked_release_requires_an_included_and_valid_geometry_sidecar() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    fs::write(root.join("assets/truck.glb"), b"{}")?;
    fs::write(root.join("assets/truck.gcook"), b"corrupt")?;
    let excluded = package(root, &["--require-gcook", "--exclude", "assets/truck.gcook"])?;
    assert!(!excluded.status.success());
    assert!(String::from_utf8_lossy(&excluded.stderr).contains("truck.gcook is missing"));
    let invalid = package(root, &["--require-gcook"])?;
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("truck.gcook is invalid"));
    Ok(())
}

#[test]
fn cook_selected_models_and_repair_stale_geometry_before_shipping() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    let assets = root.join("assets");
    for name in ["tri.gltf", "tri.bin", "quad.png"] {
        fs::copy(Path::new("../../crates/load/fixtures").join(name), assets.join(name))?;
    }
    fs::write(assets.join("source/unused.glb"), b"draft")?;
    fs::write(assets.join("unused.gcook"), b"orphan")?;
    fs::write(assets.join("tri.gcook.tmp123"), b"unfinished")?;
    let run = |mode| package(root, &[mode, "--exclude", "assets/source"]);
    let first = run("--cook-only")?;
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let source = assets.join("tri.gltf");
    let output = assets.join("tri.gcook");
    let original = fs::read(&output)?;
    let again = run("--cook-only")?;
    assert!(String::from_utf8_lossy(&again.stderr).contains("0 cooked, 1 reused"));
    assert_eq!(original, fs::read(&output)?);
    assert!(!root.join("target").exists());

    let mut record = genos_cook::load_cooked(&output)?;
    record.settings[0] ^= 1;
    fs::write(&output, genos_cook::encode(&record))?;
    assert!(!run("--require-gcook")?.status.success());
    assert!(run("--cook-only")?.status.success());
    assert_eq!(original, fs::read(&output)?);
    fs::write(&output, b"broken")?;
    assert!(run("--cook-only")?.status.success());
    assert_eq!(original, fs::read(&output)?);

    let buffer = assets.join("tri.bin");
    let mut data = fs::read(&buffer)?;
    data[..4].copy_from_slice(&0.25_f32.to_le_bytes());
    fs::write(&buffer, data)?;
    assert!(genos_cook::verify_sidecar(&source).is_err());
    let scene = genos_load::load_gltf_file(&source)?;
    assert_eq!(genos_load::load_sidecar_gcook(&source, &fs::read(&source)?, &scene), 0);
    assert!(run("--cook-only")?.status.success());
    genos_cook::verify_sidecar(&source)?;
    assert_ne!(original, fs::read(&output)?);
    fs::write(&source, format!("{} ", fs::read_to_string(&source)?))?;
    assert!(genos_cook::verify_sidecar(&source).is_err());
    let shipped = run("--cook-geometry")?;
    assert!(shipped.status.success(), "{}", String::from_utf8_lossy(&shipped.stderr));
    genos_cook::verify_sidecar(&source)?;
    let release = fs::read_dir(root.join("dist"))?.next().ok_or("missing release")??.path();
    let zip = ZipArchive::new(fs::File::open(
        release.join(release.file_name().ok_or("missing name")?).with_extension("zip")
    )?)?;
    let names = zip.file_names().map(|name| name.map(std::borrow::Cow::into_owned))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    assert!(names.iter().any(|name| name.ends_with("/tri.gcook")));
    assert!(!names.iter().any(|name| name.contains("unused") || name.contains(".gcook.tmp")));
    let missing = package(root, &["--cook-only", "--exclude", "assets/source", "--exclude", "assets/tri.bin"])?;
    assert!(!missing.status.success());
    Ok(())
}

#[test]
fn cooked_only_zip_replaces_models_and_their_buffers() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    let assets = root.join("assets");
    for name in ["tri.gltf", "tri.bin", "quad.png", "quad.glb"] {
        fs::copy(Path::new("../../crates/load/fixtures").join(name), assets.join(name))?;
    }
    fs::write(assets.join("other.bin"), b"unrelated")?;
    assert!(!package(root, &["--cooked-only"])?.status.success());
    let warm = package(root, &["--cook-geometry", "--cooked-only", "--cook-only"])?;
    assert!(warm.status.success(), "{}", String::from_utf8_lossy(&warm.stderr));
    assert!(assets.join("quad.gcook").is_file());
    assert!(!root.join("target").exists());
    assert!(fs::read_dir(root.join("dist"))?.next().is_none());
    let out = package(root, &["--cook-geometry", "--cooked-only"])?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let release = fs::read_dir(root.join("dist"))?.next().ok_or("missing release")??.path();
    let mut zip = ZipArchive::new(fs::File::open(
        release.join(release.file_name().ok_or("missing name")?).with_extension("zip")
    )?)?;
    let unpacked = tempfile::tempdir()?;
    zip.extract(unpacked.path())?;
    let names = zip.file_names().map(|name| name.map(std::borrow::Cow::into_owned))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for name in ["tri.gltf", "tri.bin", "quad.glb"] {
        assert!(assets.join(name).is_file());
        assert!(!names.iter().any(|file| file.ends_with(name)), "{name}");
    }
    for name in ["quad.png", "other.bin"] {
        assert!(names.iter().any(|file| file.ends_with(name)), "{name}");
    }
    // The texture may have other consumers. The cooked scene must not need it.
    let image = names.iter().find(|file| file.ends_with("/quad.png")).ok_or("missing image")?;
    fs::remove_file(unpacked.path().join(image))?;
    for source in ["tri.gltf", "quad.glb"] {
        let path = Path::new(source).with_extension("gcook");
        let name = names.iter().find(|file| Path::new(file).ends_with(&path))
            .ok_or("missing cooked model")?.to_owned();
        assert_eq!(zip.by_name(&name)?.compression(), zip::CompressionMethod::Stored);
        let staged = unpacked.path().join(name);
        let model = fs::read(&staged)?;
        let scene = genos_load::runtime_model::Model::open(&model)?.scene()?;
        assert_eq!(scene, genos_load::load_gltf_file(assets.join(source))?);
        let logical = staged.with_file_name(source);
        let mut phases = genos_load::LoadPhases::default();
        assert_eq!(scene, genos_load::load_gltf_file_phased(&logical, &mut phases)?);
        assert_eq!(scene, genos_load::load_gltf_file(&staged)?);
        genos_cook::verify_runtime_sidecar(&assets.join(source), &staged)?;
        fs::write(&staged, &model[..model.len() - 1])?;
        assert!(genos_load::load_gltf_file(&logical).is_err());
    }
    Ok(())
}

#[test]
#[cfg(all(target_arch = "x86_64", any(target_os = "windows", target_os = "linux")))]
fn a_dlaa_package_rejects_an_unrecognized_runtime() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    let (bridge, runtime) = if cfg!(windows) {
        ("genos_dlaa.dll", "nvngx_dlss.dll")
    } else {
        ("libgenos_dlaa.so", "libnvidia-ngx-dlss.so.310.9.16")
    };
    fs::create_dir(root.join("aa"))?;
    for file in [bridge, runtime, "NVIDIA-RTX-SDKs-LICENSE.txt"] {
        fs::write(root.join("aa").join(file), "invalid")?;
    }
    let out = package(root, &["--dlaa-dir", "aa"])?;
    let stderr = String::from_utf8(out.stderr)?;
    assert!(!out.status.success() && stderr.contains("release runtime"), "{stderr}");
    assert_eq!(fs::read_dir(root.join("dist"))?.count(), 0);
    Ok(())
}
