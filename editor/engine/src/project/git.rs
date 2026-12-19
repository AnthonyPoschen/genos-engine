use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone)]
pub(super) struct Worktree {
    pub repository: PathBuf,
    pub path: PathBuf,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub prunable: bool,
}

pub(super) fn repository(checkout: &Path) -> Result<PathBuf, String> {
    let paths = git(
        checkout,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
        ],
    )?;
    let (top, common) = paths
        .trim_end_matches('\n')
        .split_once('\n')
        .ok_or_else(|| format!("Missing Git repository at {}", checkout.display()))?;
    if Path::new(top) != checkout || common.contains('\n') {
        return Err(format!("Invalid Git worktree at {}", checkout.display()));
    }
    Path::new(common)
        .canonicalize()
        .map_err(|e| format!("{common}: {e}"))
}

pub(super) fn registered(repository: &Path) -> Result<Vec<Worktree>, String> {
    let list = git(repository, &["worktree", "list", "--porcelain", "-z"])?;
    let mut worktrees = Vec::new();
    for entry in list.split("\0\0").filter(|s| !s.is_empty()) {
        let mut fields = entry.split('\0');
        let path = fields
            .next()
            .and_then(|f| f.strip_prefix("worktree "))
            .ok_or("Missing path in Git worktree list")?;
        let mut worktree = Worktree {
            repository: repository.into(),
            path: path.into(),
            branch: None,
            commit: None,
            prunable: false,
        };
        for field in fields {
            if let Some(name) = field.strip_prefix("branch refs/heads/") {
                worktree.branch = Some(name.into());
            } else if let Some(commit) = field.strip_prefix("HEAD ") {
                if !commit.bytes().all(|b| b == b'0') {
                    worktree.commit = Some(commit.into());
                }
            } else if field.starts_with("prunable") {
                worktree.prunable = true;
            }
        }
        if worktree.branch.is_some() || worktree.commit.is_some() || worktree.prunable {
            worktrees.push(worktree);
        }
    }
    Ok(worktrees)
}

fn git(directory: &Path, args: &[&str]) -> Result<String, String> {
    let output =
        Command::new("git")
            .current_dir(directory)
            .env_clear()
            .envs(std::env::vars_os().filter(|(key, _)| {
                matches!(key.to_str(), Some("PATH" | "HOME" | "XDG_CONFIG_HOME"))
            }))
            .args([
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .map_err(|e| format!("Cannot run Git in {}: {e}", directory.display()))?;
    if !output.status.success() {
        return Err(format!(
            "Git in {}: {}",
            directory.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|e| format!("Git paths and branches must use UTF-8: {e}"))
}
