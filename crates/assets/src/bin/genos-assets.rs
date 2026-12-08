//! The project's asset references from the command line (ADR 0047).
//!
//! ```text
//! genos-assets refs PATH [--used-by] [--depth N] [--weak] [--json] [--root DIR]
//! genos-assets check [PATH] [--fix] [--notes] [--json] [--root DIR]
//! genos-assets actions PATH [--slot SLOT=OPTION]... [--json] [--root DIR]
//! genos-assets key PATH... [--new] [--root DIR]
//! genos-assets sync [--prune] [--root DIR]
//! genos-assets forget PATH|KEY [--root DIR]
//! ```
//!
//! The arguments are the only input. There is no environment variable.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use genos_assets::{registry, report, Index, Severity};

const HELP: &str = "genos-assets: the project's asset references (ADR 0047)

usage:
  genos-assets refs PATH [--used-by] [--depth N] [--weak] [--json]
      What PATH refers to, or with --used-by what refers to PATH. --depth N
      follows N steps (default 1). --weak adds paths found in script strings.
      For a mesh document it also lists each slot option's hides (regions)
      and shapes (slot shapes with weights).
  genos-assets check [PATH] [--fix] [--notes] [--json]
      The findings for PATH, or for the project. Exits 1 when there is an
      error. --notes adds notes. --fix writes moved paths into JSON referrers,
      gives a new key to each copy of a duplicated document key, and syncs the
      registry, then checks again.
  genos-assets actions PATH [--slot SLOT=OPTION]... [--json]
      The actions mesh document PATH can play, with each variant's source.
      --slot picks an option (none clears an optional slot).
  genos-assets key PATH... [--new]
      Print each asset's key, giving one to an asset that has none: in the
      document's own key field, or on its line in asset-registry.jsonl. --new
      replaces the key.
  genos-assets sync [--prune]
      Bring asset-registry.jsonl up to date with the files under assets/ and
      debug/scenes/: add new assets, record changed content, and follow a
      moved file by the key its document holds or by its content hash. A file
      that moved and changed is reported lost and keeps its line. --prune
      drops lost lines that no reference names.
  genos-assets forget PATH|KEY
      Drop one registry line, for an asset deleted on purpose.

every command:
  --root DIR   the project root (default: the current directory)
  -h, --help   this text

PATH is from the project root, with / between parts, as editor_asset_list
lists it.";

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("genos-assets: {err}");
            ExitCode::from(2)
        }
    }
}

#[derive(Default)]
struct Args {
    command: String,
    paths: Vec<String>,
    /// The switches given: `--used-by`, `--weak`, `--json`, `--fix`, `--notes`, `--new`, `--prune`.
    switches: Vec<&'static str>,
    depth: usize,
    slots: BTreeMap<String, String>,
    root: Option<PathBuf>,
}

fn parse() -> Result<Option<Args>, String> {
    let mut args = Args { depth: 1, ..Args::default() };
    let mut list = std::env::args().skip(1);
    while let Some(arg) = list.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--used-by" => args.switches.push("--used-by"),
            "--weak" => args.switches.push("--weak"),
            "--json" => args.switches.push("--json"),
            "--fix" => args.switches.push("--fix"),
            "--notes" => args.switches.push("--notes"),
            "--new" => args.switches.push("--new"),
            "--prune" => args.switches.push("--prune"),
            "--depth" => args.depth = list.next().and_then(|n| n.parse().ok()).filter(|n| *n > 0).ok_or("--depth takes a whole number above 0")?,
            "--root" => args.root = Some(PathBuf::from(list.next().ok_or("--root takes a folder")?)),
            "--slot" => {
                let pair = list.next().ok_or("--slot takes SLOT=OPTION")?;
                let (slot, option) = pair.split_once('=').ok_or("--slot takes SLOT=OPTION")?;
                args.slots.insert(slot.to_owned(), option.to_owned());
            }
            flag if flag.starts_with('-') => return Err(format!("unknown argument {flag}; see --help")),
            word if args.command.is_empty() => word.clone_into(&mut args.command),
            path => args.paths.push(path.trim_end_matches('/').to_owned()),
        }
    }
    if args.command.is_empty() {
        return Ok(None);
    }
    Ok(Some(args))
}

impl Args {
    fn has(&self, switch: &str) -> bool {
        self.switches.contains(&switch)
    }
}

