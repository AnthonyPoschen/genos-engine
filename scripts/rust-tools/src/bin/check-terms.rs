use genos_tools::{root, Result};
use regex::Regex;
use std::{env, fs, path::Path, process::Command};
const GLOSSARY: &str = "docs/lighting/GLOSSARY.md";
fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git").args(args).current_dir(dir).output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
    }
    Ok(String::from_utf8(out.stdout)?.trim_end().into())
}
fn violations(diff: &str, src: &str) -> Result<Vec<String>> {
    let mut lines = src.lines();
    lines
        .find(|l| l.starts_with("### Retired terms"))
        .ok_or("missing retired terms section")?;
    let mut list = vec![];
    for t in lines
        .take_while(|l| !l.starts_with('#') && !l.starts_with("---"))
        .filter_map(|l| l.strip_prefix("- `")?.split_once('`').map(|x| x.0))
    {
        list.push((
            t,
            Regex::new(&format!(
                r"(?i)(?:^|[^a-z0-9_]){}(?:$|[^a-z0-9_])",
                regex::escape(t)
            ))?,
        ));
    }
    let shim = Regex::new(r"(?i)deprecated|alias|retired|removed|\bgone\b")?;
    let mut file = "";
    let mut bad = vec![];
    for line in diff.lines() {
        if line.starts_with("+++ ") {
            file = line.strip_prefix("+++ b/").unwrap_or_default();
            continue;
        }
        let Some(line) = line.strip_prefix('+') else {
            continue;
        };
        if file.is_empty()
            || [GLOSSARY, "docs/lighting/RENAMES.md", "docs/plans/"]
                .iter()
                .any(|p| file.starts_with(p))
            || shim.is_match(line)
        {
            continue;
        }
        for (name, pat) in &list {
            if pat.is_match(line) {
                bad.push(format!(
                    "{file}: adds retired term `{name}`: {}",
                    line.trim()
                ));
            }
        }
    }
    Ok(bad)
}
fn check(
    dir: &Path,
    base: Option<&str>,
    ci: bool,
    branch: Option<&str>,
    sha: Option<&str>,
) -> Result<Vec<String>> {
    let list = fs::read_to_string(dir.join(GLOSSARY))?;
    let bases = if base.is_some() || !ci {
        vec![git(
            dir,
            &["merge-base", base.unwrap_or("origin/master"), "HEAD"],
        )?]
    } else if let Some(name) = branch {
        let fetch = |r: &str| git(dir, &["fetch", "--no-tags", "--depth=1", "origin", r]);
        fetch(name).or_else(|_| fetch("master"))?;
        vec![git(dir, &["rev-parse", "FETCH_HEAD"])?]
    } else {
        git(
            dir,
            &[
                "fetch",
                "--no-tags",
                "--depth=2",
                "origin",
                sha.ok_or("missing GITHUB_SHA")?,
            ],
        )?;
        git(dir, &["rev-list", "--parents", "-n1", "HEAD"])?
            .split_whitespace()
            .skip(1)
            .map(String::from)
            .collect()
    };
    let mut bad: Option<Vec<String>> = None;
    for b in &bases {
        let mut args = vec![
            "diff",
            "-U0",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            b,
        ];
        if ci {
            args.push("HEAD");
        }
        let hits = violations(&git(dir, &args)?, &list)?;
        if let Some(prev) = &mut bad {
            prev.retain(|h| hits.contains(h));
        } else {
            bad = Some(hits);
        }
    }
    Ok(bad.unwrap_or_default())
}
fn self_test() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let d = temp.path();
    let g = |a: &[&str]| git(d, a);
    g(&["init", "-q", "-b", "master"])?;
    g(&["config", "user.name", "tester"])?;
    g(&["config", "user.email", "tester@example.org"])?;
    g(&["config", "commit.gpgsign", "false"])?;
    fs::create_dir_all(d.join("docs/lighting"))?;
    fs::write(d.join(GLOSSARY), "### Retired terms\n- `old_name`\n")?;
    fs::write(d.join("a"), "old_name present\n")?;
    let commit = || -> Result<()> {
        g(&["add", "."])?;
        g(&["commit", "-qm", "test"])?;
        Ok(())
    };
    commit()?;
    let local = || check(d, Some("master"), false, None, None);
    fs::write(
        d.join("a"),
        "old_name present\nold_name alias\nold_name_extra\n",
    )?;
    assert_eq!(local()?.len(), 0);
    fs::write(d.join("a"), "old_name present\nOLD_NAME again\n")?;
    assert_eq!(local()?.len(), 1);
    g(&["restore", "a"])?;
    g(&["checkout", "-qb", "topic"])?;
    fs::write(d.join("b"), "topic\n")?;
    commit()?;
    g(&["checkout", "-q", "master"])?;
    fs::write(d.join("c"), "old_name from master\n")?;
    commit()?;
    g(&["checkout", "-q", "topic"])?;
    g(&["merge", "--no-edit", "master"])?;
    g(&["remote", "add", "origin", d.to_str().ok_or("temp path")?])?;
    let push = || check(d, None, true, None, Some(&g(&["rev-parse", "HEAD"])?));
    assert_eq!(push()?.len(), 0);
    fs::write(d.join("b"), "topic\nold_name in merge\n")?;
    g(&["commit", "-a", "--amend", "--no-edit"])?;
    assert_eq!(push()?.len(), 1);
    println!("check-terms self-test passed");
    Ok(())
}
fn main() -> Result<()> {
    let get = |key: &str| {
        env::vars_os()
            .find(|(k, v)| k == key && !v.is_empty())
            .map(|(_, v)| v.to_string_lossy().into_owned())
    };
    let mut base = get("CHECK_TERMS_BASE");
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("--self-test") => return self_test(),
        Some("--help" | "-h") => {
            println!("check-terms [--base REF | --self-test]\nCheck additions against the glossary. Defaults to CHECK_TERMS_BASE or CI history, locally origin/master.");
            return Ok(());
        }
        Some("--base") => base = Some(args.next().ok_or("missing reference")?),
        None => (),
        _ => return Err("unknown argument".into()),
    }
    if args.next().is_some() {
        return Err("extra arguments".into());
    }
    let bad = check(
        root(),
        base.as_deref(),
        get("GITHUB_ACTIONS").is_some(),
        get("GITHUB_BASE_REF").as_deref(),
        get("GITHUB_SHA").as_deref(),
    )?;
    if !bad.is_empty() {
        return Err(bad.join("\n").into());
    }
    Ok(())
}
