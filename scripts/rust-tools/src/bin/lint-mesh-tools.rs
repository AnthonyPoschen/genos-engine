//! Fail when skills/mesh-editing/TOOLS.md and the mesh command registry disagree.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if let Err(errors) = check(&root) {
        for error in errors {
            eprintln!("{error}");
        }
        std::process::exit(1);
    }
}

fn check(root: &Path) -> Result<(), Vec<String>> {
    let registry = registry_names(root)?;
    let tools = tools_names(root)?;
    let mut errors = Vec::new();
    for name in registry.difference(&tools) {
        errors.push(format!("TOOLS.md is missing registry command `{name}`"));
    }
    for name in tools.difference(&registry) {
        errors.push(format!("TOOLS.md lists `{name}`, which is not in the registry"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn registry_names(root: &Path) -> Result<BTreeSet<String>, Vec<String>> {
    let dir = root.join("crates/meshkernel/src/document");
    let mut names = BTreeSet::new();
    let files = [
        dir.join("groups.rs"),
        dir.join("parts.rs"),
        dir.join("retopo.rs"),
        dir.join("bake.rs"),
        dir.join("rig.rs"),
        dir.join("fit.rs"),
        dir.join("sculpt.rs"),
        dir.join("select_registry.rs"),
        dir.join("links_registry.rs"),
        root.join("crates/meshkernel/src/document.rs"),
    ];
    for path in files {
        let text = fs::read_to_string(&path).map_err(|e| vec![format!("{}: {e}", path.display())])?;
        let mut in_command = false;
        for line in text.lines() {
            if line.contains("Command {") {
                in_command = true;
            }
            if in_command {
                if let Some(rest) = line.split("name: \"").nth(1) {
                    if let Some(name) = rest.split('"').next() {
                        names.insert(name.to_owned());
                        in_command = false;
                    }
                }
            }
        }
    }
    if names.is_empty() {
        return Err(vec!["no registry commands found".into()]);
    }
    Ok(names)
}

fn tools_names(root: &Path) -> Result<BTreeSet<String>, Vec<String>> {
    let path = root.join("skills/mesh-editing/TOOLS.md");
    let text = fs::read_to_string(&path).map_err(|e| vec![format!("{}: {e}", path.display())])?;
    let Some(section) = text.split("## Registry").nth(1) else {
        return Err(vec!["TOOLS.md has no ## Registry section".into()]);
    };
    let mut names = BTreeSet::new();
    for line in section.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("| `") {
            if let Some(name) = rest.split('`').next() {
                names.insert(name.to_owned());
            }
        }
    }
    if names.is_empty() {
        return Err(vec!["TOOLS.md ## Registry has no command rows".into()]);
    }
    Ok(names)
}
