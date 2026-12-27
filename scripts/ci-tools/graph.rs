use crate::{array, field, Result};
use genos_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub type Names = BTreeSet<String>;
type Readers = BTreeMap<PathBuf, Names>;

#[derive(Default)]
pub struct Graph {
    pub owners: BTreeMap<PathBuf, String>,
    pub reverse: BTreeMap<String, Names>,
    pub foreign: Readers,
    pub refs: Readers,
}

fn normalize(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            clean.pop();
        } else {
            clean.push(part);
        }
    }
    clean
}

impl Graph {
    pub fn packages(meta: &Value) -> Result<Self> {
        let root = Path::new(field(meta, "workspace_root")?);
        let mut graph = Self::default();
        let packages = array(meta, "packages")?;
        for pkg in packages {
            let directory = Path::new(field(pkg, "manifest_path")?)
                .parent()
                .ok_or("invalid manifest path")?;
            graph.owners.insert(
                directory.strip_prefix(root)?.to_owned(),
                field(pkg, "name")?.into(),
            );
        }
        for pkg in packages {
            let name = field(pkg, "name")?;
            let dir = Path::new(field(pkg, "manifest_path")?)
                .parent()
                .ok_or("invalid manifest path")?;
            for dep in array(pkg, "dependencies")? {
                if let Some(path) = dep.get("path").and_then(Value::as_str) {
                    if let Ok(relative) = normalize(Path::new(path)).strip_prefix(root) {
                        if let Some(target) = graph.owners.get(relative) {
                            graph
                                .reverse
                                .entry(target.clone())
                                .or_default()
                                .insert(name.into());
                        }
                    }
                }
            }
            for target in array(pkg, "targets")? {
                let source = normalize(Path::new(field(target, "src_path")?));
                if dir == root || !source.starts_with(dir) {
                    if let Ok(path) = source.strip_prefix(root) {
                        graph
                            .foreign
                            .entry(path.into())
                            .or_default()
                            .insert(name.into());
                    }
                }
            }
        }
        Ok(graph)
    }

    pub fn read(meta: &Value) -> Result<Self> {
        let mut graph = Self::packages(meta)?;
        let root = Path::new(field(meta, "workspace_root")?);
        for (dir, name) in &graph.owners {
            if !dir.as_os_str().is_empty() {
                scan(root, &root.join(dir), name, &mut graph.refs)?;
            }
        }
        Ok(graph)
    }

    pub fn readers(&self, path: &Path) -> Names {
        let mut names = self.foreign.get(path).cloned().unwrap_or_default();
        for parent in path.ancestors() {
            if let Some(readers) = self.refs.get(parent) {
                names.extend(readers.iter().cloned());
            }
        }
        names
    }

    pub fn owner(&self, path: &Path) -> Option<&String> {
        path.ancestors()
            .filter(|p| !p.as_os_str().is_empty())
            .find_map(|p| self.owners.get(p))
    }

    pub fn dependents(&self, mut seeds: Names) -> Names {
        let mut todo: Vec<_> = seeds.iter().cloned().collect();
        while let Some(name) = todo.pop() {
            if let Some(dependents) = self.reverse.get(&name) {
                for dep in dependents {
                    if seeds.insert(dep.clone()) {
                        todo.push(dep.clone());
                    }
                }
            }
        }
        seeds
    }
}

fn scan(root: &Path, dir: &Path, name: &str, refs: &mut Readers) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if entry.file_name() != "target" {
                scan(root, &path, name, refs)?;
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let bytes = fs::read(path)?;
            for line in String::from_utf8_lossy(&bytes).lines().filter(|line| {
                !line.contains("LINT_RULES") && (line.contains('/') || line.contains("include"))
            }) {
                paths(line, dir, root, |candidate| {
                    if let Ok(relative) = candidate.strip_prefix(root) {
                        if candidate.exists() {
                            refs.entry(relative.into()).or_default().insert(name.into());
                        }
                    }
                });
            }
        }
    }
    Ok(())
}

fn paths(line: &str, dir: &Path, root: &Path, mut add: impl FnMut(PathBuf)) {
    for (index, name) in line.match_indices("include") {
        let tail = &line[index + name.len()..];
        let Some(arg) = tail
            .strip_prefix("_str!(")
            .or_else(|| tail.strip_prefix("_bytes!("))
            .or_else(|| tail.strip_prefix("!("))
        else {
            continue;
        };
        if let Some((literal, end)) = arg
            .trim_start()
            .strip_prefix('"')
            .and_then(|t| t.split_once('"'))
        {
            if end.trim_start().starts_with(')') {
                add(normalize(&dir.join(literal)));
            }
        }
    }
    let mut end = 0;
    for (i, _) in line.match_indices('/') {
        if i < end {
            continue;
        }
        let prefix = &line[..i];
        let word = prefix
            .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default();
        let start = i - word.len();
        if !matches!(
            word,
            "crates"
                | "debug"
                | "examples"
                | "editor"
                | "assets"
                | "scripts"
                | "docs"
                | "lint"
                | "tools"
        ) {
            continue;
        }
        end = line[i + 1..]
            .find(|c: char| !c.is_ascii_alphanumeric() && !"_./-".contains(c))
            .map_or(line.len(), |n| i + 1 + n);
        if end > i + 1 {
            add(root.join(line[start..end].trim_end_matches(['.', '/', '-'])));
        }
    }
}
