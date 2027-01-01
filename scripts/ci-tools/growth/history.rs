use super::{additions, Options, Raise, Result, Unavailable};
use std::{collections::BTreeMap, process::Command};

fn baseline(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    path.starts_with("lint/")
        && !path.contains('\\')
        && !path.split('/').any(|s| matches!(s, "" | "." | ".."))
        && (name == "max-file-size.txt" || name.ends_with(".txt") && name.contains("baseline"))
}

fn git(opts: &Options, args: &[&str]) -> Result<String> {
    crate::output(Command::new("git").current_dir(&opts.cwd).args(args))
        .map_err(|e| Unavailable(e.to_string()))
}

fn sha(text: &str) -> Result<&str> {
    if matches!(text.len(), 40 | 64) && text.bytes().all(|c| c.is_ascii_hexdigit()) {
        Ok(text)
    } else {
        Err(Unavailable("invalid commit sha".into()))
    }
}

fn snapshot(opts: &Options, commit: &str) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for path in git(
        opts,
        &["ls-tree", "-rz", "--name-only", commit, "--", "lint"],
    )?
    .split_terminator('\0')
    .filter(|p| baseline(p))
    {
        let text = git(opts, &["cat-file", "blob", &format!("{commit}:{path}")])?;
        if text.contains('\0') {
            return Err(super::Rejected(format!("{path} is not text. Fail closed.")));
        }
        files.insert(path.to_owned(), text);
    }
    Ok(files)
}

pub(super) fn collect(opts: &Options) -> Result<(String, Vec<Raise>)> {
    let merge =
        git(opts, &["merge-base", sha(&opts.base)?, sha(&opts.head)?]).map_err(|e| match e {
            Unavailable(s) => Unavailable(format!("no merge base ({s})")),
            other => other,
        })?;
    let merge = sha(merge.trim())?;
    let mut before = snapshot(opts, merge)?;
    let after = snapshot(opts, &opts.head)?;
    let diff = git(
        opts,
        &[
            "diff",
            "-M20%",
            "--diff-filter=R",
            "--name-status",
            "-z",
            merge,
            &opts.head,
        ],
    )?;
    let mut fields = diff.split_terminator('\0');
    while fields.next().is_some() {
        let old = fields
            .next()
            .ok_or_else(|| Unavailable("missing rename source".into()))?;
        let new = fields
            .next()
            .ok_or_else(|| Unavailable("missing rename destination".into()))?;
        if baseline(new) {
            if let Some(text) = before.remove(old) {
                before.insert(new.into(), text);
            }
        }
    }
    let mut raised = Vec::new();
    for (path, text) in after {
        raised.extend(additions(
            &path,
            &before.remove(&path).unwrap_or_default(),
            &text,
        )?);
    }
    for (path, text) in before {
        additions(&path, &text, "")?;
    }
    Ok((merge.into(), raised))
}

pub(super) fn mixed(opts: &Options, merge: &str) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for commit in git(
        opts,
        &["rev-list", "--reverse", &format!("{merge}..{}", opts.head)],
    )?
    .lines()
    {
        let parent = git(
            opts,
            &["rev-parse", "--verify", &format!("{}^", sha(commit)?)],
        )?;
        let parent = sha(parent.trim())?;
        let files = git(
            opts,
            &[
                "diff-tree",
                "-r",
                "-z",
                "--name-only",
                "--no-renames",
                "--no-commit-id",
                parent,
                commit,
            ],
        )?;
        let (baselines, others): (Vec<_>, Vec<_>) = files
            .split_terminator('\0')
            .partition(|path| baseline(path));
        if baselines.is_empty() {
            continue;
        }
        let before = snapshot(opts, parent)?;
        let after = snapshot(opts, commit)?;
        for path in baselines {
            let old = before.get(path).map_or("", String::as_str);
            let new = after.get(path).map_or("", String::as_str);
            if !additions(path, old, new)?.is_empty() && !others.is_empty() {
                let mut shown = others[..others.len().min(4)].join(", ");
                if others.len() > 4 {
                    shown.push_str(&format!(", +{} more", others.len() - 4));
                }
                problems.push(format!("{} raises a ceiling and also changes {shown}. A raise belongs in a commit that touches only baseline files.",&commit[..12]));
                break;
            }
        }
    }
    Ok(problems)
}
