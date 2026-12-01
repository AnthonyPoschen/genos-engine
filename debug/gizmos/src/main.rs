//! `genos-gizmos`: the editor-gizmo debug binary. Headless; no window.

use std::process::ExitCode;

use genos_gizmos_debug::{apply_env, execute, parse_args, USAGE};

fn main() -> ExitCode {
    let mut options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    if let Err(err) = apply_env(&mut options) {
        eprintln!("{err}");
        return ExitCode::from(2);
    }
    match execute(&options) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}\n\n{USAGE}");
            ExitCode::from(1)
        }
    }
}
