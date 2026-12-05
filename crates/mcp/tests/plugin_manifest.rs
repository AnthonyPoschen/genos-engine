//! The agent-skills plugin ships with the engine: its manifests carry the
//! engine version, and every skill has the frontmatter installers need.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_default()
}

fn quoted_after<'a>(text: &'a str, key: &str) -> &'a str {
    text.split_once(key)
        .and_then(|(_, rest)| rest.split('"').nth(1))
        .unwrap_or("")
}

#[test]
fn plugin_versions_follow_the_engine() {
    let cargo = read("editor/Cargo.toml");
    let engine = quoted_after(&cargo, "version =");
    assert_ne!(engine, "");
    for manifest in [".claude-plugin/plugin.json", ".cursor-plugin/plugin.json"] {
        let text = read(manifest);
        assert_eq!(quoted_after(&text, "\"version\":"), engine, "{manifest}");
        assert_eq!(
            quoted_after(&text, "\"name\":"),
            "genos-engine",
            "{manifest}"
        );
    }
}

#[test]
fn every_skill_has_name_and_description() {
    let entries: Vec<_> = std::fs::read_dir(root().join("skills"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect();
    let mut skills = 0;
    for entry in entries {
        if !entry.path().is_dir() {
            continue;
        }
        let text = std::fs::read_to_string(entry.path().join("SKILL.md")).unwrap_or_default();
        let folder = entry.file_name().to_string_lossy().into_owned();
        assert!(text.starts_with("---\n"), "{folder}: frontmatter");
        assert!(
            text.contains(&format!("\nname: {folder}\n")),
            "{folder}: name matches its folder"
        );
        assert!(text.contains("\ndescription: "), "{folder}: description");
        skills += 1;
    }
    assert!(skills >= 5, "found {skills} skills");
}
