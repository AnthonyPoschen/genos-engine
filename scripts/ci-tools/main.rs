mod affected;
#[path = "../rust-tools/src/baseline.rs"]
mod baseline;
mod graph;
mod growth;
mod quit;
mod rerun;

use genos_json::Value;
use std::path::Path;
use std::process::Command;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const ROOT: &str = env!("CI_ROOT");

fn output(command: &mut Command) -> Result<String> {
    let out = command.output()?;
    if !out.status.success() {
        return Err(format!("{command:?}: {}", String::from_utf8_lossy(&out.stderr)).into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

fn metadata(root: &Path, locked: bool) -> Result<Value> {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root).args([
        "metadata",
        "--format-version",
        "1",
        "--no-deps",
        "--offline",
    ]);
    if locked {
        cmd.arg("--locked");
    }
    Ok(genos_json::parse(&output(&mut cmd)?)?)
}

fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value]> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("missing array {key}").into())
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string {key}").into())
}

fn libraries() -> Result<()> {
    let meta = metadata(Path::new(ROOT), true)?;
    for pkg in array(&meta, "packages")? {
        for target in array(pkg, "targets")? {
            if array(target, "kind")?
                .iter()
                .any(|k| k.as_str() == Some("lib"))
            {
                println!("{}", field(pkg, "name")?);
                break;
            }
        }
    }
    Ok(())
}

fn main() -> Result<std::process::ExitCode> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("baseline-growth") => return Ok(growth::run(args)),
        Some("affected") => affected::run(args),
        Some("rerun-unacquired") => rerun::run(args),
        Some("libraries") => libraries(),
        Some("quit-gap") => quit::run(),
        Some("-h" | "--help") => {
            println!("ci-tools.sh affected|baseline-growth|rerun-unacquired|libraries|quit-gap|test\nUse --help after a command for its options. libraries lists workspace packages with a library target. quit-gap reads changed paths from stdin.");
            Ok(())
        }
        _ => Err(
            "expected affected, baseline-growth, rerun-unacquired, libraries, quit-gap or test"
                .into(),
        ),
    }?;
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests;
