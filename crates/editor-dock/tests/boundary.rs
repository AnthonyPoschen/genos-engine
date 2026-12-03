//! ADR 0047: a crate under `crates/` that a game links does not name an editor crate.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::process::Command;

use genos_json::Value;

/// Runtime crates whose normal dependencies name an editor crate.
fn runtime_editor_edges(metadata: &Value) -> Vec<String> {
    let Some(packages) = metadata.get("packages").and_then(Value::as_array) else {
        return vec!["cargo metadata has no packages".to_string()];
    };
    let mut edges = Vec::new();
    for package in packages {
        let name = package.get("name").and_then(Value::as_str).unwrap_or("");
        let manifest = package
            .get("manifest_path")
            .and_then(Value::as_str)
            .unwrap_or("");
        if name.starts_with("genos-editor") || !is_runtime_manifest(manifest) {
            continue;
        }
        let Some(deps) = package.get("dependencies").and_then(Value::as_array) else {
            continue;
        };
        for dep in deps {
            if !is_normal_dep(dep) {
                continue;
            }
            let dep_name = dep.get("name").and_then(Value::as_str).unwrap_or("");
            if dep_name.starts_with("genos-editor") {
                edges.push(format!("{name} depends on {dep_name}"));
            }
        }
    }
    edges
}

fn is_runtime_manifest(path: &str) -> bool {
    path.contains("/crates/") || path.contains("\\crates\\")
}

fn is_normal_dep(dep: &Value) -> bool {
    match dep.get("kind") {
        None | Some(Value::Null) => true,
        Some(Value::String(kind)) => kind == "normal",
        Some(_) => false,
    }
}

#[test]
fn the_checker_rejects_a_runtime_crate_that_names_the_editor() {
    let banned = genos_json::parse(
        r#"{"packages":[
            {"name":"genos-scene","manifest_path":"/repo/crates/scene/Cargo.toml",
             "dependencies":[{"name":"genos-editor-dock","kind":null}]},
            {"name":"genos-scene","manifest_path":"/repo/crates/scene/Cargo.toml",
             "dependencies":[{"name":"genos-editor-dock","kind":"dev"}]},
            {"name":"genos-editor-kit","manifest_path":"/repo/crates/editor-kit/Cargo.toml",
             "dependencies":[{"name":"genos-editor-dock","kind":null}]},
            {"name":"genos-editor-debug","manifest_path":"/repo/debug/editor/Cargo.toml",
             "dependencies":[{"name":"genos-editor-dock","kind":null}]}
        ]}"#,
    )
    .expect("fixture");
    let edges = runtime_editor_edges(&banned);
    assert_eq!(
        edges,
        vec!["genos-scene depends on genos-editor-dock".to_string()]
    );
}

#[test]
fn a_runtime_crate_does_not_depend_on_an_editor_crate() {
    let output = Command::new(env!("CARGO"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .env(
            "CARGO_TARGET_DIR",
            std::env::temp_dir().join("genos-editor-metadata"),
        )
        .output()
        .expect("cargo metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).expect("metadata utf-8");
    let metadata = genos_json::parse(&text).expect("metadata json");
    let edges = runtime_editor_edges(&metadata);
    assert!(edges.is_empty(), "{edges:?}");
}
