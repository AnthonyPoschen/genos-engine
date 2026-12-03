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

use genos_source::{import_path, read_dir, write_dir};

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
        "import" => {
            let file = args
                .next()
                .ok_or_else(|| "import needs FILE and DIR".to_owned())?;
            let dir = args
                .next()
                .ok_or_else(|| "import needs FILE and DIR".to_owned())?;
            let mut material = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--material" => {
                        material = Some(
                            args.next()
                                .ok_or_else(|| "--material needs a file".to_owned())?,
                        );
                    }
                    other => return Err(format!("unknown option {other}\n{}", help())),
                }
            }
            let asset = import_path(
                std::path::Path::new(&file),
                material.as_deref().map(std::path::Path::new),
            )
            .map_err(|err| err.to_string())?;
            let dir = PathBuf::from(dir);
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
    "genos-source check DIR\ngenos-source rewrite DIR\ngenos-source import FILE DIR [--material FILE]\n\ncheck reads a source asset and prints one summary line.\nrewrite writes the canonical files back into DIR.\nimport writes a glTF, GLB, or OBJ file into a new source directory.\n--material is the text material for an OBJ file.\nThere is no environment variable.".to_owned()
}
