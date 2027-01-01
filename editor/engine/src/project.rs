mod git;
mod launcher;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use genos_mcp::json::{self, Value};

const CONFIG: &str = ".genos/project.toml";

#[derive(Clone)]
pub struct Project {
    pub root: PathBuf,
    pub scene: PathBuf,
    pub game: Option<PathBuf>,
    directory: (u64, u64),
    worktree: Option<git::Worktree>,
}

impl Project {
    pub fn discover(start: &Path, explicit: bool) -> Result<Self, String> {
        let start = canonical(start)?;
        for root in start.ancestors() {
            if present(&root.join(CONFIG))? {
                let worktree = if let Some(path) = checkout(root)? {
                    let repository = git::repository(path)?;
                    let record = git::registered(&repository)?
                        .into_iter()
                        .find(|w| w.path == path && !w.prunable)
                        .ok_or_else(|| format!("Unregistered worktree at {}", path.display()))?;
                    Some(record)
                } else {
                    None
                };
                return Self::load(root, worktree);
            }
            if explicit || present(&root.join(".git"))? {
                break;
            }
        }
        Err(format!("No {CONFIG} found from {}", start.display()))
    }

    fn open(root: &Path, worktree: Option<git::Worktree>) -> Result<Self, String> {
        if canonical(root)? != root {
            return Err(format!(
                "Use the canonical project path for {}",
                root.display()
            ));
        }
        match (checkout(root)?, &worktree) {
            (None, None) => {}
            (Some(owner), Some(tree))
                if owner == tree.path
                    && !tree.prunable
                    && git::repository(owner)? == tree.repository => {}
            _ => return Err(format!("Missing or stale worktree at {}", root.display())),
        }
        Self::load(root, worktree)
    }

    fn load(root: &Path, worktree: Option<git::Worktree>) -> Result<Self, String> {
        if root.to_str().is_none() {
            return Err("The project path must use UTF-8".into());
        }
        let meta = root
            .metadata()
            .map_err(|e| format!("{}: {e}", root.display()))?;
        let (scene, game) = configuration(root)?;
        Ok(Self {
            root: root.into(),
            scene,
            game,
            directory: (meta.dev(), meta.ino()),
            worktree,
        })
    }

    pub fn select(&self, target: &Path) -> Result<Self, String> {
        if !target.is_absolute() {
            return Err("Select an absolute project path from worktree.list".into());
        }
        let (_, worktree) = self
            .candidates()?
            .into_iter()
            .find(|(root, _)| root.as_os_str() == target.as_os_str())
            .ok_or_else(|| {
                format!(
                    "{} is not a registered project path. Use worktree.list",
                    target.display()
                )
            })?;
        Self::open(target, worktree)
    }

    fn candidates(&self) -> Result<Vec<(PathBuf, Option<git::Worktree>)>, String> {
        let Some(current) = &self.worktree else {
            return Ok(vec![(self.root.clone(), None)]);
        };
        let location = self
            .root
            .strip_prefix(&current.path)
            .map_err(|e| e.to_string())?;
        Ok(git::registered(&current.repository)?
            .into_iter()
            .map(|tree| {
                let mut root = tree.path.clone();
                root.extend(location.iter());
                (root, Some(tree))
            })
            .collect())
    }

    pub fn list(&self) -> Result<Value, String> {
        let rows = self
            .candidates()?
            .into_iter()
            .map(|(root, worktree)| {
                let mut row = identity(&root, worktree.as_ref());
                let error = Self::open(&root, worktree).err();
                if let Value::Object(fields) = &mut row {
                    fields.push(("available".into(), json::bool(error.is_none())));
                    fields.push(("error".into(), error.map_or(Value::Null, json::string)));
                }
                row
            })
            .collect();
        Ok(json::object([("worktrees", json::array(rows))]))
    }

    pub fn identity(&self) -> Value {
        identity(&self.root, self.worktree.as_ref())
    }

    pub fn game_executable(&self) -> Result<PathBuf, String> {
        let relative = self
            .game
            .as_deref()
            .ok_or("set game in .genos/project.toml")?;
        if self.verify()?.game != self.game {
            return Err("game path changed. Restart the project worker".into());
        }
        project_file(&self.root, relative)
    }

    pub fn verify(&self) -> Result<Self, String> {
        let now = self.select(&self.root)?;
        if self.directory != now.directory || self.scene != now.scene {
            return Err("The project changed. Select the worktree again".into());
        }
        if let (Some(previous), Some(current)) = (&self.worktree, &now.worktree) {
            if previous.branch != current.branch
                || (previous.branch.is_none() && previous.commit != current.commit)
            {
                return Err(
                    "The branch or detached HEAD changed. Select the worktree again".into(),
                );
            }
        }
        Ok(now)
    }
}

fn identity(root: &Path, worktree: Option<&git::Worktree>) -> Value {
    let branch = worktree.and_then(|w| w.branch.as_deref());
    let commit = worktree.and_then(|w| w.commit.as_deref());
    json::object([
        ("root", json::string(root.display().to_string())),
        ("branch", branch.map_or(Value::Null, json::string)),
        (
            "detached",
            json::bool(worktree.is_some() && branch.is_none()),
        ),
        ("commit", commit.map_or(Value::Null, json::string)),
    ])
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn present(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn checkout(root: &Path) -> Result<Option<&Path>, String> {
    for dir in root.ancestors() {
        if present(&dir.join(".git"))? {
            return Ok(Some(dir));
        }
    }
    Ok(None)
}

fn project_file(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    let path = canonical(&root.join(relative))?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(format!(
            "{} must be a regular file inside {}",
            relative.display(),
            root.display()
        ));
    }
    Ok(path)
}

fn configuration(root: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    let config = project_file(root, Path::new(CONFIG))?;
    let text = fs::read_to_string(&config).map_err(|e| format!("{}: {e}", config.display()))?;
    let mut scene = None;
    let mut game = None;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let (key, value) = line.split_once('=').ok_or("expected scene or game path")?;
        let key = key.trim();
        let value = value
            .trim()
            .strip_prefix('"')
            .and_then(|s| s.split_once('"'))
            .filter(|(_, tail)| tail.trim().is_empty() || tail.trim().starts_with('#'))
            .map(|(value, _)| value)
            .ok_or_else(|| {
                format!(
                    "{} requires a double-quoted path for {key}",
                    config.display()
                )
            })?;
        let relative = Path::new(value);
        if value.contains('\\')
            || value.is_empty()
            || (key == "scene" && relative.extension().is_none_or(|ext| ext != "scene"))
            || relative
                .components()
                .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return Err(format!(
                "{} requires a relative {key} path inside the project",
                config.display()
            ));
        }
        match key {
            "scene" if scene.is_none() => scene = Some(relative),
            "game" if game.is_none() => game = Some(relative.to_owned()),
            _ => return Err(format!("unknown or duplicate project key {key}")),
        }
    }
    let scene = project_file(
        root,
        scene.ok_or_else(|| format!("No scene in {}", config.display()))?,
    )?;
    Ok((scene, game))
}

#[cfg(test)]
mod tests;
