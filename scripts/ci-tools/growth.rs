mod api;
mod history;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const LABEL: &str = "baseline-growth-approved";
const HELP: &str = "baseline-growth --base-sha SHA --head-sha SHA [options]
Check the baseline growth proposal against the merge base of the two commits.
  --cwd DIR       repository to inspect (default current directory)
  --label NAME    required label, overrides GENOS_BASELINE_GROWTH_LABEL
                  (default baseline-growth-approved)
  --labels LIST   comma-separated labels, bypasses the pulls API
  --repo OWNER/NAME  repository (default GITHUB_REPOSITORY)
  --pull N        pull request number
  --api-base URL  HTTPS API origin (default GITHUB_API_URL or https://api.github.com)
  --self-test     run the regression suite without contacting GitHub";

#[derive(Debug)]
enum Failure {
    Rejected(String),
    Unavailable(String),
}
type Result<T> = std::result::Result<T, Failure>;
use Failure::{Rejected, Unavailable};

#[derive(Default)]
struct Options {
    cwd: PathBuf,
    base: String,
    head: String,
    repo: String,
    pull: Option<u64>,
    api: String,
    required: String,
    labels: Option<String>,
}

fn arguments(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let mut options = Options {
        cwd: ".".into(),
        repo: env::var("GITHUB_REPOSITORY").unwrap_or_default(),
        api: env::var("GITHUB_API_URL").unwrap_or_else(|_| "https://api.github.com".into()),
        required: env::var("GENOS_BASELINE_GROWTH_LABEL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| LABEL.into()),
        ..Options::default()
    };
    while let Some(key) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| Unavailable(format!("missing value for {key}")))?;
        match key.as_str() {
            "--cwd" => options.cwd = value.into(),
            "--base-sha" => options.base = value,
            "--head-sha" => options.head = value,
            "--repo" => options.repo = value,
            "--pull" => {
                options.pull = Some(
                    value
                        .parse()
                        .map_err(|_| Unavailable("invalid pull number".into()))?,
                )
            }
            "--api-base" => options.api = value,
            "--label" => options.required = value,
            "--labels" => options.labels = Some(value),
            _ => return Err(Unavailable(format!("unexpected option {key}"))),
        }
    }
    options.required = options.required.trim().into();
    if options.required.is_empty() {
        return Err(Unavailable("--label is empty".into()));
    }
    Ok(options)
}

struct Raise {
    file: String,
    path: String,
    old: usize,
    new: usize,
    owned: bool,
}

fn owner(line: &str) -> bool {
    let Some(body) = line
        .strip_prefix('#')
        .and_then(|s| s.trim_start().strip_prefix("owner:"))
    else {
        return false;
    };
    body.match_indices('—').any(|(i, dash)| {
        let who = &body[..i];
        who.ends_with(char::is_whitespace)
            && !who.trim().is_empty()
            && !body[i + dash.len()..].trim().is_empty()
    })
}

fn additions(file: &str, before: &str, after: &str) -> Result<Vec<Raise>> {
    let parse_error = |e: String| Rejected(format!("{file}: {e}. Fail closed."));
    let base = crate::baseline::parse(before).map_err(parse_error)?;
    let head = crate::baseline::parse(after).map_err(parse_error)?;
    let mut owned = BTreeMap::new();
    let mut previous = "";
    for line in after.lines().map(str::trim) {
        if !line.starts_with('#') {
            if let Some((path, _)) = line.rsplit_once(' ') {
                owned.insert(path, owner(previous));
            }
        }
        previous = line;
    }
    let mut raised = Vec::new();
    for (path, new) in head {
        let old = base.get(path).copied().unwrap_or(0);
        if new > old {
            raised.push(Raise {
                file: file.into(),
                path: path.into(),
                old,
                new,
                owned: owned.get(path) == Some(&true),
            });
        }
    }
    Ok(raised)
}

fn evaluate(opts: Options) -> Result<String> {
    let (merge, added) = history::collect(&opts)?;
    if added.is_empty() {
        return Ok(format!("no added entries relative to {merge}."));
    }
    let mut problems = history::mixed(&opts, &merge)?;
    let labels = if let Some(labels) = &opts.labels {
        labels.split(',').map(|s| s.trim().to_owned()).collect()
    } else {
        api::labels(&opts)?
    };
    for item in &added {
        if !item.owned {
            problems.push(format!(
                "{}: {} rose from {} to {} without `# owner: <who> — <why>` on the previous line",
                item.file, item.path, item.old, item.new
            ));
        }
    }
    if !labels.contains(&opts.required) {
        let names = added
            .iter()
            .map(|a| a.path.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        problems.push(format!("missing label `{}` for {names}.", opts.required));
    }
    if !problems.is_empty() {
        return Err(Rejected(problems.join("\n")));
    }
    Ok(format!(
        "{} added entries, label `{}` present, owner lines present. proposal contract satisfied.",
        added.len(),
        opts.required
    ))
}

pub fn run(args: impl Iterator<Item = String>) -> ExitCode {
    let mut args = args.peekable();
    if matches!(args.peek().map(String::as_str), Some("-h" | "--help")) {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match arguments(args).and_then(evaluate) {
        Ok(message) => {
            println!("baseline-growth: {message}");
            ExitCode::SUCCESS
        }
        Err(Rejected(message)) => {
            eprintln!("baseline-growth: {message}");
            ExitCode::FAILURE
        }
        Err(Unavailable(message)) => {
            eprintln!("baseline-growth: {message}. Fail closed.");
            ExitCode::from(2)
        }
    }
}
