use genos_tools::{compare, root, Counts, Result};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
};
// Keep design and readability suggestions visible without making them release gates.
const ADVICE: &[&str] = &[
    "clippy::default_trait_access",
    "clippy::assert_is_empty",
    "clippy::too_many_lines",
    "clippy::many_single_char_names",
    "clippy::similar_names",
    "clippy::must_use_candidate",
    "clippy::float_cmp",
    "clippy::chunks_exact_to_as_chunks",
    "clippy::items_after_statements",
    "clippy::struct_excessive_bools",
    "clippy::too_many_arguments",
    "clippy::type_complexity",
    "clippy::unnecessary_wraps",
    "clippy::needless_pass_by_value",
    "clippy::case_sensitive_file_extension_comparisons",
];
const CASTS: [&str; 3] = [
    "clippy::cast_possible_truncation",
    "clippy::cast_possible_wrap",
    "clippy::cast_sign_loss",
];
fn dirs(names: &[&str]) -> Result<Vec<String>> {
    if names.is_empty() {
        return Ok(vec![]);
    }
    let out = Command::new("cargo")
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .current_dir(root())
        .output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
    }
    let meta: Value = serde_json::from_slice(&out.stdout)?;
    let packages = meta["packages"].as_array().ok_or("missing packages")?;
    names
        .iter()
        .map(|name| {
            let pkg = packages
                .iter()
                .find(|p| p["name"] == **name)
                .ok_or_else(|| format!("unknown package {name}"))?;
            let path = Path::new(pkg["manifest_path"].as_str().ok_or("missing manifest")?)
                .strip_prefix(root())?;
            Ok(format!(
                "{}/",
                path.parent().ok_or("missing parent")?.display()
            ))
        })
        .collect()
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let scope = match args.next().as_deref() {
        Some("--packages") => args.next().ok_or("expected package list")?,
        None => std::env::vars_os()
            .find(|(k, _)| k == "GE_CLIPPY_PACKAGES")
            .map_or_else(String::new, |(_, v)| v.to_string_lossy().into_owned()),
        Some("--help" | "-h") => {
            println!("lint-clippy [--packages 'all|none|NAME ...']\nDefaults to GE_CLIPPY_PACKAGES or all packages.");
            return Ok(());
        }
        _ => return Err("unknown option".into()),
    };
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let mut names: Vec<_> = scope.split_whitespace().collect();
    if names == ["none"] {
        println!("no packages affected");
        return Ok(());
    }
    if names == ["all"] {
        names.clear();
    }
    let paths = dirs(&names)?;
    let include = |file: &str| paths.is_empty() || paths.iter().any(|p| file.starts_with(p));
    let mut command = Command::new("cargo");
    command.current_dir(root()).arg("clippy");
    if names.is_empty() {
        command.arg("--workspace");
    } else {
        command.arg("--no-deps");
        for name in names {
            command.args(["-p", name]);
        }
    }
    command.args([
        "--offline",
        "--all-targets",
        "--message-format=json",
        "--",
        "-D",
        "warnings",
    ]);
    for lint in CASTS.iter().chain(ADVICE) {
        command.args(["--force-warn", lint]);
    }
    let mut child = command.stdout(Stdio::piped()).spawn()?;
    let mut suggestions = BTreeSet::new();
    let mut sites = BTreeSet::new();
    let mut bad = false;
    for line in BufReader::new(child.stdout.take().ok_or("missing pipe")?).lines() {
        let line = line?;
        if !line.starts_with('{') {
            continue;
        }
        let event: Value = serde_json::from_str(&line)?;
        let m = &event["message"];
        let level = m["level"].as_str();
        if event["reason"] != "compiler-message" || !matches!(level, Some("warning" | "error")) {
            continue;
        }
        let code = m["code"]["code"].as_str().unwrap_or_default();
        if level == Some("warning") && (CASTS.contains(&code) || ADVICE.contains(&code)) {
            if let Some(span) = m["spans"]
                .as_array()
                .and_then(|a| a.iter().find(|s| s["is_primary"] == true))
            {
                let file = Path::new(span["file_name"].as_str().ok_or("missing file")?);
                let file = file.strip_prefix(root()).unwrap_or(file).to_string_lossy();
                if include(&file) {
                    let line = span["line_start"].as_u64().ok_or("missing line")?;
                    if CASTS.contains(&code) {
                        sites.insert((file.into_owned(), line));
                    } else {
                        suggestions.insert((code.to_owned(), file.into_owned(), line));
                    }
                }
            }
        } else {
            bad = true;
            eprintln!("{}", m["rendered"].as_str().unwrap_or(&line));
        }
    }
    let ok = child.wait()?.success();
    let mut advice = Counts::new();
    for (code, _, _) in suggestions {
        *advice.entry(code).or_default() += 1;
    }
    for (code, n) in advice {
        println!("{code}: {n} suggestions (cargo clippy for details)");
    }
    let mut counts = Counts::new();
    for (file, _) in sites {
        *counts.entry(file).or_default() += 1;
    }
    compare(
        "lossy casts",
        "unique lines",
        "lossy-cast-baseline.txt",
        &counts,
        include,
    )?;
    if bad || !ok {
        return Err("clippy failed".into());
    }
    Ok(())
}