fn one(args: &Args) -> Result<&str, String> {
    match args.paths.as_slice() {
        [path] => Ok(path),
        _ => Err(format!("{} takes one PATH; see --help", args.command)),
    }
}

/// For a mesh document, each slot option's hides and shapes, one line each.
fn print_slot_effects(index: &Index, path: &str) {
    let effects = index.slot_effects(path);
    if !effects.is_empty() {
        println!("slot options change the wearer:");
        for effect in &effects {
            println!("  {}", report::slot_effect_line(effect));
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let Some(args) = parse()? else {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    };
    let root = match &args.root {
        Some(root) => root.clone(),
        None => std::env::current_dir().map_err(|err| err.to_string())?,
    };
    let index = Index::build(&root);
    match args.command.as_str() {
        "refs" => {
            let path = one(&args)?;
            let found = if args.has("--used-by") { index.used_by(path, args.depth, args.has("--weak"))? } else { index.uses(path, args.depth, args.has("--weak"))? };
            if args.has("--json") {
                println!("{}", genos_json::encode(&report::links(&index, path, if args.has("--used-by") { "used_by" } else { "uses" }, &found)));
            } else {
                let key = index.key(path).map_or_else(|| "no key".to_owned(), |k| format!("key {k}"));
                println!("{path} ({}, {key}) {}:", index.kind(path).map_or("file", genos_assets::Kind::name), if args.has("--used-by") { "is used by" } else { "uses" });
                for link in &found {
                    println!("  {}", report::link_line(link, args.has("--used-by")));
                }
                if found.is_empty() {
                    println!("  nothing");
                }
                if !args.has("--used-by") {
                    print_slot_effects(&index, path);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "check" => {
            let path = match args.paths.as_slice() {
                [] => None,
                [one] => Some(one.as_str()),
                _ => return Err("check takes at most one PATH".into()),
            };
            let index = if args.has("--fix") {
                for change in index.fix(&registry::now())? {
                    println!("fixed {change}");
                }
                Index::build(&root)
            } else {
                index
            };
            let found: Vec<_> = index.check(path)?.into_iter().filter(|f| args.has("--notes") || f.severity != Severity::Note).collect();
            if args.has("--json") {
                println!("{}", genos_json::encode(&report::findings(&found)));
            } else {
                for f in &found {
                    println!("{}", report::finding_line(f));
                }
                let errors = found.iter().filter(|f| f.severity == Severity::Error).count();
                println!("{} findings, {errors} errors", found.len());
            }
            Ok(if found.iter().any(|f| f.severity == Severity::Error) { ExitCode::FAILURE } else { ExitCode::SUCCESS })
        }
        "actions" => {
            let path = one(&args)?;
            let resolved = index.actions(path, &args.slots)?;
            if args.has("--json") {
                println!("{}", genos_json::encode(&report::actions(path, &resolved)));
            } else {
                for (slot, option) in &resolved.active {
                    println!("slot {slot}: {}", option.as_deref().unwrap_or("none"));
                }
                for action in &resolved.actions {
                    let variants: Vec<String> = action.variants.iter().map(|v| format!("{} ({})", v.variant.name, v.source.label())).collect();
                    println!("action {}: {}", action.name, variants.join(", "));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "key" => {
            if args.paths.is_empty() {
                return Err("key takes one or more PATHs".into());
            }
            for path in &args.paths {
                println!("{path} {}", index.ensure_key(path, args.has("--new"))?);
            }
            Ok(ExitCode::SUCCESS)
        }
        "sync" => {
            if !args.paths.is_empty() {
                return Err("sync takes no PATH".into());
            }
            let changes = index.sync(args.has("--prune"), &registry::now())?;
            for change in &changes {
                println!("{}", change.line());
            }
            println!("{} changes; {} lines in {}", changes.iter().filter(|c| !matches!(c, registry::Change::Lost { .. })).count(), Index::build(&root).registry().entries().len(), registry::FILE);
            Ok(if changes.iter().any(|c| matches!(c, registry::Change::Lost { .. })) { ExitCode::FAILURE } else { ExitCode::SUCCESS })
        }
        "forget" => {
            let target = one(&args)?;
            let gone = index.forget(target)?;
            println!("forgot {} key {}", gone.path, gone.key);
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown command {other}; the commands are refs, check, actions, key, sync and forget")),
    }
}
