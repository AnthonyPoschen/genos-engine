//! The project's asset references from the command line (ADR 0047).
//!
//! ```text
//! genos-assets refs PATH [--used-by] [--depth N] [--weak] [--json] [--root DIR]
//! genos-assets check [PATH] [--fix] [--notes] [--json] [--root DIR]
//! genos-assets actions PATH [--slot SLOT=OPTION]... [--json] [--root DIR]
//! genos-assets key PATH... [--new] [--root DIR]
//! genos-assets sync [--prune] [--root DIR]
//! genos-assets forget PATH|KEY [--root DIR]
//! genos-assets catalogue [--json] [--root DIR]
//! genos-assets search [QUERY...] [--role R] [--family F] [--mount M] [--slot S] [--limit N] [--json]
//! genos-assets related PATH|KEY|NAME [--json]
//! genos-assets layout HOST [SLOT=ITEM ...] [--json]
//! genos-assets fits WEAPON [SLOT] | fits --attachment ITEM [--json]
//! genos-assets new KIND NAME --description TEXT [--role R] [--category C] [--tags A,B]
//!     [--mount ID[,param=value]...]... [--slot NAME=ID[,param=value]...]... [--force]
//! ```
//!
//! The arguments are the only input. There is no environment variable.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use genos_assets::catalogue::{self, Catalogue, Filter, NewItem};
use genos_assets::manifest::Slot;
use genos_assets::mount::{Amount, Mount};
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
      registry, then checks again. Without PATH, check and repair cover
      assets/ and debug/scenes/. Pass a PATH to inspect a genos-debug/ mesh.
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

logical assets (docs/systems/asset-organization.md):
  genos-assets catalogue [--json]
      What exists: logical assets by role and by family, with counts, the
      roles and the mount standards. Call it before you make anything.
  genos-assets search [QUERY...] [--role R] [--family F] [--mount M] [--slot S] [--limit N] [--json]
      Logical assets ranked by name, tags, role, category, family, slots,
      mounts, description, material names and path. Every word must match;
      synonyms count (scope is optic, gun is weapon, mag is magazine). With
      no hit it prints close names and exits 1. --slot S keeps assets with
      slot S or that fit a slot S. --limit N (default 20).
  genos-assets related PATH|KEY|NAME [--json]
      One logical asset: its companion files, what it uses, what uses it,
      its family, and the slots it fits or the items that fit its slots.
  genos-assets fits WEAPON [SLOT] [--json]
  genos-assets fits --attachment ITEM [--json]
      Mount matching: every item judged against the weapon's slots (one
      slot, or all), or every weapon slot the item fits, with the reason
      for each refusal and the mesh document option that equips it.
  genos-assets layout HOST [SLOT=ITEM ...] [--json]
      Check one complete selection on a host. Show occupied ranges with
      exclusive ends. A misfit or an overlap exits 1. Use names, paths or
      keys for HOST and ITEM. Example: layout vest left=case right=case
  genos-assets new KIND NAME --description TEXT [--role R] [--category C] [--tags A,B]
                   [--mount ID[,param=value]...]... [--slot NAME=ID[,param=value]...]... [--force]
      Make a family or library item: the folder (assets/weapons/NAME,
      assets/attachments/<category>/NAME, ...), NAME.manifest, a CREDITS.md
      stub and the manifest's registry line. KIND is character, weapon,
      attachment, magazine, clothing, kit, prop, material or animation_set.
      --mount is a mount the item provides; --slot is a slot it has and the
      mount that slot accepts (categories=optic|sight limits the slot).
      It refuses a name, or a close name of the same role, that exists, and
      prints the similar assets; --force makes it anyway.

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
    /// Every `--slot` value as given: SLOT=OPTION for actions, a name for search, NAME=MOUNT for new.
    slots: Vec<String>,
    /// The named values: --role, --family, --description, --category, --tags, --attachment, --limit.
    named: BTreeMap<&'static str, String>,
    mounts: Vec<String>,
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
            "--force" => args.switches.push("--force"),
            "--mount" => args.mounts.push(list.next().ok_or("--mount takes ID[,param=value]...")?),
            name if NAMED.contains(&name) => {
                let key = NAMED.iter().copied().find(|k| *k == name).unwrap_or("--role");
                let value = list.next().ok_or_else(|| format!("{name} takes a value"))?;
                args.named.insert(key, value);
            }
            "--depth" => args.depth = list.next().and_then(|n| n.parse().ok()).filter(|n| *n > 0).ok_or("--depth takes a whole number above 0")?,
            "--root" => args.root = Some(PathBuf::from(list.next().ok_or("--root takes a folder")?)),
            "--slot" => args.slots.push(list.next().ok_or("--slot takes a value; see --help")?),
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

const NAMED: [&str; 7] = ["--role", "--family", "--description", "--category", "--tags", "--attachment", "--limit"];

impl Args {
    fn has(&self, switch: &str) -> bool {
        self.switches.contains(&switch)
    }

