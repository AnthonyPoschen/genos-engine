//! `genos-character-gate`: the combination gate of a dressed character
//! (`docs/systems/character-fit.md`). Headless; no window.
//!
//! It enumerates slot-option combinations (`--slot top=none,tshirt,shirt
//! --slot vest=vest,none` gives eight) and runs, per combination, on a copy
//! of the document wearing them:
//!
//! 1. `layer_check` (rest and the posed set of `--poses`), as the MCP command does;
//! 2. `contact` of each `--contact` gear on what is under it (the worn rest);
//! 3. tears on the drawn garment faces, and hidden faces left exposed, in every pose;
//! 4. the pocket check: the `--pocket` socket on the outermost drawn surface,
//!    at rest and (a surface socket) in every pose.
//!
//! It prints one table and writes `summary.json` under
//! `./genos-debug/character-gate/` unless `--out` names another directory.
//! `--gate` exits 1 when a combination fails.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use genos_docstore::Editable;
use genos_json::{array, bool as json_bool, float, int, object, string, Value};
use genos_meshkernel::layers::{resolved_sockets, Poses};
use genos_meshkernel::Mesh;

/// Usage text. `--help` prints this and exits 0.
pub const USAGE: &str = "genos-character-gate: the slot-combination gate of a dressed character (headless)

Usage: genos-character-gate --doc PATH --slot NAME=OPT,OPT,... [options]

  --doc PATH            the character: a .gmesh or a mesh document .json
  --slot NAME=A,B,...   a slot and the options to try (none for nothing on);
                        repeat for each slot; every combination is run
  --follow S:A,B,...    slots A, B, ... hang on slot S: a combination where S
                        wears none takes them off too (pouches on a vest);
                        repeat
  --contact G,..:U,..   gear parts and the parts under them (an under part a
                        combination does not wear is left out); repeat
  --except P,...        parts the contact check does not judge (rigid pouches)
  --pocket NAME         the socket the butt rests on (default
                        shoulder_pocket_r; - for no pocket check)
  --poses rest|clips|all  the posed set: rest only, every clip key, or the
                        stress poses and every clip key (default clips)
  --reach M             layer check reach (default 0.05)
  --contact-reach M     how far under a gear vertex the layer is looked for
                        (default 0.05)
  --gap-max M           contact: the 95th-percentile gap at most (default 0.006)
  --pocket-max M        pocket: height over the drawn surface at most
                        (default 0.01); below -0.001 is inside a layer
  --out DIR             write summary.json here (default
                        ./genos-debug/character-gate/)
  --gate                exit 1 when a combination fails
  -h, --help            this text
";

/// The gate's arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub doc: Option<PathBuf>,
    pub slots: Vec<(String, Vec<String>)>,
    pub follow: Vec<(String, Vec<String>)>,
    pub contacts: Vec<(Vec<String>, Vec<String>)>,
    pub except: Vec<String>,
    pub pocket: Option<String>,
    pub poses: Poses,
    pub reach: f64,
    pub contact_reach: f64,
    pub gap_max: f64,
    pub pocket_max: f64,
    pub out: Option<PathBuf>,
    pub gate: bool,
    pub help: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            doc: None,
            slots: Vec::new(),
            follow: Vec::new(),
            contacts: Vec::new(),
            except: Vec::new(),
            pocket: Some("shoulder_pocket_r".to_owned()),
            poses: Poses::Clips,
            reach: 0.05,
            contact_reach: 0.05,
            gap_max: 0.006,
            pocket_max: 0.01,
            out: None,
            gate: false,
            help: false,
        }
    }
}

const POCKET_INSIDE: f64 = -0.001;

fn list(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

fn value_of(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} needs a value"))
}

fn metres(text: &str, flag: &str) -> Result<f64, String> {
    text.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| format!("{flag} takes metres, 0 or more; got {text}"))
}

