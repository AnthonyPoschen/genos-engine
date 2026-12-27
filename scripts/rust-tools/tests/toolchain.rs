//! Keep the engine, asset generators and CI runnable on a Rust build host.
use regex::Regex;
use std::{fs, path::Path, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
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
fn repository_tools_use_native_entry_points() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = Command::new("git")
        .current_dir(&root)
        .args(["ls-files", "-z"])
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let re = interpreter()?;
    let mut found = vec![];
    let files = String::from_utf8(result.stdout)?;
    for file in files.split_terminator('\0') {
        let path = Path::new(file);
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        if matches!(ext, "py" | "pyw" | "pyc" | "pyo" | "pyz" | "pyi" | "ipynb")
            || matches!(
                path.file_name().and_then(|v| v.to_str()),
                Some("pyproject.toml" | "Pipfile" | "poetry.lock" | "requirements.txt")
            )
        {
            found.push(file);
        } else if matches!(ext, "sh" | "bash" | "zsh" | "yml" | "yaml")
            || file == "Makefile"
            || file.starts_with("scripts/") && ext.is_empty()
        {
            let source = fs::read_to_string(root.join(path))?;
            if re.is_match(&source) {
                found.push(file);
            }
        }
    }
    assert!(
        found.is_empty(),
        "unexpected interpreter dependencies: {found:?}"
    );
    Ok(())
}
