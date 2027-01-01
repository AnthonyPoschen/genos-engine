//! Every job in lint.yml must be a need of ci-summary, and ci-summary must
//! check its result.
//!
//! gate-knockout lived in its own workflow, so ci-summary could not need it.
//! This check fails when a job in lint.yml is missing from ci-summary's
//! `needs`, or is needed but its result is never read by the summary step.

use genos_tools::{root, Result};
use regex::Regex;
use std::{collections::BTreeSet, env, fs};

fn jobs(text: &str) -> Result<Vec<(String, String)>> {
    let marker = "\njobs:\n";
    let start = text.find(marker).ok_or("lint.yml has no jobs:")? + marker.len();
    let body = &text[start..];
    let header = Regex::new(r"^  ([A-Za-z0-9_-]+):\s*$")?;
    let mut found: Vec<(String, Vec<&str>)> = Vec::new();
    for line in body.lines() {
        if let Some(caps) = header.captures(line) {
            found.push((caps[1].to_owned(), Vec::new()));
        } else if let Some((_, lines)) = found.last_mut() {
            lines.push(line);
        }
    }
    Ok(found
        .into_iter()
        .map(|(name, lines)| (name, lines.join("\n")))
        .collect())
}

fn check(text: &str) -> Result<Vec<String>> {
    let found = jobs(text)?;
    let names: BTreeSet<_> = found.iter().map(|(name, _)| name.as_str()).collect();
    let Some((_, summary)) = found.iter().find(|(name, _)| name == "ci-summary") else {
        return Ok(vec!["lint.yml has no ci-summary job".into()]);
    };
    let needs_re = Regex::new(r"(?m)^\s*needs:\s*\[([^\]]*)\]")?;
    let needs: BTreeSet<String> = needs_re
        .captures(summary)
        .map(|caps| {
            caps[1]
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut errors = Vec::new();
    for (job, _) in &found {
        if job == "ci-summary" {
            continue;
        }
        if !needs.contains(job) {
            errors.push(format!(
                "job {job} is not in ci-summary's needs: add it and check needs.{job}.result"
            ));
        } else if !summary.contains(&format!("needs.{job}.result")) {
            errors.push(format!(
                "ci-summary needs {job} but never reads needs.{job}.result"
            ));
        }
    }
    for need in &needs {
        if !names.contains(need.as_str()) {
            errors.push(format!(
                "ci-summary needs {need}, which is not a job in lint.yml"
            ));
        }
    }
    Ok(errors)
}

fn workflow() -> Result<String> {
    Ok(fs::read_to_string(root().join(".github/workflows/lint.yml"))?)
}

fn self_test() -> Result<()> {
    let text = workflow()?;
    let live = check(&text)?;
    if !live.is_empty() {
        return Err(live.join("\n").into());
    }
    let dropped = text.replacen(", gate-knockout]", "]", 1);
    if !check(&dropped)?
        .iter()
        .any(|e| e.contains("gate-knockout is not in"))
    {
        return Err("dropping a need must fail".into());
    }
    let added = text.replacen(
        "\n  ci-summary:\n",
        "\n  new-gate:\n    runs-on: ubuntu-latest\n\n  ci-summary:\n",
        1,
    );
    if !check(&added)?
        .iter()
        .any(|e| e.contains("new-gate is not in"))
    {
        return Err("a new job left out must fail".into());
    }
    println!("lint-ci-summary self-test: ok");
    Ok(())
}

fn main() -> Result<()> {
    match env::args().nth(1).as_deref() {
        Some("--self-test") => self_test(),
        None => {
            let errors = check(&workflow()?)?;
            for error in &errors {
                eprintln!("lint-ci-summary: {error}");
            }
            if errors.is_empty() {
                println!("lint-ci-summary: ci-summary needs and checks every job in lint.yml");
                Ok(())
            } else {
                Err("ci-summary is missing a lint.yml job".into())
            }
        }
        Some("-h" | "--help") => {
            println!("lint-ci-summary [--self-test]\nFail when a lint.yml job is missing from ci-summary.");
            Ok(())
        }
        Some(_) => Err("expected --self-test".into()),
    }
}