/// Read the arguments.
///
/// # Errors
/// An unknown flag, a missing value, or a value that does not read.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--doc" => options.doc = Some(PathBuf::from(value_of(&mut args, &flag)?)),
            "--slot" => {
                let text = value_of(&mut args, &flag)?;
                let (name, opts) = text.split_once('=').ok_or("--slot is NAME=OPTION,OPTION,...")?;
                let opts = list(opts);
                if name.is_empty() || opts.is_empty() {
                    return Err("--slot is NAME=OPTION,OPTION,...".into());
                }
                options.slots.push((name.to_owned(), opts));
            }
            "--follow" => {
                let text = value_of(&mut args, &flag)?;
                let (host, slots) = text.split_once(':').ok_or("--follow is SLOT:SLOT,SLOT,...")?;
                let slots = list(slots);
                if host.trim().is_empty() || slots.is_empty() {
                    return Err("--follow is SLOT:SLOT,SLOT,...".into());
                }
                options.follow.push((host.trim().to_owned(), slots));
            }
            "--contact" => {
                let text = value_of(&mut args, &flag)?;
                let (gear, under) = text.split_once(':').ok_or("--contact is GEAR,...:UNDER,...")?;
                options.contacts.push((list(gear), list(under)));
            }
            "--except" => options.except = list(&value_of(&mut args, &flag)?),
            "--pocket" => {
                let name = value_of(&mut args, &flag)?;
                options.pocket = (name != "-").then_some(name);
            }
            "--poses" => {
                options.poses = match value_of(&mut args, &flag)?.as_str() {
                    "rest" => Poses::Rest,
                    "clips" => Poses::Clips,
                    "all" => Poses::All,
                    other => return Err(format!("--poses is rest, clips or all, not {other}")),
                }
            }
            "--reach" => options.reach = metres(&value_of(&mut args, &flag)?, &flag)?,
            "--contact-reach" => options.contact_reach = metres(&value_of(&mut args, &flag)?, &flag)?,
            "--gap-max" => options.gap_max = metres(&value_of(&mut args, &flag)?, &flag)?,
            "--pocket-max" => options.pocket_max = metres(&value_of(&mut args, &flag)?, &flag)?,
            "--out" => options.out = Some(PathBuf::from(value_of(&mut args, &flag)?)),
            "--gate" => options.gate = true,
            "-h" | "--help" => options.help = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(options)
}

/// One gear's contact in one combination.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactRow {
    pub gear: String,
    /// Inner-surface vertices with the under layer within reach.
    pub judged: usize,
    pub inside: usize,
    pub max_depth: f64,
    pub p95_gap: f64,
    pub max_gap: f64,
}

/// One combination's results.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub wear: Vec<(String, String)>,
    pub layer_failing: usize,
    pub layer_checked: usize,
    pub contacts: Vec<ContactRow>,
    /// The worst pose for tears (visible patches) and for exposed faces.
    pub tears: (usize, String),
    pub exposed: (usize, String),
    /// The pocket's height over the drawn surface at rest, the lowest and
    /// highest over the poses, and whether a layer lies over it.
    pub pocket: Option<(f64, f64, f64, bool)>,
    pub poses: usize,
    pub failures: Vec<String>,
}

impl Row {
    #[must_use]
    pub fn label(&self) -> String {
        self.wear.iter().map(|(s, o)| format!("{s}={o}")).collect::<Vec<_>>().join(" ")
    }
}

/// The whole run.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub rows: Vec<Row>,
    pub problems: Vec<String>,
}

