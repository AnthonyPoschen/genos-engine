//! `genos-weapons`: the weapons debug binary. Headless: it drives the weapon
//! state model, dumps the mechanism pose per tick, and runs the gates.
//! See `debug/weapons/README.md`.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use genos_json::{array, bool as flag, float, int, object, string, Value};
use genos_weapons::doc::MeshDoc;
use genos_weapons::gates::{self, Gate};
use genos_weapons::mechanism::Mechanism;
use genos_weapons::state::{Bolt, Chamber, Event, Outcome, WeaponState};
use genos_weapons::{casing, motion, net, Role};

const HELP: &str = "genos-weapons: the weapons debug binary (headless)

USAGE:
  genos-weapons --weapon FILE [--mesh FILE] [--gates] [--calibrate] [--dump]
                [--events LIST] [--start STATE] [--out DIR] [--root DIR]
                [--hand KIND --clips FILE]

ARGUMENTS:
  --weapon FILE   the .weapon document (mechanism data)
  --mesh FILE     the mesh document; default: the one the weapon names
  --gates         run every gate; prints one line each, exit 1 on a failure
  --calibrate     break each gate on purpose and check that it fails
  --dump          write the pose per tick (JSON lines) to OUT/<name>_pose.jsonl
  --events LIST   the scenario for --dump: comma separated EVENT@SECONDS, EVENT one of
                  fire, release (trigger), mag_out, mag_in[:ROUNDS], rack, bolt_catch,
                  selector:NAME; default: the gates' full cycle
  --start STATE   loaded (default), empty (bolt locked back on an empty magazine), last
                  (one round chambered, magazine empty)
  --end SECONDS   the dump's length; default: 0.3 s after the last event
  --out DIR       output folder; default ./genos-debug/weapons
  --root DIR      where asset paths start; default the current folder
  --hand KIND     play a hand action on the mechanism alone (no character): rack, release,
                  mag_tactical or mag_empty, or reload (the one the --start state asks for);
                  prints the clip's markers, the events at them and a travel gate, and
                  writes per tick (60 Hz) the reach, every role value and the state to
                  OUT/<name>_hand_<KIND>.jsonl
  --clips FILE    the clip set that holds the weapon's human clips (`action` objects),
                  for --hand (the soldier's: assets/anims/humanoid_combat.clips)

The gates read the default option of the mesh's `magazine` slot (from --root) for
the port view: with the bolt locked back the follower shows through the port.
";

struct Options {
    weapon: PathBuf,
    mesh: Option<PathBuf>,
    gates: bool,
    calibrate: bool,
    dump: bool,
    events: Option<String>,
    start: String,
    end: Option<f64>,
    out: PathBuf,
    root: PathBuf,
    hand: Option<String>,
    clips: Option<PathBuf>,
}

fn options() -> Result<Option<Options>, String> {
    let mut args = std::env::args().skip(1);
    let mut o = Options {
        weapon: PathBuf::new(),
        mesh: None,
        gates: false,
        calibrate: false,
        dump: false,
        events: None,
        start: "loaded".into(),
        end: None,
        out: PathBuf::from("genos-debug/weapons"),
        root: PathBuf::from("."),
        hand: None,
        clips: None,
    };
    let value = |name: &str, args: &mut std::iter::Skip<std::env::Args>| args.next().ok_or(format!("{name} needs a value"));
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(None);
            }
            "--weapon" => o.weapon = PathBuf::from(value("--weapon", &mut args)?),
            "--mesh" => o.mesh = Some(PathBuf::from(value("--mesh", &mut args)?)),
            "--gates" => o.gates = true,
            "--calibrate" => o.calibrate = true,
            "--dump" => o.dump = true,
            "--events" => o.events = Some(value("--events", &mut args)?),
            "--start" => o.start = value("--start", &mut args)?,
            "--end" => o.end = Some(value("--end", &mut args)?.parse().map_err(|_| "--end is seconds")?),
            "--out" => o.out = PathBuf::from(value("--out", &mut args)?),
            "--root" => o.root = PathBuf::from(value("--root", &mut args)?),
            "--hand" => o.hand = Some(value("--hand", &mut args)?),
            "--clips" => o.clips = Some(PathBuf::from(value("--clips", &mut args)?)),
            other => return Err(format!("unknown argument {other}; see --help")),
        }
    }
    if o.weapon.as_os_str().is_empty() {
        return Err("--weapon is required; see --help".into());
    }
    Ok(Some(o))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn parse_events(mech: &Mechanism, list: &str) -> Result<Vec<(f64, Event)>, String> {
    let mut out = Vec::new();
    for item in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (what, at) = item.split_once('@').ok_or_else(|| format!("{item}: EVENT@SECONDS"))?;
        let at: f64 = at.parse().map_err(|_| format!("{item}: seconds"))?;
        let (name, arg) = what.split_once(':').map_or((what, None), |(n, a)| (n, Some(a)));
        let event = match name {
            "fire" => Event::Fire,
            "release" => Event::TriggerRelease,
            "mag_out" => Event::MagOut,
            "mag_in" => Event::MagIn(arg.map_or(Ok(mech.capacity), str::parse).map_err(|_| format!("{item}: rounds"))?),
            "rack" => Event::Rack,
            "bolt_catch" => Event::BoltCatchRelease,
            "selector" => Event::Selector(mech.detent(arg.unwrap_or("")).ok_or_else(|| format!("{item}: no detent"))?),
            other => return Err(format!("{other} is not an event")),
        };
        out.push((at, event));
    }
    Ok(out)
}

