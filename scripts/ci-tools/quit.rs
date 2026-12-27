use crate::{
    graph::{Graph, Names},
    metadata, Result,
};
use std::{io, path::Path};

const ROOTS: [&str; 4] = [
    "genos-window",
    "genos-camera",
    "genos-stress",
    "genos-lighting",
];

fn verdict(graph: &Graph, changed: &str) -> String {
    for name in ROOTS {
        if !graph.owners.values().any(|n| n == name) {
            return format!("run: root package missing: {name}");
        }
    }
    if changed.trim().is_empty() {
        return "run: classifier saw no paths".into();
    }
    for path in changed.lines().map(str::trim).filter(|p| !p.is_empty()) {
        if matches!(
            path,
            "Cargo.toml"
                | "Cargo.lock"
                | "clippy.toml"
                | "deny.toml"
                | "Makefile"
                | ".github/workflows/lint.yml"
                | "scripts/ci-apt.sh"
                | "scripts/ci-quit-gap-needed.sh"
                | "scripts/ci-tools.sh"
        ) || path.starts_with("scripts/ci-tools/")
        {
            return format!("run: {path} (graph, toolchain or this job)");
        }
        if let Some(owner) = graph.owner(Path::new(path)) {
            let dependents = graph.dependents(Names::from([owner.clone()]));
            if ROOTS.iter().any(|r| dependents.contains(*r)) {
                return format!("run: {path} (in the quit-gap binaries' dependency closure)");
            }
            continue;
        }
        if path.ends_with(".md")
            || matches!(path, "LICENSE" | ".gitignore" | ".gitattributes")
            || [
                "docs/",
                "assets/",
                "lint/",
                ".cursor/",
                "tools/",
                ".github/workflows/",
                "scripts/",
            ]
            .iter()
            .any(|p| path.starts_with(p))
        {
            continue;
        }
        return format!("run: {path} (unrecognised path)");
    }
    "skip".into()
}

pub fn run() -> Result<()> {
    let graph = Graph::packages(&metadata(Path::new("."), false)?)?;
    println!("{}", verdict(&graph, &io::read_to_string(io::stdin())?));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_window_binaries_reach_lifecycle_dependencies() {
        let graph = Graph::packages(&metadata(Path::new(crate::ROOT), false).unwrap()).unwrap();
        for path in [
            "crates/window/src/lifecycle.rs",
            "crates/render/src/gpu.rs",
            "crates/render/src/anything_else.rs",
            "crates/scene/src/event_loop.rs",
            "crates/mcp/src/lib.rs",
            "crates/input/src/lib.rs",
            "examples/stress/src/main.rs",
            "crates/scene-program/src/lib.rs",
            "crates/ecs/src/world.rs",
            "crates/jobs/src/pool.rs",
        ] {
            assert!(
                verdict(&graph, path).contains("dependency closure"),
                "{path}"
            );
        }
        for path in [
            "Cargo.lock",
            ".github/workflows/lint.yml",
            "scripts/ci-tools/quit.rs",
            "somewhere/new.txt",
            "",
        ] {
            assert!(verdict(&graph, path).starts_with("run:"), "{path}");
        }
        for path in [
            "docs/systems/lighting.md",
            "README.md",
            "debug/particles/src/main.rs",
        ] {
            assert_eq!(verdict(&graph, path), "skip", "{path}");
        }
        assert!(verdict(&Graph::default(), "README.md").contains("missing"));
    }
}