impl Report {
    /// One line per combination and a total.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut out = String::from("combination | layer fail/pairs | contact (inside, p95 mm) | tears | exposed | pocket mm (rest, min..max) | result\n");
        for row in &self.rows {
            let contact = row.contacts.iter().map(|c| if c.judged == 0 { format!("{} nothing within reach", c.gear) } else { format!("{} {} {:.1}", c.gear, c.inside, c.p95_gap * 1000.0) }).collect::<Vec<_>>().join("; ");
            let pocket = row.pocket.map_or_else(|| "-".to_owned(), |(r, lo, hi, buried)| format!("{:.1} ({:.1}..{:.1}){}", r * 1000.0, lo * 1000.0, hi * 1000.0, if buried { " buried" } else { "" }));
            let result = if row.failures.is_empty() { "PASS".to_owned() } else { format!("FAIL {}", row.failures.join(", ")) };
            let _ = writeln!(out, "{} | {}/{} | {} | {} {} | {} {} | {} | {}", row.label(), row.layer_failing, row.layer_checked, if contact.is_empty() { "-".into() } else { contact }, row.tears.0, row.tears.1, row.exposed.0, row.exposed.1, pocket, result);
        }
        let failing = self.rows.iter().filter(|r| !r.failures.is_empty()).count();
        let _ = writeln!(out, "{} combinations, {failing} failing", self.rows.len());
        for p in &self.problems {
            let _ = writeln!(out, "note: {p}");
        }
        out
    }

    /// Whether every combination passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.rows.iter().all(|r| r.failures.is_empty())
    }

    fn to_json(&self) -> Value {
        let n = |v: usize| int(i64::try_from(v).unwrap_or(i64::MAX));
        array(
            self.rows
                .iter()
                .map(|r| {
                    object([
                        ("wear", Value::Object(r.wear.iter().map(|(s, o)| (s.clone(), string(o.clone()))).collect())),
                        ("layer_failing", n(r.layer_failing)),
                        ("layer_checked", n(r.layer_checked)),
                        ("contacts", array(r.contacts.iter().map(|c| object([("gear", string(c.gear.clone())), ("judged", n(c.judged)), ("inside", n(c.inside)), ("max_depth", float(c.max_depth)), ("p95_gap", float(c.p95_gap)), ("max_gap", float(c.max_gap))])).collect())),
                        ("tears", object([("visible", n(r.tears.0)), ("pose", string(r.tears.1.clone()))])),
                        ("exposed", object([("faces", n(r.exposed.0)), ("pose", string(r.exposed.1.clone()))])),
                        ("pocket", r.pocket.map_or(Value::Null, |(rest, lo, hi, buried)| object([("rest", float(rest)), ("min", float(lo)), ("max", float(hi)), ("buried", json_bool(buried))]))),
                        ("poses", n(r.poses)),
                        ("failures", array(r.failures.iter().cloned().map(string).collect())),
                    ])
                })
                .collect(),
        )
    }
}

/// Every combination of the slots' options, in the order given.
fn combinations(slots: &[(String, Vec<String>)]) -> Vec<Vec<(String, String)>> {
    let mut out: Vec<Vec<(String, String)>> = vec![Vec::new()];
    for (slot, options) in slots {
        out = out.into_iter().flat_map(|done| options.iter().map(move |o| [done.clone(), vec![(slot.clone(), o.clone())]].concat())).collect();
    }
    out
}

fn count(v: &Value, key: &str) -> usize {
    v.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).unwrap_or(0)
}