fn start_state(mech: &Mechanism, name: &str) -> Result<WeaponState, String> {
    let mut s = WeaponState::loaded(mech);
    match name {
        "loaded" => {}
        "empty" => {
            s.mag = Some(0);
            s.chamber = Chamber::Empty;
            s.bolt = Bolt::LockedBack;
            s.port_open = true;
        }
        "last" => s.mag = Some(0),
        other => return Err(format!("--start is loaded, empty or last, not {other}")),
    }
    Ok(s)
}

fn chamber_name(c: Chamber) -> &'static str {
    match c {
        Chamber::Empty => "empty",
        Chamber::Loaded => "loaded",
        Chamber::Spent => "spent",
    }
}

fn outcome_name(o: Outcome) -> String {
    match o {
        Outcome::Started(a) => a.name().to_owned(),
        Outcome::Set => "set".into(),
        Outcome::Refused(r) => format!("refused:{}", r.name()),
    }
}

fn event_name(e: Event) -> String {
    match e {
        Event::Fire => "fire".into(),
        Event::TriggerRelease => "release".into(),
        Event::MagOut => "mag_out".into(),
        Event::MagIn(n) => format!("mag_in:{n}"),
        Event::Rack => "rack".into(),
        Event::BoltCatchRelease => "bolt_catch".into(),
        Event::Selector(i) => format!("selector:{i}"),
        Event::Hand(k, then_rack) => format!("hand:{}{}", k.name(), if then_rack { "+rack" } else { "" }),
    }
}

fn state_json(mech: &Mechanism, s: &WeaponState) -> Value {
    object([
        ("mag", s.mag.map_or(Value::Null, |n| int(i64::from(n)))),
        ("chamber", string(chamber_name(s.chamber))),
        ("bolt", string(if s.bolt == Bolt::LockedBack { "locked_back" } else { "forward" })),
        ("selector", string(mech.detents.get(usize::from(s.selector)).map_or("?", |d| d.name.as_str()))),
        ("action", s.current.map_or(Value::Null, |c| string(c.action.name()))),
        ("action_start", s.current.map_or(Value::Null, |c| int(i64::from(c.start)))),
        ("port_open", flag(s.port_open)),
        ("reload", string(s.reload_kind())),
        ("hand", s.hand.map_or(Value::Null, |h| object([("kind", string(h.kind.name())), ("start", int(i64::from(h.start))), ("had_mag", flag(h.had_mag)), ("then_rack", flag(h.then_rack))]))),
        ("hash", string(format!("{:016x}", net::hash(s)))),
    ])
}

