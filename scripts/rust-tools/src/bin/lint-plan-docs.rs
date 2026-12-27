use genos_tools::{root, Result};
use regex::{Captures, Regex};
use std::{
    env, fs,
    path::{Component, Path, PathBuf},
};

fn resolve(plan: &Path, target: &str) -> Option<PathBuf> {
    let mut path = if target.starts_with('/') {
        PathBuf::new()
    } else {
        plan.parent()?.to_owned()
    };
    for segment in Path::new(target.trim_start_matches('/')).components() {
        match segment {
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::Normal(item) => path.push(item),
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => return None,
        }
    }
    Some(path)
}

fn check(base: &Path) -> Result<(usize, Vec<String>)> {
    let mut errors = vec![];
    let mut plans = vec![];
    for item in fs::read_dir(base.join("docs/systems"))? {
        let path = item?.path().join("plan.md");
        if path.is_file() {
            plans.push(path);
        }
    }
    if plans.is_empty() {
        return Err("no docs/systems/*/plan.md files".into());
    }
    plans.sort();
    let link = Regex::new(r"\[[^\]]*\]\(([^)]+)\)")?;
    let escape = Regex::new(r"%([0-9a-fA-F]{2})")?;
    for file in &plans {
        let plan = file.strip_prefix(base)?;
        let text = fs::read_to_string(file)?;
        let name = plan.display();
        if !text.lines().any(|l| l.trim_end() == "## References") {
            errors.push(format!("{name}: missing a ## References section"));
        }
        for captures in link.captures_iter(&text) {
            let raw = captures[1].trim();
            let target = raw.strip_prefix('<').map_or_else(
                || raw.split_whitespace().next().unwrap_or(""),
                |s| s.split('>').next().unwrap_or(""),
            );
            let decoded = escape.replace_all(target, |m: &Captures| {
                char::from(u8::from_str_radix(&m[1], 16).unwrap_or_default()).to_string()
            });
            let target = decoded.split(['#', '?']).next().unwrap_or("").trim();
            if target.is_empty()
                || ["http://", "https://", "mailto:", "//"]
                    .iter()
                    .any(|p| target.starts_with(p))
            {
                continue;
            }
            match resolve(plan, target) {
                None => errors.push(format!("{name}: link leaves the repository: {target}")),
                Some(path)
                    if path != Path::new("docs/systems/core-networking/plan.md")
                        && !base.join(&path).exists() =>
                {
                    errors.push(format!("{name}: missing file {}", path.display()));
                }
                _ => {}
            }
        }
    }
    Ok((plans.len(), errors))
}

fn main() -> Result<()> {
    let mut base = root().to_owned();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => base = PathBuf::from(args.next().ok_or("missing root")?),
            "--self-test" => {
                let dir = tempfile::tempdir()?;
                let doc = dir.path().join("docs/systems/good/plan.md");
                fs::create_dir_all(doc.parent().ok_or("no parent")?)?;
                fs::write(&doc, "[bad](missing.md)\n[out](../../../../etc/passwd)")?;
                let (_, errors) = check(dir.path())?;
                assert_eq!(errors.len(), 3);
                fs::write(doc,"## References\n[ok](plan.md#goal) [future](../core-networking/plan.md) [remote](https://example.com)")?;
                assert_eq!(check(dir.path())?.1, Vec::<String>::new());
                println!("lint-plan-docs self-test passed");
                return Ok(());
            }
            "-h" | "--help" => {
                println!("lint-plan-docs [--root DIR] [--self-test]\nCheck references and local links in system plans.");
                return Ok(());
            }
            _ => return Err(arg.into()),
        }
    }
    let (count, errors) = check(&base)?;
    if !errors.is_empty() {
        return Err(errors.join("\n").into());
    }
    println!("lint-plan-docs: {count} plan(s) ok");
    Ok(())
}
