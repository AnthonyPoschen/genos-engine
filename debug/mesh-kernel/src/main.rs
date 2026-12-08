//! `genos-mesh-scale`: the mesh kernel's scale benchmark. Headless; no window.

use std::process::ExitCode;

use genos_mesh_kernel_debug::{parse_args, run, USAGE};

fn main() -> ExitCode {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(err) => {
            eprintln!("{err}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if options.help {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&options) {
        Ok(report) => {
            print!("{}", report.summary());
            if options.gate && !report.failures(&options).is_empty() {
                for failure in report.failures(&options) {
                    eprintln!("FAIL {failure}");
                }
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}