fn vec3(v: [f64; 3]) -> Value {
    array(v.iter().map(|x| float((x * 1e6).round() / 1e6)).collect())
}

fn dump(mech: &Mechanism, doc: Option<&MeshDoc>, opts: &Options) -> Result<PathBuf, String> {
    let (start, events, end) = if let Some(list) = &opts.events {
        let parsed = parse_events(mech, list)?;
        let latest = parsed.iter().map(|(t, _)| *t).fold(0.0, f64::max);
        (start_state(mech, &opts.start)?, parsed, latest + 0.3)
    } else {
        gates::full_cycle(mech)
    };
    let samples = gates::run(mech, start, &events, opts.end.unwrap_or(end));
    std::fs::create_dir_all(&opts.out).map_err(|e| format!("{}: {e}", opts.out.display()))?;
    let path = opts.out.join(format!("{}_pose.jsonl", file_stem(&opts.weapon)));
    let mut file = std::io::BufWriter::new(std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?);
    let port = doc.and_then(|d| d.socket(&mech.ejection.socket)).map(|s| s.position);
    let mut fired: Vec<casing::Casing> = Vec::new();
    for s in &samples {
        let now = f64::from(s.tick) / f64::from(mech.tick_hz);
        for (e, o) in &s.events {
            if *e == Event::Fire && *o == Outcome::Started(genos_weapons::Action::Fire) {
                if let Some(p) = port {
                    fired.push(casing::spawn(mech, p, s.state.shots, now + mech.cycle.seconds * mech.cycle.eject_at));
                }
            }
        }
        let bones = motion::bone_transforms(mech, &s.values);
        let casings: Vec<Value> = fired
            .iter()
            .zip(0_i64..)
            .filter_map(|(c, i)| casing::at(c, -1.4, now).map(|at| object([("shot", int(i)), ("pos", vec3(at.pos)), ("alpha", float(at.alpha)), ("bounces", int(i64::from(at.bounces)))])))
            .collect();
        let line = object([
            ("tick", int(i64::from(s.tick))),
            ("t", float(now)),
            ("events", array(s.events.iter().map(|(e, o)| string(format!("{}={}", event_name(*e), outcome_name(*o)))).collect())),
            ("state", state_json(mech, &s.state)),
            ("values", Value::Object(s.values.iter().map(|(r, v)| (r.name().to_owned(), float((v * 1e6).round() / 1e6))).collect())),
            ("bones", Value::Object(bones.iter().map(|(b, r)| (b.clone(), object([("rot", array(r.rot.iter().map(|x| float(*x)).collect())), ("trans", vec3(r.trans))]))).collect())),
            ("casings", array(casings)),
        ]);
        writeln!(file, "{}", genos_json::encode(&line)).map_err(|e| e.to_string())?;
    }
    file.flush().map_err(|e| e.to_string())?;
    // A compact summary for the terminal: each event and the state after it.
    for s in samples.iter().filter(|s| !s.events.is_empty()) {
        let evs: Vec<String> = s.events.iter().map(|(e, o)| format!("{}={}", event_name(*e), outcome_name(*o))).collect();
        println!("tick {:4} {:<40} {}", s.tick, evs.join(" "), genos_json::encode(&state_json(mech, &s.state)));
    }
    let peak = |role: Role| samples.iter().filter_map(|s| s.values.iter().find(|(r, _)| *r == role).map(|(_, v)| *v)).fold(f64::MIN, f64::max);
    let peaks: Vec<String> = mech.roles.iter().map(|r| format!("{} {:.4}", r.role.name(), peak(r.role))).collect();
    println!("peak values: {}", peaks.join(", "));
    Ok(path)
}

fn file_stem(p: &Path) -> String {
    p.file_stem().map_or_else(|| "weapon".into(), |s| s.to_string_lossy().into_owned())
}

