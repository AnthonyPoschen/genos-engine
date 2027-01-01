//! `genos-net-view`: the networking debug binary. Headless, stats only.
//! See `debug/networking/README.md`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use genos_json::{self as json, Value};
use genos_mcp::command::{self, CommandSpec};
use genos_net::session::Session;
use genos_net_view::{
    case, check, default_out, dump, execute, mark, picker, report, restore, snapshot_value, Mark,
    Run, CHECK_CASES,
};

/// Default MCP port. Lighting uses 8766, the editor 8765, physics 8767.
const MCP_PORT: u16 = 8768;

/// `genos-mcp` serves a lighting scene resource next to the commands. The
/// networking commands ignore it.
const MCP_ROOM: &str = include_str!("../../../examples/stress/scenes/room.rhai");

const USAGE: &str =
    "genos-net-view: one server and N clients in one process over seeded lossy links

  --datagrams            check 60 duplex UDP packets over loopback (use alone)
  --list                 case picker: print every case and exit
  --case NAME            duel, spread, battle, battle_nocap, battle_full (default duel)
  --clients N            clients (default: the case's)
  --seconds S            measured seconds after the warm-up (default 10)
  --warmup S             seconds before the measured window (default 2)
  --seed N               bot and object seed (default 7)
  --latency-ms MS        one-way link latency (default 100)
  --jitter-ms MS         link jitter, plus or minus (default 20)
  --loss-pct P           link loss in percent (default 2)
  --link-seed N          seed of the loss and jitter sequence (default 1)
  --snapshot-bytes N     snapshot byte cap; 0 removes it (default: the case's)
  --set KEY=VALUE        any NetSettings key (repeatable; after the flags above)
  --knockout replay      turn restore and replay off; the check must then fail
  --check                run every case, gate each, write metrics.json
  --replay               run twice from tick 0; fail when a checksum differs
  --dump INDEX           print one body on the server and every client at the end
  --snapshot FILE        write the session snapshot (net_snapshot) at the end
  --restore FILE         rebuild a snapshot, run to its tick, compare checksums
  --out DIR              metrics.json goes here (default ./genos-debug/networking)
  --mcp                  serve MCP and POST /cmd/<name> on 127.0.0.1:8768
  --mcp-port N           the same on port N; runs until net_quit
  -h, --help             this text

A plain run prints the metrics JSON of the measured window. Guided review: read
kb_s_down_max against the plan's table, prediction_error_mm_p99 (<= 50),
position_bit_mismatches and replicated_checksum_mismatches (0), owned_converged
(every client), rollbacks against input_missing and input_late, and
records_deferred under the battle's byte cap. --check exits 1 on a failed gate.
There are no environment mirrors: every knob is an argument or --set.";

struct Options {
    run: Run,
    check: bool,
    replay: bool,
    dump: Option<u32>,
    snapshot: Option<PathBuf>,
    restore: Option<PathBuf>,
    out: Option<PathBuf>,
    mcp_port: Option<u16>,
    list: bool,
}

fn number<T: std::str::FromStr>(flag: &str, text: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{flag} needs a number, got {text}"))
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut args = args.into_iter();
    let mut name = "duel".to_string();
    let mut flags: Vec<(String, String)> = Vec::new();
    let mut sets: Vec<String> = Vec::new();
    let mut o = Options {
        run: Run::of(case("duel")?),
        check: false,
        replay: false,
        dump: None,
        snapshot: None,
        restore: None,
        out: None,
        mcp_port: None,
        list: false,
    };
    let mut clients = None;
    let mut knockout = false;
    while let Some(arg) = args.next() {
        let mut value = |flag: &str| args.next().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--list" => o.list = true,
            "--check" => o.check = true,
            "--replay" => o.replay = true,
            "--mcp" => o.mcp_port = Some(MCP_PORT),
            "--case" => name = value("--case")?,
            "--clients" => clients = Some(number::<u32>("--clients", &value("--clients")?)?),
            "--knockout" => {
                let what = value("--knockout")?;
                if what != "replay" {
                    return Err(format!("--knockout takes replay, got {what}"));
                }
                knockout = true;
            }
            "--set" => sets.push(value("--set")?),
            "--dump" => o.dump = Some(number("--dump", &value("--dump")?)?),
            "--snapshot" => o.snapshot = Some(PathBuf::from(value("--snapshot")?)),
            "--restore" => o.restore = Some(PathBuf::from(value("--restore")?)),
            "--out" => o.out = Some(PathBuf::from(value("--out")?)),
            "--mcp-port" => {
                let port: u16 = number("--mcp-port", &value("--mcp-port")?)?;
                if port == 0 {
                    return Err("--mcp-port needs 1 to 65535".into());
                }
                o.mcp_port = Some(port);
            }
            flag @ ("--seconds" | "--warmup" | "--seed" | "--latency-ms" | "--jitter-ms"
            | "--loss-pct" | "--link-seed" | "--snapshot-bytes") => {
                let v = value(flag)?;
                flags.push((flag.to_string(), v));
            }
            other => return Err(format!("unknown argument {other}\n\n{USAGE}")),
        }
    }
    o.run = Run::of(case(&name)?);
    o.run.knockout_replay = knockout;
    if let Some(n) = clients {
        o.run.clients = n;
    }
    for (flag, v) in flags {
        let s = &mut o.run.settings;
        match flag.as_str() {
            "--seconds" => o.run.seconds = number(&flag, &v)?,
            "--warmup" => o.run.warmup_s = number(&flag, &v)?,
            "--seed" => o.run.seed = number(&flag, &v)?,
            "--latency-ms" => s.set_key("link_latency_ms", &v)?,
            "--jitter-ms" => s.set_key("link_jitter_ms", &v)?,
            "--loss-pct" => s.set_key("link_loss_pct", &v)?,
            "--link-seed" => s.set_key("link_seed", &v)?,
            _ => s.set_key("snapshot_bytes", &v)?,
        }
    }
    for kv in sets {
        let (k, v) = kv
            .split_once('=')
            .ok_or_else(|| format!("--set needs KEY=VALUE, got {kv}"))?;
        o.run.settings.set_key(k, v)?;
    }
    Ok(Some(o))
}

fn datagrams() -> Result<(), String> {
    use genos_net::server::transport::{Host, Remote, DATAGRAM_BYTES};
    use genos_net::{server::Server, NetBody, NetId, NetSettings};
    let server = Server::new(NetSettings::default(), std::io::sink())?;
    let mut host = Host::bind(([127, 0, 0, 1], 0).into(), server, [0; 32], None)?;
    let mut guest = Remote::connect(host.addr()?, [0; 32])?;
    let owner = NetId {
        index: 1,
        generation: 1,
    };
    for now in 0..3 {
        guest.poll(now, None)?;
        host.poll(None, |server, _| {
            server.insert(owner, NetBody::default())?;
            Ok(owner)
        })?;
    }
    for seq in 1..=60 {
        let data = [seq; DATAGRAM_BYTES];
        guest.send_datagram(&data)?;
        host.poll(None, |_, _| Err("unexpected join".into()))?;
        if host.take_datagrams() != [(owner, data.to_vec())] {
            return Err(format!(
                "uplink mismatch at {seq}, rejected {}",
                host.rejected()
            ));
        }
        host.send_datagram(owner, &data)?;
        host.step()?;
        guest.poll(host.server.now_us(), None)?;
        if guest.take_datagrams() != [data] {
            return Err(format!("downlink mismatch at {seq}"));
        }
    }
    println!(
        r#"{{"uplink":60,"downlink":60,"bytes_each":{DATAGRAM_BYTES},"rejected":{}}}"#,
        host.rejected()
    );
    Ok(())
}

fn run() -> Result<(), String> {
    if std::env::args().skip(1).eq(["--datagrams"]) {
        return datagrams();
    }
    let Some(o) = parse_args(std::env::args().skip(1))? else {
        println!("{USAGE}");
        return Ok(());
    };
    if o.list {
        print!("{}", picker());
        return Ok(());
    }
    if let Some(port) = o.mcp_port {
        return serve(o.run, port);
    }
    let out = o.out.clone().unwrap_or_else(default_out);
    if o.check {
        print!("{}", check(&o.run, &CHECK_CASES, &out)?);
        return Ok(());
    }
    if let Some(path) = &o.restore {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (run, session) = restore(&json::parse(&text)?)?;
        println!(
            "restore=match case={} ticks={} checksum={:016x}",
            run.case,
            session.ticks(),
            session.server_checksum()
        );
        return Ok(());
    }
    let (session, report) = execute(&o.run)?;
    if o.replay {
        let (again, _) = execute(&o.run)?;
        if again.server_checksum() != session.server_checksum() {
            return Err("replay=diverged".into());
        }
        println!(
            "replay=match case={} ticks={} checksum={:016x}",
            o.run.case,
            session.ticks(),
            session.server_checksum()
        );
        return Ok(());
    }
    if let Some(index) = o.dump {
        println!("{}", json::encode(&dump(&session, index)?));
    }
    if let Some(path) = &o.snapshot {
        std::fs::write(path, json::encode(&snapshot_value(&o.run, &session)))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    println!("{}", json::encode(&report.metrics));
    if report.failures.is_empty() {
        Ok(())
    } else {
        Err(format!("failed: {}", report.failures.join("; ")))
    }
}

fn spec(name: &str, description: &str) -> CommandSpec {
    CommandSpec {
        name: name.into(),
        description: description.into(),
        schema: json::object([
            ("type", json::string("object")),
            ("additionalProperties", json::bool(true)),
        ]),
    }
}

fn specs() -> Vec<CommandSpec> {
    vec![
        spec("net_cases", "The case picker: name and summary of every case."),
        spec("net_load", "Load a case at tick 0. case is the name; clients is optional."),
        spec("net_reset", "Rebuild the current case at tick 0 with the settings in force."),
        spec("net_step", "Run ticks (default 60) of one server and every client."),
        spec("net_metrics", "The probes since the last load, reset, or metrics call: bandwidth, prediction error, rollbacks, bit mismatches, checksums, input late and missing, notices, tick time, RTT, loss."),
        spec("net_dump", "One body (index) on the server and on every client: bits, drawn position, prediction."),
        spec("get_net_settings", "The session's NetSettings text."),
        spec("set_net_settings", "Partial NetSettings update (text or key fields). The session rebuilds at tick 0, because the links and the codec read the settings at the start."),
        spec("net_snapshot", "The session snapshot: case, settings, seed, tick, checksums, server bodies."),
        spec("net_restore", "Rebuild a net_snapshot (snapshot field), run to its tick, and compare every checksum."),
        spec("net_quit", "Stop serving and exit."),
    ]
}

struct Live {
    run: Run,
    session: Session,
    start: Mark,
}

impl Live {
    fn load(run: Run) -> Result<Self, String> {
        let session = Session::new(run.config()?)?;
        let start = mark(&session);
        Ok(Self {
            run,
            session,
            start,
        })
    }
}

fn serve(run: Run, port: u16) -> Result<(), String> {
    command::register(specs());
    let host = genos_mcp::Host::new(
        genos_scene::load_str(MCP_ROOM)?,
        genos_scene::Camera::new(0.0, 0.0, 0.0),
    );
    let _server = genos_mcp::Server::start_on(host, port)?;
    eprintln!("mcp http://127.0.0.1:{port}/mcp case={}", run.case);
    let mut live = Live::load(run)?;
    loop {
        for pending in command::take_wait(Duration::from_secs(1))? {
            let quit = pending.name == "net_quit";
            let result = handle(&mut live, &pending.name, &pending.args);
            command::reply(pending.id, result);
            if quit {
                return Ok(());
            }
        }
    }
}

fn handle(live: &mut Live, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "net_cases" => Ok(json::string(picker())),
        "net_load" => {
            let name = args
                .get("case")
                .and_then(Value::as_str)
                .ok_or("case is required")?;
            let mut run = Run::of(case(name)?);
            if let Some(n) = args.get("clients").and_then(Value::as_u64) {
                run.clients = u32::try_from(n).map_err(|e| e.to_string())?;
            }
            *live = Live::load(run)?;
            Ok(json::string(format!("loaded {name}")))
        }
        "net_reset" => {
            *live = Live::load(live.run.clone())?;
            Ok(json::string("reset"))
        }
        "net_step" => {
            let ticks = args.get("ticks").and_then(Value::as_u64).unwrap_or(60);
            live.session
                .run_ticks(u32::try_from(ticks).map_err(|e| e.to_string())?)?;
            Ok(json::int(i64::from(live.session.ticks())))
        }
        "net_metrics" => {
            let r = report(&live.run, &live.session, &live.start)?;
            live.start = mark(&live.session);
            Ok(r.metrics)
        }
        "net_dump" => {
            let index = args
                .get("index")
                .and_then(Value::as_u64)
                .ok_or("index is required")?;
            dump(
                &live.session,
                u32::try_from(index).map_err(|e| e.to_string())?,
            )
        }
        "get_net_settings" => Ok(json::string(live.run.settings.to_text())),
        "set_net_settings" => {
            let mut run = live.run.clone();
            if let Some(text) = args.get("text").and_then(Value::as_str) {
                for line in text.lines().filter(|l| !l.trim().is_empty()) {
                    let (k, v) = line.split_once('=').ok_or("text lines are key=value")?;
                    run.settings.set_key(k, v)?;
                }
            }
            if let Value::Object(pairs) = args {
                for (k, v) in pairs.iter().filter(|(k, _)| k != "text") {
                    let v = v.as_str().map_or_else(|| json::encode(v), str::to_string);
                    run.settings.set_key(k, &v)?;
                }
            }
            *live = Live::load(run)?;
            Ok(json::string(live.run.settings.to_text()))
        }
        "net_snapshot" => Ok(snapshot_value(&live.run, &live.session)),
        "net_restore" => {
            let snap = args.get("snapshot").ok_or("snapshot is required")?;
            let (run, session) = restore(snap)?;
            let start = mark(&session);
            *live = Live {
                run,
                session,
                start,
            };
            Ok(json::string("restore=match"))
        }
        "net_quit" => Ok(json::string("bye")),
        other => Err(format!("unknown command {other}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
