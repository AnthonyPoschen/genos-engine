//! Keep the engine, asset generators and CI runnable on a Rust build host.
use genos_tools::{root, Result};
use regex::Regex;
use std::{fs, path::Path, process::Command};
fn interpreter() -> Result<Regex> {
    Ok(Regex::new(
        r#"(?im)(?:^|[;&|\x60(]|#!)\s*(?:-?\s*(?:run:\s*|exec\s+|(?:/usr/bin/)?env\s+|sudo\s+))*["']?(?:[./\w-]+/)?(?:pythonw?|pypy|pip)(?:\d+(?:\.\d+)*)?(?:[\s"']|$)"#,
    )?)
}
#[test]
fn recognizes_launchers() -> Result<()> {
    let re = interpreter()?;
    for script in [
        "#!/usr/bin/env python3",
        "python3 -I tool.py",
        "  run: python -m unittest",
        "x=$(python3.12 -c foo)",
        "exec /usr/bin/python3 script",
        "pip install package",
    ] {
        assert!(re.is_match(script), "{script}");
    }
    assert!(!re.is_match("cargo test -p genos-tools"));
    Ok(())
}
#[test]
fn offline_mesh_tools_stay_out_of_required_workflows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let allowed = [
        ("tools/mesh/build-face.py", "import sys"),
        ("tools/mesh/test-face.sh", "python3 build-face.py"),
        ("scripts/build.sh", "cargo build"),
    ];
    let rejected = [
        ("tools/mesh-export/build.py", ""),
        ("tools/mesh/requirements.txt", ""),
        ("tools/mesh/cache.pyc", ""),
        ("tools/mesh/Makefile", "\tpython3 build-face.py"),
        ("tools/assets/build.sh", "python3 tools/mesh/build-face.py"),
        ("Makefile", "\t@./tools/mesh/test-face.sh"),
        (
            ".github/workflows/check.yml",
            "run: bash tools/mesh/test-face.sh",
        ),
        ("scripts/build", "./tools/mesh/build-face.py"),
        ("crates/assets/build.rs", "Command::new(\"python3\")"),
        (
            "crates/engine/src/lib.rs",
            "Command::new(\"bash\").arg(\"tools/mesh/test-face.sh\")",
        ),
    ];
    for (name, source) in allowed.into_iter().chain(rejected) {
        let path = dir.path().join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, source)?;
    }
    let names = allowed.into_iter().chain(rejected).map(|(name, _)| name);
    assert_eq!(
        dependencies(dir.path(), names)?,
        rejected.map(|(name, _)| name)
    );
    Ok(())
}

fn dependencies<'a>(base: &Path, files: impl IntoIterator<Item = &'a str>) -> Result<Vec<&'a str>> {
    let re = interpreter()?;
    let rust_launcher = Regex::new(
        r#"Command::new\(\s*"(?:[./\w-]+/)?(?:pythonw?|pypy|pip)[\d.]*"|(?:Command::new|\.arg)\(\s*"(?:[^"\n]*?/)?tools/mesh/[^"\n]*""#,
    )?;
    let mut found = vec![];
    for file in files {
        let path = Path::new(file);
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        let name = path.file_name().and_then(|v| v.to_str());
        let shell = matches!(ext, "sh" | "bash" | "zsh");
        if path.starts_with("tools/mesh") && (ext == "py" || shell) {
            continue;
        }
        if matches!(ext, "py" | "pyw" | "pyc" | "pyo" | "pyz" | "pyi" | "ipynb")
            || matches!(
                name,
                Some("pyproject.toml" | "Pipfile" | "poetry.lock" | "requirements.txt")
            )
        {
            found.push(file);
        } else if shell
            || matches!(ext, "yml" | "yaml" | "mk")
            || name == Some("Makefile")
            || file.starts_with("scripts/") && ext.is_empty()
        {
            let source = fs::read_to_string(base.join(path))?;
            if re.is_match(&source)
                || source
                    .lines()
                    .any(|line| !line.trim_start().starts_with('#') && line.contains("tools/mesh/"))
            {
                found.push(file);
            }
        } else if ext == "rs" && rust_launcher.is_match(&fs::read_to_string(base.join(path))?) {
            found.push(file);
        }
    }
    Ok(found)
}

#[test]
fn repository_tools_use_native_entry_points() -> Result<()> {
    let result = Command::new("git")
        .current_dir(root())
        .args(["ls-files", "-z"])
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let files = String::from_utf8(result.stdout)?;
    let found = dependencies(root(), files.split_terminator('\0'))?;
    assert!(
        found.is_empty(),
        "Keep engine, build, asset and CI steps native. Remove Python or offline mesh tool dependencies from {found:?}"
    );
    Ok(())
}