fn print_gates(gates: &[Gate]) -> bool {
    let mut ok = true;
    for g in gates {
        println!("{} {:<14} {}", if g.ok { "PASS" } else { "FAIL" }, g.name, g.detail);
        ok &= g.ok;
    }
    ok
}

/// Break each gate on purpose: each must fail.
fn calibrate(mech: &Mechanism, doc: &MeshDoc) -> bool {
    let mut cases: Vec<(String, Gate)> = Vec::new();
    // Travel: a follower mapped past its travel.
    let mut m = mech.clone();
    if let Some(rig) = m.roles.iter_mut().find(|r| r.follows.is_some()) {
        if let Some(f) = rig.follows.as_mut() {
            for p in &mut f.map {
                p[1] *= 1.5;
            }
        }
        let (s, e, end) = gates::full_cycle(&m);
        cases.push(("follower 1.5x its travel".into(), gates::travel(&m, &gates::run(&m, s, &e, end))));
    }
    // Intersections: the pulled part moves up through the receiver instead of back.
    let mut m = mech.clone();
    if let Some(rig) = m.roles.iter_mut().find(|r| r.role == m.pulls) {
        rig.axis = [0.0, -1.0, 0.0];
        let (s, e, end) = gates::full_cycle(&m);
        cases.push((format!("{} pulled down", m.pulls.name()), gates::intersections(&m, doc, &gates::run(&m, s, &e, end))));
    }
    // Lock open: a state model whose bolt never locks (with a hold-open),
    // or that locks on an empty magazine (with none, an AK).
    if mech.hold_open {
        cases.push((
            "bolt never locks".into(),
            gates::lock_open_with(mech, &mut |s, m, e, t| {
                let o = s.apply(m, e, t);
                s.bolt = Bolt::Forward;
                o
            }),
        ));
    } else {
        cases.push((
            "bolt locks open with no hold-open".into(),
            gates::lock_open_with(mech, &mut |s, m, e, t| {
                let o = s.apply(m, e, t);
                if s.mag == Some(0) && s.chamber == genos_weapons::Chamber::Empty {
                    s.bolt = Bolt::LockedBack;
                }
                o
            }),
        ));
    }
    // Reloads: a magazine that chambers a round when it goes in.
    cases.push((
        "magazine chambers a round".into(),
        gates::reloads_with(mech, &mut |s, m, e, t| {
            let o = s.apply(m, e, t);
            if matches!(e, Event::MagIn(_)) {
                s.bolt = Bolt::Forward;
                s.chamber = Chamber::Loaded;
            }
            o
        }),
    ));
    // Casings: thrown straight back at the face, and thrown to the left.
    let mut m = mech.clone();
    m.ejection.direction = [0.0, 0.2, -0.98];
    m.ejection.spread_deg = 0.0;
    cases.push(("casing thrown back".into(), gates::casings(&m, doc, 16)));
    let mut m = mech.clone();
    m.ejection.direction[0] = -m.ejection.direction[0];
    cases.push(("casing thrown left".into(), gates::casings(&m, doc, 16)));
    // Port view: the cover never opens, and the bolt does not lock back.
    let mut m = mech.clone();
    if let Some(rig) = m.roles.iter_mut().find(|r| r.role == Role::EjectionPortCover) {
        rig.travel = [rig.rest, rig.rest];
        cases.push(("cover never opens".into(), genos_weapons::port::port_view(&m, doc, None)));
    }
    // The bolt held forward where the port view wants it back: by the
    // lock value, or (no hold-open) by the cycled part's travel.
    let mut m = mech.clone();
    m.lock_value = 0.0;
    if !m.hold_open {
        if let Some(r) = m.roles.iter_mut().find(|r| r.role == m.cycles) {
            r.travel[1] = 0.0;
        }
    }
    cases.push(("bolt locks forward".into(), genos_weapons::port::port_view(&m, doc, None)));
    // Port casings: thrown down into the open cover (a weapon with a cover).
    if mech.rig(Role::EjectionPortCover).is_some() {
        let mut m = mech.clone();
        m.ejection.direction = [-0.5, -0.85, 0.0];
        m.ejection.spread_deg = 0.0;
        cases.push(("casing thrown down".into(), genos_weapons::port::port_casings(&m, doc, 16)));
    } else {
        println!("n/a        port_casings   no ejection port cover: nothing to break");
    }
    let mut ok = true;
    for (what, g) in &cases {
        println!("{} {:<14} broken: {what}: {}", if g.ok { "NOT CAUGHT" } else { "CAUGHT" }, g.name, g.detail);
        ok &= !g.ok;
    }
    ok
}