/// Run one combination on `copy` (already wearing it).
fn check(copy: &mut Mesh, wear: Vec<(String, String)>, options: &Options, problems: &mut Vec<String>) -> Result<Row, String> {
    let poses_name = match options.poses {
        Poses::Rest => "rest",
        Poses::Clips => "clips",
        Poses::All => "all",
    };
    let layer = copy.run(&object([("command", string("layer_check".to_owned())), ("reach", float(options.reach)), ("poses", string(poses_name.to_owned())), ("summary", json_bool(true))]))?.1;
    let mut failures = Vec::new();
    let layer_failing = count(&layer, "failing");
    if layer_failing > 0 {
        failures.push(format!("layer {layer_failing}"));
    }
    let none = BTreeMap::new();
    let mut contacts = Vec::new();
    for (gear, under) in &options.contacts {
        let worn_gear: Vec<String> = gear.iter().filter(|g| copy.active_layers().iter().any(|(_, p)| p == *g) || !copy.slots.values().any(|s| s.all_parts().contains(g))).cloned().collect();
        for c in copy.contact(&worn_gear, &options.except, under, &none, options.contact_reach)? {
            // Worn gear with nothing under it within reach stands off it.
            if c.judged == 0 || c.inside > 0 || c.p95_gap > options.gap_max {
                failures.push(format!("contact {}", c.part));
            }
            contacts.push(ContactRow { gear: c.part, judged: c.judged, inside: c.inside, max_depth: c.max_depth, p95_gap: c.p95_gap, max_gap: c.max_gap });
        }
    }
    let rest = copy.worn_rest(&copy.shape_weights(&none)).into_owned();
    let (mut poses, notes) = copy.check_poses(options.poses);
    problems.extend(notes);
    poses.insert(0, ("rest".to_owned(), rest.clone()));
    let mut tears = (0, String::new());
    let mut exposed = (0, String::new());
    let pocket_socket = options.pocket.as_ref().and_then(|name| resolved_sockets(copy, &none).into_iter().find(|s| &s.name == name));
    let mut pocket: Option<(f64, f64, f64, bool)> = None;
    for (name, positions) in &poses {
        let t = copy.tears(&rest, positions);
        if t.visible > tears.0 {
            tears = (t.visible, name.clone());
        }
        let e = copy.exposed(positions);
        if e > exposed.0 {
            exposed = (e, name.clone());
        }
        if let Some(socket) = &pocket_socket {
            let at = if name == "rest" { Some(socket.position) } else { genos_meshkernel::surface_socket::place(copy, socket, positions).map(|s| s.position) };
            if let Some(found) = at.and_then(|p| copy.pocket(p, positions)) {
                let entry = pocket.get_or_insert((found.height, found.height, found.height, false));
                entry.1 = entry.1.min(found.height);
                entry.2 = entry.2.max(found.height);
                entry.3 |= found.buried;
            }
        }
    }
    if tears.0 > 0 {
        failures.push(format!("tears {}", tears.0));
    }
    if exposed.0 > 0 {
        failures.push(format!("exposed {}", exposed.0));
    }
    if let Some(name) = &options.pocket {
        match pocket {
            None => failures.push(format!("no {name} on the drawn surface")),
            Some((_, lo, hi, buried)) if lo < POCKET_INSIDE || hi > options.pocket_max || buried => failures.push("pocket".to_owned()),
            Some(_) => {}
        }
    }
    Ok(Row { wear, layer_failing, layer_checked: count(&layer, "checked"), contacts, tears, exposed, pocket, poses: poses.len(), failures })
}

/// Run every combination of `options.slots` on the document.
///
/// # Errors
/// No document or no slot given, the document does not load, a slot or
/// option is unknown, or the summary cannot be written.
pub fn run(options: &Options) -> Result<Report, String> {
    let path = options.doc.as_ref().ok_or("--doc names the character")?;
    let mesh = Mesh::load_file(path)?;
    run_on(&mesh, options)
}

/// As [`run`], on a loaded document.
///
/// # Errors
/// As [`run`].
pub fn run_on(mesh: &Mesh, options: &Options) -> Result<Report, String> {
    if options.slots.is_empty() {
        return Err("give at least one --slot NAME=OPTION,...".into());
    }
    let mut rows = Vec::new();
    let mut problems = Vec::new();
    for wear in combinations(&options.slots) {
        let mut copy = mesh.clone();
        for (slot, option) in &wear {
            copy.set_active(slot, option).map_err(|e| format!("--slot {slot}={option}: {e}"))?;
        }
        for (host, slots) in &options.follow {
            if wear.iter().any(|(s, o)| s == host && o == "none") {
                for slot in slots {
                    copy.set_active(slot, "none").map_err(|e| format!("--follow {host}:{slot}: {e}"))?;
                }
            }
        }
        rows.push(check(&mut copy, wear, options, &mut problems)?);
    }
    problems.sort();
    problems.dedup();
    let report = Report { rows, problems };
    let out = options.out.clone().unwrap_or_else(|| PathBuf::from("genos-debug/character-gate"));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(out.join("summary.json"), genos_json::encode(&report.to_json())).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(report)
}
