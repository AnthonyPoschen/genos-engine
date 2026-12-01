//! Check or rewrite a source-asset directory.
//!
//! ```text
//! genos-source check DIR
//! genos-source rewrite DIR
//! ```
//!
//! `check` reads the directory and prints one summary line. `rewrite` writes
//! the canonical files back into `DIR`. The arguments are the only input.
//! There is no environment variable.

use std::path::PathBuf;
use std::process::ExitCode;

use genos_source::{read_dir, write_dir};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("genos-source: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or_else(help)?;
    match command.as_str() {
        "-h" | "--help" => {
            println!("{}", help());
            Ok(())
        }
        "check" => {
            let dir = one_dir(&mut args, "check")?;
            let asset = read_dir(&dir).map_err(|err| err.to_string())?;
            println!("{}", asset.summary());
            Ok(())
        }
        "rewrite" => {
            let dir = one_dir(&mut args, "rewrite")?;
            let asset = read_dir(&dir).map_err(|err| err.to_string())?;
            write_dir(&dir, &asset).map_err(|err| err.to_string())?;
            println!("{}", asset.summary());
            Ok(())
        }
        other => Err(format!("unknown command {other}\n{}", help())),
    }
}

fn one_dir(args: &mut impl Iterator<Item = String>, command: &str) -> Result<PathBuf, String> {
    let dir = args
        .next()
        .ok_or_else(|| format!("{command} needs a directory"))?;
    if args.next().is_some() {
        return Err(format!("{command} takes one directory"));
    }
    Ok(PathBuf::from(dir))
}

fn help() -> String {
    "genos-source check DIR\ngenos-source rewrite DIR\n\ncheck reads a source asset and prints one summary line.\nrewrite writes the canonical files back into DIR.\nThere is no environment variable.".to_owned()
}