/// Play the hand actions of `kind` (or the reload the state asks for) on the
/// mechanism alone, as a server steps them: the hand action goes into the
/// replicated state (`Event::Hand`) and its events come at the clip's
/// markers (`hands::advance`). Print the events and a travel gate, write
/// the ticks (with the replicated bytes' hash).
fn hand(mech: &Mechanism, opts: &Options, kind: &str) -> Result<(PathBuf, bool), String> {
    use genos_weapons::hands::{self, HandClip, HandKind, HandSet};
    let path = opts.clips.as_ref().ok_or("--hand needs --clips FILE")?;
    let doc = genos_json::parse(&read(path)?)?;
    let mut clips = std::collections::BTreeMap::new();
    for c in doc.get("clips").and_then(genos_json::Value::as_array).map_or(&[][..], |l| l) {
        let (Some(name), Some(action)) = (c.get("name").and_then(genos_json::Value::as_str), c.get("action")) else { continue };
        clips.insert(name.to_owned(), HandClip::from_json(name, c.get("duration").and_then(genos_json::Value::as_f64).unwrap_or(0.0), action)?);
    }
    let set = HandSet::resolve(&mech.hands, &clips);
    let mut state = start_state(mech, &opts.start)?;
    let plan = if kind == "reload" { hands::reload_plan(&state) } else { vec![HandKind::parse(kind)?] };
    let first = *plan.first().ok_or("nothing to reload")?;
    for k in &plan {
        let name = mech.hands.clip(*k).ok_or_else(|| format!("{} names no clip for {}", mech.name, k.name()))?;
        let clip = set.get(*k).ok_or_else(|| format!("{}: no clip {name} with an action object", path.display()))?;
        println!("{} ({name}, {:.2} s): markers {:?}", k.name(), clip.duration, clip.markers);
    }
    let out = state.apply(mech, Event::Hand(first, plan.len() > 1), 0);
    println!("  tick 0 hand {} -> {}", first.name(), outcome_name(out));
    let mut lines = Vec::new();
    let mut ok = true;
    let step = mech.tick_hz / 60;
    let mut tick = 0_u32;
    while state.hand.is_some() && tick < mech.tick_hz * 20 {
        let next = tick + step.max(1);
        for (t, event, out) in hands::advance(&mut state, mech, &set, tick, next) {
            println!("  tick {t} ({:.3} s) {event:?} -> {}", f64::from(t) / f64::from(mech.tick_hz), outcome_name(out));
        }
        tick = next;
        let now = f64::from(tick) / f64::from(mech.tick_hz);
        let values = motion::role_values_timed_unclamped(mech, &state, now, &[], hands::timing_of(&state, &set));
        for (role, v) in &values {
            if let Some(rig) = mech.rig(*role) {
                if *v < rig.travel[0] - 1e-9 || *v > rig.travel[1] + 1e-9 {
                    ok = false;
                }
            }
        }
        let (action, reach, carry) = match state.hand.and_then(|h| set.get(h.kind).map(|c| (h, c))) {
            Some((h, c)) => {
                let t = now - f64::from(h.start) / f64::from(mech.tick_hz);
                let reach = c.reaches_at(t).into_iter().map(|(r, w)| genos_json::object([("grip", genos_json::string(r.grip.clone())), ("weight", genos_json::float((w * 1e4).round() / 1e4))])).collect();
                (genos_json::string(h.kind.name()), reach, c.carries(t))
            }
            None => (Value::Null, Vec::new(), false),
        };
        lines.push(genos_json::encode(&genos_json::object([
            ("tick", int(i64::from(tick))),
            ("action", action),
            ("reach", genos_json::array(reach)),
            ("carry", genos_json::bool(carry)),
            ("roles", Value::Object(values.iter().map(|(r, v)| (r.name().to_owned(), genos_json::float((v * 1e6).round() / 1e6))).collect())),
            ("state", state_json(mech, &state)),
        ])));
    }
    println!("after: mag {:?}, chamber {}, bolt {:?}", state.mag, chamber_name(state.chamber), state.bolt);
    println!("{} travel: every part inside its travel through the hand actions", if ok { "PASS" } else { "FAIL" });
    std::fs::create_dir_all(&opts.out).map_err(|e| e.to_string())?;
    let file = opts.out.join(format!("{}_hand_{kind}.jsonl", mech.name.replace(' ', "_")));
    std::fs::write(&file, lines.join("\n") + "\n").map_err(|e| format!("{}: {e}", file.display()))?;
    Ok((file, ok))
}

