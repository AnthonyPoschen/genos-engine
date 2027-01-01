use genos_tools::{root, Result};
use std::process::Command;
fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!("lint-clippy-fixture\nCheck the disallowed methods and clean fixtures.");
        return Ok(());
    }
    for case in ["fail", "pass"] {
        let out = Command::new("cargo")
            .current_dir(root())
            .args([
                "clippy",
                "--offline",
                "--manifest-path",
                &format!("lint/fixture/{case}/Cargo.toml"),
                "--message-format=short",
                "--",
                "-D",
                "warnings",
            ])
            .output()?;
        let text = String::from_utf8([out.stdout, out.stderr].concat())?;
        if out.status.success() != (case == "pass")
            || (case == "fail"
                && ["std::thread::sleep", "std::env::var", "std::env::var_os"]
                    .iter()
                    .any(|s| !text.contains(s)))
        {
            return Err(format!("{case} fixture mismatch\n{text}").into());
        }
    }
    println!("clippy fixture passed");
    Ok(())
}
