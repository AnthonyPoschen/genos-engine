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
    assert!(!zip
        .file_names()
        .any(|name| name.ends_with("full.wav") || name.ends_with("app_build.vdf")));
    let other = tempfile::tempdir()?;
    assert!(zip.file_names().any(|name| name.ends_with("/LiberationSans-OFL.txt")));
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
    fs::write(root.join("assets/truck.glb"), b"sample")?;
    fs::write(root.join("assets/truck.gcook"), b"corrupt")?;
    let excluded = package(root, &["--require-gcook", "--exclude", "assets/truck.gcook"])?;
    assert!(!excluded.status.success());
    assert!(String::from_utf8_lossy(&excluded.stderr).contains("truck.gcook is missing"));
    let invalid = package(root, &["--require-gcook"])?;
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("truck.gcook is invalid"));
    Ok(())
}