/// The default magazine option of the mesh document `text`, read from
/// `root`, and its origin in the weapon frame (the `magazine` socket).
fn magazine(text: &str, root: &Path) -> Option<(MeshDoc, [f64; 3])> {
    let doc = genos_json::parse(text).ok()?;
    let slot = doc.get("mesh")?.get("slots")?.as_array()?.iter().find(|s| s.get("name").and_then(Value::as_str) == Some("magazine"))?;
    let default = slot.get("default").and_then(Value::as_str)?;
    let option = slot.get("options")?.as_array()?.iter().find(|o| o.get("name").and_then(Value::as_str) == Some(default))?;
    let path = option.get("mesh")?.get("path")?.as_str()?;
    let mag = MeshDoc::parse(&read(&root.join(path)).ok()?).ok()?;
    let at = doc.get("sockets")?.as_array()?.iter().find(|s| s.get("name").and_then(Value::as_str) == Some("magazine"))?.get("position")?.as_array()?.iter().filter_map(Value::as_f64).collect::<Vec<_>>();
    Some((mag, [*at.first()?, *at.get(1)?, *at.get(2)?]))
}

fn run() -> Result<i32, String> {
    let Some(opts) = options()? else { return Ok(0) };
    let mech = Mechanism::parse(&read(&opts.weapon)?).map_err(|e| format!("{}: {e}", opts.weapon.display()))?;
    let mesh_path = opts.mesh.clone().unwrap_or_else(|| opts.root.join(&mech.mesh_path));
    let mut held_mag = None;
    let doc = match read(&mesh_path) {
        Ok(text) => {
            held_mag = magazine(&text, &opts.root);
            Some(MeshDoc::parse(&text).map_err(|e| format!("{}: {e}", mesh_path.display()))?)
        }
        Err(e) if opts.gates || opts.calibrate => return Err(e),
        Err(_) => None,
    };
    let mut code = 0;
    if let Some(kind) = &opts.hand {
        let (file, ok) = hand(&mech, &opts, kind)?;
        println!("hand action per tick: {}", file.display());
        if !ok {
            code = 1;
        }
    }
    if opts.dump {
        let path = dump(&mech, doc.as_ref(), &opts)?;
        println!("pose per tick: {}", path.display());
    }
    if let Some(doc) = &doc {
        if opts.gates && !print_gates(&gates::all_with(&mech, doc, held_mag.as_ref().map(|(m, at)| (m, *at)))) {
            code = 1;
        }
        if opts.calibrate && !calibrate(&mech, doc) {
            code = 1;
        }
    }
    if !opts.dump && !opts.gates && !opts.calibrate && opts.hand.is_none() {
        println!("{}", genos_json::encode(&state_json(&mech, &WeaponState::loaded(&mech))));
    }
    Ok(code)
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(code) => std::process::ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) => {
            eprintln!("genos-weapons: {e}");
            std::process::ExitCode::from(2)
        }
    }
}
