use crate::{array, field, output, Result};
use genos_json::Value;
use std::process::Command;

enum Decision {
    Skip(String),
    Rerun(String),
}
use Decision::{Rerun, Skip};
fn decide(jobs: &[Value], attempt: u32, max_attempts: u32) -> Result<Decision> {
    if attempt >= max_attempts {
        return Ok(Skip(format!(
            "attempt {attempt} reached --max-attempts {max_attempts}"
        )));
    }
    let mut stranded = Vec::new();
    let mut failed = Vec::new();
    for job in jobs {
        match job.get("conclusion").and_then(Value::as_str) {
            Some("cancelled")
                if matches!(job.get("runner_name"), None | Some(Value::Null))
                    || job.get("runner_name").and_then(Value::as_str) == Some("") =>
            {
                if job
                    .get("steps")
                    .is_none_or(|s| s.is_null() || s.as_array().is_some_and(<[_]>::is_empty))
                {
                    stranded.push(field(job, "name")?);
                }
            }
            Some("failure" | "timed_out") => failed.push(field(job, "name")?),
            _ => {}
        }
    }
    if stranded.is_empty() {
        return Ok(Skip("every job got a runner".into()));
    }
    if !failed.is_empty() {
        return Ok(Skip(format!(
            "a job failed on a runner: {}",
            failed.join(", ")
        )));
    }
    Ok(Rerun(stranded.join(", ")))
}

fn gh(method: &str, path: &str) -> Result<String> {
    output(Command::new("gh").args(["api", "--method", method, path]))
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    let (mut repo, mut run_id, mut attempt) = (None, None, None);
    let mut max_attempts = 3;
    let mut dry = false;
    while let Some(key) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {key}"))
        };
        match key.as_str() {
            "--repo" => repo = Some(value()?),
            "--run-id" => run_id = Some(value()?.parse::<u64>()?),
            "--attempt" => attempt = Some(value()?.parse::<u32>()?),
            "--max-attempts" => max_attempts = value()?.parse()?,
            "--dry-run" => dry = true,
            "-h" | "--help" => {
                println!("rerun-unacquired --repo OWNER/NAME --run-id ID --attempt N [--max-attempts N] [--dry-run]\nCheck completed attempt N. Stop at --max-attempts (default 3). --dry-run prints the decision without starting a new attempt.");
                return Ok(());
            }
            _ => return Err(format!("unknown argument {key}").into()),
        }
    }
    let repo = repo.ok_or("--repo required")?;
    let run_id = run_id.ok_or("--run-id required")?;
    let attempt = attempt.ok_or("--attempt required")?;
    let base = format!("repos/{repo}/actions/runs/{run_id}");
    let response = genos_json::parse(&gh(
        "GET",
        &format!("{base}/attempts/{attempt}/jobs?per_page=100"),
    )?)?;
    match decide(array(&response, "jobs")?, attempt, max_attempts)? {
        Skip(reason) => println!("skip: {reason}"),
        Rerun(names) if dry => println!("dry-run: rerun: not acquired: {names}"),
        Rerun(names) => {
            gh("POST", &format!("{base}/rerun-failed-jobs"))?;
            println!("rerun: not acquired: {names}");
        }
    }
    Ok(())
}
