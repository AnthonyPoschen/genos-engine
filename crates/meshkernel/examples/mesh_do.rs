//! Run native mesh document commands on a saved document without the editor.
//!
//! `cargo run -p genos-meshkernel --example mesh_do -- DOC.json [COMMANDS] [--no-save] [--full]`
//!
//! `COMMANDS` is a JSON command object or a list of them, given inline, as a
//! file path, or as `-` for standard input. The document is loaded from
//! `DOC.json` when that file exists, else it starts empty. When the commands
//! changed the document and `--no-save` is not given, the document is saved
//! back to `DOC.json`. The reply is printed as JSON; long replies are cut to
//! 4000 characters unless `--full` is given.

use std::path::Path;
use std::process::ExitCode;

use genos_meshkernel::document::Documents;
use genos_meshkernel::Mesh;

const HELP: &str = "\
mesh_do: run native mesh document commands on a saved document.

USAGE:
  mesh_do DOC.json [COMMANDS] [--no-save] [--full]

  COMMANDS   a JSON command object or list, inline, a file path, or - for stdin
             (default: {\"command\":\"describe\"})
  --no-save  do not write DOC.json back
  --full     print the whole reply
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mesh_do: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let no_save = args.iter().any(|a| a == "--no-save");
    let full = args.iter().any(|a| a == "--full");
    let plain: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let doc = plain.first().ok_or("give DOC.json")?;
    let text = match plain.get(1).map(|s| s.as_str()) {
        None => r#"{"command":"describe"}"#.to_owned(),
        Some("-") => std::io::read_to_string(std::io::stdin()).map_err(|e| e.to_string())?,
        Some(t) if t.trim_start().starts_with(['{', '[']) => t.to_owned(),
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?,
    };
    let request = genos_json::parse(&text)?;
    let mesh = if Path::new(doc.as_str()).exists() { Mesh::load_file(Path::new(doc.as_str()))? } else { Mesh::new() };
    let mut docs = Documents::new();
    let name = Path::new(doc.as_str()).file_stem().and_then(|s| s.to_str()).unwrap_or("doc").to_owned();
    docs.open(&name, mesh)?;
    let before = docs.revision(&name)?;
    let reply = docs.execute(&name, "agent", &request, None)?;
    let changed = docs.revision(&name)? != before;
    if changed && !no_save {
        let save = genos_json::object([("command", genos_json::string("save")), ("path", genos_json::string(doc.as_str()))]);
        docs.execute(&name, "agent", &save, None)?;
    }
    let mut out = genos_json::encode(&reply);
    if !full && out.len() > 4000 {
        let mut cut = 4000;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str(" ...");
    }
    println!("{out}");
    if changed {
        println!("revision {before} -> {}{}", docs.revision(&name)?, if no_save { " (not saved)" } else { " (saved)" });
    }
    Ok(())
}