    fn named(&self, name: &str) -> Option<&str> {
        self.named.get(name).map(String::as_str)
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
    let build_index = || {
        if args.command == "check" && args.paths.is_empty() {
            Index::from_library(&genos_assets::Library::scan_project(&root))
        } else {
            Index::build(&root)
        }
    };
    let index = build_index();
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
                build_index()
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
        "actions" => actions_cmd(&args, &index),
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
        "catalogue" | "search" | "related" | "fits" | "layout" | "new" => logical(&args, &root, &index),
        other => Err(format!("unknown command {other}; the commands are refs, check, actions, key, sync, forget, catalogue, search, related, fits, layout and new")),
    }
}

fn print_json(value: &genos_json::Value) {
    println!("{}", genos_json::encode(value));
}

/// The logical-asset commands: catalogue, search, related, fits, layout and new.
fn logical(args: &Args, root: &std::path::Path, index: &Index) -> Result<ExitCode, String> {
    let cat = Catalogue::build(index);
    match args.command.as_str() {
        "catalogue" => {
            catalogue_cmd(args, &cat);
            Ok(ExitCode::SUCCESS)
        }
        "search" => search_cmd(args, &cat),
        "related" => {
            let at = cat.find(one(args)?)?;
            let r = cat.related(index, at);
            if args.has("--json") {
                print_json(&cat.related_json(&r));
                return Ok(ExitCode::SUCCESS);
            }
            println!("{}", cat.hit_line(at));
            let members = &cat.assets()[at].members;
            if !members.is_empty() {
                println!("files: {}", members.join(", "));
            }
            for (label, list) in [("uses", &r.uses), ("used by", &r.used_by), ("family", &r.family)] {
                if !list.is_empty() {
                    println!("{label}:");
                    for &i in list {
                        println!("  {}", cat.hit_line(i));
                    }
                }
            }
            if !r.fits.is_empty() {
                println!("fits:");
                for f in &r.fits {
                    println!("  {}", cat.fit_line(f, true));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "fits" => fits_cmd(args, &cat),
        "layout" => layout_cmd(args, &cat),
        _ => new_cmd(args, root, &cat),
    }
}

fn catalogue_cmd(args: &Args, cat: &Catalogue) {
    if args.has("--json") {
        print_json(&cat.summary_json());
        return;
    }
    let s = cat.summary();
    println!("{} logical assets ({} described) over {} files", s.assets, s.described, s.files);
    println!("by role (described/all):");
    for (role, n, d) in &s.roles {
        let names: Vec<&str> = cat.assets().iter().filter(|l| &l.role == role && l.described).map(|l| l.name.as_str()).collect();
        let more = if names.len() > 12 { format!(" and {} more", names.len() - 12) } else { String::new() };
        let shown = if names.is_empty() { String::new() } else { format!("  {}{more}", names[..names.len().min(12)].join(", ")) };
        println!("  {role:<14} {d}/{n}{shown}");
    }
    println!("families with more than one asset:");
    for (family, n) in s.families.iter().filter(|(_, n)| *n > 1) {
        println!("  {family:<22} {n}");
    }
    println!("mount standards: {}", genos_assets::mount::ids());
}

fn search_cmd(args: &Args, cat: &Catalogue) -> Result<ExitCode, String> {
    let filter = Filter {
        role: args.named("--role").map(str::to_owned),
        family: args.named("--family").map(str::to_owned),
        mount: args.mounts.first().cloned(),
        slot: args.slots.first().cloned(),
    };
    let limit = args.named("--limit").map_or(Ok(20), str::parse::<usize>).map_err(|_| "--limit takes a whole number")?;
    let query = args.paths.join(" ");
    let hits = cat.search(&query, &filter);
    let suggestions = if hits.is_empty() { cat.suggest(&query) } else { Vec::new() };
    if args.has("--json") {
        let rows = hits.iter().take(limit).map(|h| cat.brief_json(h.at)).collect();
        print_json(&genos_json::object([
            ("query", genos_json::string(query)),
            ("total", genos_json::int(i64::try_from(hits.len()).unwrap_or(i64::MAX))),
            ("results", genos_json::array(rows)),
            ("suggestions", genos_json::array(suggestions.into_iter().map(genos_json::string).collect())),
        ]));
    } else {
        for h in hits.iter().take(limit) {
            println!("{}", cat.hit_line(h.at));
        }
        let shown = if hits.len() > limit { format!(", {limit} shown") } else { String::new() };
        println!("{} found{shown}", hits.len());
        if !suggestions.is_empty() {
            println!("close words: {}", suggestions.join(", "));
        }
    }
    Ok(if hits.is_empty() { ExitCode::FAILURE } else { ExitCode::SUCCESS })
}

fn layout_cmd(args: &Args, cat: &Catalogue) -> Result<ExitCode, String> {
    use genos_json::{array, object, string, Value};
    let (host, choices) = args.paths.split_first().ok_or("layout takes HOST [SLOT=ITEM ...]")?;
    let host = cat.find(host)?;
    let mut assignments = Vec::new();
    for choice in choices {
        let (slot, item) = choice.split_once('=').ok_or("layout takes SLOT=ITEM")?;
        assignments.push((slot, cat.find(item)?));
    }
    match cat.check_layout(host, &assignments) {
        Ok(placements) => {
            if args.has("--json") {
                print_json(&object([("fits", Value::Bool(true)), ("placements", array(placements.iter().map(|f| cat.fit_json(f)).collect()))]));
            } else {
                for fit in &placements {
                    let range = fit.footprint.as_ref().map_or(String::new(), |p| format!(" on {} {:?}", p.space, p.positions));
                    println!("{}{range}", cat.fit_line(fit, true));
                }
                println!("{} placed", placements.len());
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(why) => {
            if args.has("--json") {
                print_json(&object([("fits", Value::Bool(false)), ("why", string(why))]));
            } else {
                println!("{why}");
            }
            Ok(ExitCode::FAILURE)
        }
    }
}

fn fits_cmd(args: &Args, cat: &Catalogue) -> Result<ExitCode, String> {
    let fits = if let Some(item) = args.named("--attachment") {
        cat.fits_item(cat.find(item)?)
    } else {
        let (weapon, slot) = match args.paths.as_slice() {
            [w] => (w, None),
            [w, s] => (w, Some(s.as_str())),
            _ => return Err("fits takes WEAPON [SLOT], or --attachment ITEM".into()),
        };
        let at = cat.find(weapon)?;
        let names: Vec<String> = match slot {
            Some(s) => vec![s.to_owned()],
            None => cat.assets()[at].slots.iter().map(|s| s.name.clone()).collect(),
        };
        if names.is_empty() {
            return Err(format!("{} declares no slots; its manifest lists them", cat.assets()[at].name));
        }
        let mut all = Vec::new();
        for n in &names {
            all.extend(cat.fits_slot(at, n)?);
        }
        all
    };
    if args.has("--json") {
        print_json(&genos_json::array(fits.iter().map(|f| cat.fit_json(f)).collect()));
    } else {
        for f in &fits {
            println!("{}", cat.fit_line(f, true));
        }
        println!("{} fit, {} do not", fits.iter().filter(|f| f.fits).count(), fits.iter().filter(|f| !f.fits).count());
    }
    Ok(ExitCode::SUCCESS)
}

fn new_cmd(args: &Args, root: &std::path::Path, cat: &Catalogue) -> Result<ExitCode, String> {
    let [kind, name] = args.paths.as_slice() else {
        return Err("new takes KIND NAME; see --help".into());
    };
    let mut slots = Vec::new();
    for text in &args.slots {
        let (slot, mount) = text.split_once('=').ok_or("--slot takes NAME=ID[,param=value]...")?;
        let mut m = Mount::parse(mount)?;
        let categories = m.params.remove("categories").map(|c| match c {
            Amount::Text(t) => t.split('|').map(str::to_owned).collect(),
            Amount::Number(n) => vec![n.to_string()],
        });
        slots.push(Slot { name: slot.to_owned(), accepts: vec![m], categories: categories.unwrap_or_default(), ..Slot::default() });
    }
    let item = NewItem {
        kind: kind.clone(),
        name: name.clone(),
        role: args.named("--role").map(str::to_owned),
        description: args.named("--description").unwrap_or_default().to_owned(),
        tags: args.named("--tags").map_or_else(Vec::new, |t| t.split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).collect()),
        category: args.named("--category").map(str::to_owned),
        provides: args.mounts.iter().map(|m| Mount::parse(m)).collect::<Result<_, _>>()?,
        slots,
    };
    let role = item.role.clone().unwrap_or_else(|| kind.clone());
    let similar = cat.similar(name, &role);
    if !similar.is_empty() {
        println!("similar assets that exist:");
        for (at, _) in &similar {
            println!("  {}", cat.hit_line(*at));
        }
    }
    if similar.iter().any(|(_, blocking)| *blocking) && !args.has("--force") {
        println!("not made: reuse one of these, or give --force to make {name} anyway");
        return Ok(ExitCode::FAILURE);
    }
    for file in catalogue::scaffold(root, &item, &registry::now())? {
        println!("wrote {file}");
    }
    println!("next: put the files in that folder, list them in the manifest's files (main file first), then run genos-assets sync and genos-assets check");
    Ok(ExitCode::SUCCESS)
}

fn actions_cmd(args: &Args, index: &Index) -> Result<ExitCode, String> {
    let path = one(args)?;
    let mut slots = BTreeMap::new();
    for pair in &args.slots {
        let (slot, option) = pair.split_once('=').ok_or("--slot takes SLOT=OPTION")?;
        slots.insert(slot.to_owned(), option.to_owned());
    }
    let resolved = index.actions(path, &slots)?;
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
