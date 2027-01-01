use genos_tools::{files, root, Result};
use regex::Regex;
use std::{collections::BTreeMap, fs, path::PathBuf};

fn names(paths: Vec<PathBuf>) -> Result<BTreeMap<String, PathBuf>> {
    let pattern = Regex::new(r#""((?:GENOS_|OCC_)[A-Z0-9_]+)""#)?;
    let mut map = BTreeMap::new();
    for path in paths {
        for hit in pattern.captures_iter(&String::from_utf8_lossy(&fs::read(&path)?)) {
            map.entry(hit[1].to_owned()).or_insert_with(|| path.clone());
        }
    }
    Ok(map)
}

fn main() -> Result<()> {
    let test = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--self-test") => true,
        Some("-h" | "--help") => {
            println!("lint-env-mirrors [--self-test]\nCheck Rust environment names against lint/env_mirrors.toml.");
            return Ok(());
        }
        _ => return Err("expected --self-test".into()),
    };
    let registry = fs::read_to_string(root().join("lint/env_mirrors.toml"))?;
    let pattern =
        Regex::new(r#"name = "([^"]+)"\s+kind = "(mirror|todo|override|os|build|test)""#)?;
    let known: BTreeMap<_, _> = pattern
        .captures_iter(&registry)
        .map(|m| (m[1].to_owned(), m[2].to_owned()))
        .collect();
    if known.is_empty() {
        return Err("no [[var]] entries".into());
    }
    let used = names(files(
        root(),
        &["rs"],
        &["target", ".git", "lint", ".claude"],
    )?)?;
    let mut failures = vec![];
    for (name, path) in &used {
        if !known.contains_key(name) {
            failures.push(format!("unregistered {name} in {}", path.display()));
        }
    }
    for (name, kind) in &known {
        if !used.contains_key(name) && !matches!(kind.as_str(), "os" | "build") {
            failures.push(format!(
                "registry {name} ({kind}) is not read by any Rust file"
            ));
        }
    }
    if !failures.is_empty() {
        return Err(failures.join("\n").into());
    }
    if test {
        let bad = concat!("GENOS_", "NOT_A_MIRROR");
        assert!(
            names(vec![root().join("lint/fail/env_switch.rs")])?.contains_key(bad)
                && !known.contains_key(bad)
        );
        assert!(names(files(&root().join("lint/pass"), &["rs"], &[])?)?
            .keys()
            .all(|n| known.contains_key(n)));
        println!("env mirrors: {} names, self-test passed", known.len());
    } else {
        println!(
            "env mirrors: {} names, {} todos",
            known.len(),
            known.values().filter(|v| v.as_str() == "todo").count()
        );
    }
    Ok(())
}
