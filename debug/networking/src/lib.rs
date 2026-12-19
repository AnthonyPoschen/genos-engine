//! `genos-net-view`: one server and N clients in one process over seeded
//! lossy links, with the probes of `docs/systems/core-networking/plan.md`.
//!
//! Headless, stats only. `--check` writes `metrics.json` under
//! `./genos-debug/networking/` unless `--out` names another directory.

#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

use std::fmt::Write as _;
use std::path::PathBuf;

use genos_json::{self as json, Value};
use genos_net::session::{Session, SessionConfig};
use genos_net::snapshot::{self, View};
use genos_net::{NetId, NetSettings};

/// One preset: the plan's bandwidth cases and a quick duel.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    /// Name on the command line and in MCP.
    pub name: &'static str,
    /// What it shows.
    pub summary: &'static str,
    /// Clients (each owns one walking body).
    pub clients: u32,
    /// Bodies that move every tick.
    pub objects: u32,
    /// Bodies that never move.
    pub still: u32,
    /// Area radius in metres.
    pub area_m: f64,
    /// `snapshot_bytes`; 0 removes the cap.
    pub snapshot_bytes: u32,
    /// Delta against the baseline.
    pub delta: bool,
    /// Gate: the largest per-client download in KB/s. 0 reports only.
    pub max_kb_s: f64,
}

/// The presets.
pub const CASES: [Case; 5] = [
    Case {
        name: "duel",
        summary: "2 clients, 4 moving bodies: a quick look",
        clients: 2,
        objects: 4,
        still: 4,
        area_m: 30.0,
        snapshot_bytes: 3600,
        delta: true,
        max_kb_s: 0.0,
    },
    Case {
        name: "spread",
        summary: "plan case: 16 players and 40 moving objects in interest (plus 200 still)",
        clients: 16,
        objects: 40,
        still: 200,
        area_m: 400.0,
        snapshot_bytes: 3600,
        delta: true,
        max_kb_s: 50.0,
    },
    Case {
        name: "battle",
        summary: "plan case: 100 players and 100 moving objects, snapshot_bytes 3600",
        clients: 100,
        objects: 100,
        still: 200,
        area_m: 120.0,
        snapshot_bytes: 3600,
        delta: true,
        max_kb_s: 112.0,
    },
    Case {
        name: "battle_nocap",
        summary: "plan case: the battle with no byte cap",
        clients: 100,
        objects: 100,
        still: 200,
        area_m: 120.0,
        snapshot_bytes: 0,
        delta: true,
        max_kb_s: 0.0,
    },
    Case {
        name: "battle_full",
        summary: "plan case: the battle with no delta (full form, still bit-packed), no cap",
        clients: 100,
        objects: 100,
        still: 200,
        area_m: 120.0,
        snapshot_bytes: 0,
        delta: false,
        max_kb_s: 0.0,
    },
];

/// The cases `--check` runs.
pub const CHECK_CASES: [&str; 5] = ["duel", "spread", "battle", "battle_nocap", "battle_full"];

/// Find a case by name.
///
/// # Errors
///
/// No case has that name.
pub fn case(name: &str) -> Result<Case, String> {
    CASES
        .iter()
        .find(|c| c.name == name)
        .copied()
        .ok_or_else(|| {
            let names: Vec<&str> = CASES.iter().map(|c| c.name).collect();
            format!("unknown case {name}; cases: {}", names.join(", "))
        })
}

/// The scene picker: every case and its summary.
#[must_use]
pub fn picker() -> String {
    CASES.iter().fold(String::new(), |mut out, c| {
        let _ = writeln!(out, "{:<13} {}", c.name, c.summary);
        out
    })
}

/// Session knobs a run takes on top of a case.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// The case.
    pub case: &'static str,
    /// Settings after the case and every `--set`.
    pub settings: NetSettings,
    /// Clients (the case's unless `--clients`).
    pub clients: u32,
    /// Seconds before the measured window.
    pub warmup_s: u32,
    /// Seconds measured.
    pub seconds: u32,
    /// Seed of the bots and object paths.
    pub seed: u64,
    /// Turn restore and replay off (knock-out: the check must fail).
    pub knockout_replay: bool,
}

impl Run {
    /// A run of `case` with the plan's link: 100 ms ± 20 ms and 2 % loss.
    #[must_use]
    pub fn of(case: Case) -> Self {
        let settings = NetSettings {
            snapshot_bytes: case.snapshot_bytes,
            delta: case.delta,
            link_latency_ms: 100.0,
            link_jitter_ms: 20.0,
            link_loss_pct: 2.0,
            ..NetSettings::default()
        };
        Self {
            case: case.name,
            settings,
            clients: case.clients,
            warmup_s: 2,
            seconds: 10,
            seed: 7,
            knockout_replay: false,
        }
    }

    /// The session configuration.
    ///
    /// # Errors
    ///
    /// The case name is unknown.
    pub fn config(&self) -> Result<SessionConfig, String> {
        let c = case(self.case)?;
        Ok(SessionConfig {
            settings: self.settings.clone(),
            clients: self.clients,
            objects: c.objects,
            still: c.still,
            seed: self.seed,
            area_m: c.area_m,
            origin_m: [3_000.0, 40.0, -5_000.0],
            replay: !self.knockout_replay,
        })
    }
}

/// Counters at the start of the measured window.
#[derive(Clone, Debug, Default)]
pub struct Mark {
    tick: u32,
    down: Vec<u64>,
    up: Vec<u64>,
    errors: Vec<usize>,
    rollbacks: u64,
    replayed: u64,
    tick_ms: usize,
    snapshots: usize,
    full_form: u64,
    deferred: u64,
    missing: u64,
    late: u64,
    sent: u64,
    dropped: u64,
}

/// Take the counters now.
#[must_use]
pub fn mark(session: &Session) -> Mark {
    let server = session.server();
    let n = session.clients().len();
    let mut m = Mark {
        tick: session.ticks(),
        tick_ms: server.stats.tick_ms.len(),
        snapshots: server.stats.snapshot_wire.len(),
        full_form: server.stats.full_form_records,
        deferred: server.stats.records_deferred,
        ..Mark::default()
    };
    for c in 0..n {
        let s = server.conn_stats(c).unwrap_or_default();
        m.down.push(s.bytes_down);
        m.up.push(s.bytes_up);
        m.missing += s.input_missing;
        m.late += s.input_late;
        if let Some((down, up)) = session.link_stats(c) {
            m.sent += down.sent + up.sent;
            m.dropped += down.dropped + up.dropped;
        }
    }
    for client in session.clients() {
        m.errors.push(client.stats.prediction_error_mm.len());
        m.rollbacks += client.stats.rollbacks;
        m.replayed += client.stats.replayed_ticks;
    }
    m
}

/// The value at fraction `per_hundred` of the sorted values.
#[must_use]
pub fn percentile(values: &[f64], per_hundred: usize) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let at = v.len().saturating_sub(1) * per_hundred / 100;
    v.get(at).copied().unwrap_or(0.0)
}

fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / count(values.len())
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn big(n: u64) -> f64 {
    genos_net::i64_to_f64(i64::try_from(n).unwrap_or(i64::MAX))
}

fn num(v: f64) -> Value {
    json::float((v * 1000.0).round() / 1000.0)
}

fn uint(v: u64) -> Value {
    json::int(i64::try_from(v).unwrap_or(i64::MAX))
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// One run's probes and the gates it failed.
#[derive(Clone, Debug)]
pub struct Report {
    /// The probes, as JSON.
    pub metrics: Value,
    /// Failed gates, empty when the run passed.
    pub failures: Vec<String>,
    /// Per-client download, mean KB/s.
    pub kb_s_down_mean: f64,
    /// Per-client download, largest KB/s.
    pub kb_s_down_max: f64,
}

/// Run `run` and read the probes over the measured window.
///
/// # Errors
///
/// The session cannot be built or loses a body.
pub fn execute(run: &Run) -> Result<(Session, Report), String> {
    let mut session = Session::new(run.config()?)?;
    session.run_ticks(run.warmup_s * genos_net::SIM_HZ)?;
    let start = mark(&session);
    session.run_ticks(run.seconds * genos_net::SIM_HZ)?;
    let report = report(run, &session, &start)?;
    Ok((session, report))
}

/// Read the probes since `start`.
///
/// # Errors
///
/// The case name is unknown.
#[expect(clippy::too_many_lines, reason = "one flat list of probes")]
pub fn report(run: &Run, session: &Session, start: &Mark) -> Result<Report, String> {
    let preset = case(run.case)?;
    let server = session.server();
    let end = mark(session);
    let ticks = end.tick - start.tick;
    let seconds = f64::from(ticks) / f64::from(genos_net::SIM_HZ);
    let mut down = Vec::new();
    let mut up = Vec::new();
    let mut errors = Vec::new();
    let mut mismatches = 0u64;
    let mut checksum_bad = 0u64;
    let mut unacked = 0usize;
    let mut oldest = 0.0f64;
    let mut converged = 0u32;
    let mut held = 0u64;
    let mut samples = 0u64;
    let mut delay = 0.0;
    let mut dropped_snapshots = 0u64;
    let mut rtt = Vec::new();
    let mut jitter = Vec::new();
    let mut age = Vec::new();
    for (i, client) in session.clients().iter().enumerate() {
        let bytes_down =
            end.down.get(i).copied().unwrap_or(0) - start.down.get(i).copied().unwrap_or(0);
        let bytes_up = end.up.get(i).copied().unwrap_or(0) - start.up.get(i).copied().unwrap_or(0);
        down.push(big(bytes_down) / seconds / 1000.0);
        up.push(big(bytes_up) / seconds / 1000.0);
        let from = start.errors.get(i).copied().unwrap_or(0);
        errors.extend_from_slice(client.stats.prediction_error_mm.get(from..).unwrap_or(&[]));
        mismatches += client.stats.position_bit_mismatches;
        checksum_bad += client.stats.checksum_mismatches;
        let (n, a) = server.notices_unacked(i, session.now_us());
        unacked += n;
        oldest = oldest.max(a);
        let owned = client.owned();
        let newest = client.newest();
        if let (Some(id), Some(t)) = (owned, newest) {
            let truth = server.world_at(t).and_then(|v| v.get(&id)).map(|e| e.body);
            if truth.is_some() && client.predicted_at(t) == truth {
                converged += 1;
            }
        }
        held += client.stats.interp_held;
        samples += client.stats.interp_samples;
        delay += client.stats.render_delay_sum;
        dropped_snapshots += client.stats.snapshots_dropped;
        rtt.push(client.rtt_ms());
        jitter.push(client.jitter_ms());
        let s = server.conn_stats(i).unwrap_or_default();
        if s.snapshots > s.full_snapshots {
            age.push(big(s.baseline_age_sum) / big(s.snapshots - s.full_snapshots));
        }
    }
    let wire: Vec<f64> = server.stats.snapshot_wire[start.snapshots..]
        .iter()
        .map(|b| f64::from(*b))
        .collect();
    let payload: Vec<f64> = server.stats.snapshot_payload[start.snapshots..]
        .iter()
        .map(|b| f64::from(*b))
        .collect();
    let records: Vec<f64> = server.stats.records[start.snapshots..]
        .iter()
        .map(|b| f64::from(*b))
        .collect();
    let bytes_per_record: Vec<f64> = server
        .stats
        .bits_per_record
        .iter()
        .rev()
        .take(wire.len())
        .map(|b| b / 8.0)
        .collect();
    let tick_ms = &server.stats.tick_ms[start.tick_ms..];
    let rollbacks = end.rollbacks - start.rollbacks;
    let clients = u32::try_from(session.clients().len()).unwrap_or(0);
    let kb_s_down_mean = mean(&down);
    let kb_s_down_max = down.iter().copied().fold(0.0, f64::max);
    let p99_error = percentile(&errors, 99);
    let mut failures = Vec::new();
    if mismatches > 0 {
        failures.push(format!("position_bit_mismatches {mismatches}, want 0"));
    }
    if checksum_bad > 0 {
        failures.push(format!(
            "replicated_checksum mismatches {checksum_bad}, want 0"
        ));
    }
    if p99_error > 50.0 {
        failures.push(format!(
            "prediction_error_mm p99 {p99_error:.1}, want <= 50"
        ));
    }
    if converged != clients {
        failures.push(format!(
            "owned bodies on the server bits {converged} of {clients}"
        ));
    }
    if unacked > 0 && oldest > 1000.0 {
        failures.push(format!("{unacked} notices unacked, oldest {oldest:.0} ms"));
    }
    if preset.max_kb_s > 0.0 && kb_s_down_max > preset.max_kb_s {
        failures.push(format!(
            "per-client download {kb_s_down_max:.1} KB/s, want <= {}",
            preset.max_kb_s
        ));
    }
    let sent = end.sent - start.sent;
    let loss = if sent == 0 {
        0.0
    } else {
        big(end.dropped - start.dropped) * 100.0 / big(sent)
    };
    let metrics = obj(vec![
        ("case", json::string(run.case)),
        ("clients", json::int(i64::from(clients))),
        (
            "entities",
            uint(u64::try_from(server.bodies().len()).unwrap_or(0)),
        ),
        ("seconds", num(seconds)),
        ("settings", json::string(run.settings.to_text())),
        ("knockout_replay", json::bool(run.knockout_replay)),
        ("kb_s_down_mean", num(kb_s_down_mean)),
        ("kb_s_down_max", num(kb_s_down_max)),
        ("kbps_down_mean", num(kb_s_down_mean * 8.0)),
        ("kb_s_up_mean", num(mean(&up))),
        (
            "server_up_mbit_s",
            num(mean(&down) * f64::from(clients) * 8.0 / 1000.0),
        ),
        ("bytes_per_snapshot_mean", num(mean(&wire))),
        ("bytes_per_snapshot_p99", num(percentile(&wire, 99))),
        ("payload_per_snapshot_mean", num(mean(&payload))),
        ("records_per_snapshot_mean", num(mean(&records))),
        ("bytes_per_record_mean", num(mean(&bytes_per_record))),
        (
            "bytes_per_record_p99",
            num(percentile(&bytes_per_record, 99)),
        ),
        ("full_form_records", uint(end.full_form - start.full_form)),
        ("records_deferred", uint(end.deferred - start.deferred)),
        ("baseline_age_snapshots", num(mean(&age))),
        ("prediction_error_mm_p50", num(percentile(&errors, 50))),
        ("prediction_error_mm_p99", num(p99_error)),
        ("rollbacks", uint(rollbacks)),
        ("replayed_ticks", uint(end.replayed - start.replayed)),
        ("owned_converged", json::int(i64::from(converged))),
        ("position_bit_mismatches", uint(mismatches)),
        ("replicated_checksum_mismatches", uint(checksum_bad)),
        (
            "replicated_checksum",
            json::string(format!("{:016x}", session.server_checksum())),
        ),
        ("input_missing", uint(end.missing - start.missing)),
        ("input_late", uint(end.late - start.late)),
        ("notices_unacked", uint(u64::try_from(unacked).unwrap_or(0))),
        ("notice_oldest_ms", num(oldest)),
        ("snapshots_dropped", uint(dropped_snapshots)),
        (
            "encode_threads",
            uint(u64::try_from(server.stats.encode_threads).unwrap_or(0)),
        ),
        ("tick_ms_p50", num(percentile(tick_ms, 50))),
        ("tick_ms_p99", num(percentile(tick_ms, 99))),
        ("ticks_behind", uint(session.ticks_behind())),
        ("rtt_ms", num(mean(&rtt))),
        ("jitter_ms", num(mean(&jitter))),
        ("loss_pct", num(loss)),
        ("relayed", json::bool(false)),
        (
            "interp_held_pct",
            num(if samples == 0 {
                0.0
            } else {
                big(held) * 100.0 / big(samples)
            }),
        ),
        (
            "render_delay_ticks",
            num(if samples == 0 {
                0.0
            } else {
                delay / big(samples)
            }),
        ),
        (
            "failures",
            json::array(failures.iter().map(json::string).collect()),
        ),
    ]);
    Ok(Report {
        metrics,
        failures,
        kb_s_down_mean,
        kb_s_down_max,
    })
}

fn body_value(body: &genos_net::NetBody) -> Value {
    let p = body.pos.to_f64();
    let v = body.vel.to_f64();
    obj(vec![
        (
            "pos_grid",
            json::array(vec![
                json::int(body.pos.x),
                json::int(body.pos.y),
                json::int(body.pos.z),
            ]),
        ),
        (
            "pos_m",
            json::array(p.iter().map(|x| json::float(*x)).collect()),
        ),
        (
            "vel_m_s",
            json::array(v.iter().map(|x| json::float(*x)).collect()),
        ),
        ("rot_largest", json::int(i64::from(body.rot.largest))),
        (
            "rot_rest",
            json::array(
                body.rot
                    .rest
                    .iter()
                    .map(|r| json::int(i64::from(*r)))
                    .collect(),
            ),
        ),
        ("state", json::int(i64::from(body.state))),
    ])
}

/// `net_dump`: one body on the server and on every client.
///
/// # Errors
///
/// No body has that index.
pub fn dump(session: &Session, index: u32) -> Result<Value, String> {
    let (id, body) = session
        .server()
        .bodies()
        .into_iter()
        .find(|(id, _)| id.index == index)
        .ok_or_else(|| format!("no body with index {index}"))?;
    let interp_ticks = session.config().settings.interp_ticks;
    let clients: Vec<Value> = session
        .clients()
        .iter()
        .enumerate()
        .map(|(c, client)| {
            let newest = client.newest().unwrap_or(0);
            let held = client
                .newest_view()
                .and_then(|v| v.get(&id))
                .map(|e| e.body);
            let truth = session
                .server()
                .world_at(newest)
                .and_then(|v| v.get(&id))
                .map(|e| e.body);
            let sample = client.sample(id, interp_ticks);
            obj(vec![
                ("client", json::int(i64::try_from(c).unwrap_or(0))),
                ("owned", json::bool(client.owned() == Some(id))),
                ("newest_snapshot", json::int(i64::from(newest))),
                ("held", held.map_or(Value::Null, |b| body_value(&b))),
                (
                    "bits_equal_server_at_newest",
                    json::bool(held.is_some() && held == truth),
                ),
                (
                    "drawn_m",
                    sample.map_or(Value::Null, |s| {
                        json::array(s.pos.iter().map(|x| json::float(*x)).collect())
                    }),
                ),
                (
                    "predicted",
                    if client.owned() == Some(id) {
                        client.predicted().map_or(Value::Null, |b| body_value(&b))
                    } else {
                        Value::Null
                    },
                ),
            ])
        })
        .collect();
    Ok(obj(vec![
        ("net_id", json::string(id.to_string())),
        ("server_tick", json::int(i64::from(session.server().tick()))),
        ("server", body_value(&body)),
        ("clients", json::array(clients)),
    ]))
}

fn view_checksum(view: Option<&View>) -> String {
    view.map_or_else(String::new, |v| format!("{:016x}", snapshot::checksum(v)))
}

/// `net_snapshot`: the run, the tick, and checksums of every peer.
#[must_use]
pub fn snapshot_value(run: &Run, session: &Session) -> Value {
    let clients: Vec<Value> = session
        .clients()
        .iter()
        .map(|c| {
            obj(vec![
                (
                    "owned",
                    json::string(
                        c.owned()
                            .map_or_else(String::new, |id: NetId| id.to_string()),
                    ),
                ),
                ("newest", json::int(i64::from(c.newest().unwrap_or(0)))),
                (
                    "view_checksum",
                    json::string(view_checksum(c.newest_view())),
                ),
            ])
        })
        .collect();
    let bodies: Vec<Value> = session
        .server()
        .bodies()
        .iter()
        .map(|(id, b)| {
            obj(vec![
                ("id", json::string(id.to_string())),
                ("body", body_value(b)),
            ])
        })
        .collect();
    obj(vec![
        ("case", json::string(run.case)),
        ("settings", json::string(run.settings.to_text())),
        ("clients", json::int(i64::from(run.clients))),
        ("seed", uint(run.seed)),
        ("knockout_replay", json::bool(run.knockout_replay)),
        ("ticks", json::int(i64::from(session.ticks()))),
        (
            "server_checksum",
            json::string(format!("{:016x}", session.server_checksum())),
        ),
        ("peers", json::array(clients)),
        ("server_bodies", json::array(bodies)),
    ])
}

/// `net_restore`: rebuild the run from a snapshot, run to its tick, and
/// compare every checksum. Same configuration, same bits.
///
/// # Errors
///
/// A missing field, or a checksum that differs.
pub fn restore(value: &Value) -> Result<(Run, Session), String> {
    let field = |k: &str| value.get(k).ok_or_else(|| format!("snapshot has no {k}"));
    let name = field("case")?.as_str().ok_or("case is text")?;
    let mut run = Run::of(case(name)?);
    run.settings = NetSettings::parse(field("settings")?.as_str().ok_or("settings is text")?)?;
    run.clients =
        u32::try_from(field("clients")?.as_u64().ok_or("clients")?).map_err(|e| e.to_string())?;
    run.seed = field("seed")?.as_u64().ok_or("seed")?;
    run.knockout_replay = field("knockout_replay")?.as_bool().unwrap_or(false);
    let ticks =
        u32::try_from(field("ticks")?.as_u64().ok_or("ticks")?).map_err(|e| e.to_string())?;
    let mut session = Session::new(run.config()?)?;
    session.run_ticks(ticks)?;
    let again = snapshot_value(&run, &session);
    for key in ["server_checksum", "peers"] {
        if again.get(key) != value.get(key) {
            return Err(format!("restore diverged: {key} differs"));
        }
    }
    Ok((run, session))
}

/// Run the cases and write `metrics.json`. Returns the summary text.
///
/// # Errors
///
/// A gate failed, or the file cannot be written.
pub fn check(base: &Run, names: &[&str], out: &std::path::Path) -> Result<String, String> {
    let mut all = Vec::new();
    let mut text = String::new();
    let mut failed = Vec::new();
    for name in names {
        let mut run = Run::of(case(name)?);
        run.knockout_replay = base.knockout_replay;
        run.seconds = base.seconds;
        run.warmup_s = base.warmup_s;
        run.seed = base.seed;
        let (_, report) = execute(&run)?;
        let m = &report.metrics;
        let get = |k: &str| m.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let _ = writeln!(
            text,
            "{name:<13} {} clients  down {:.1} KB/s mean {:.1} max  up {:.2} KB/s  snapshot {:.0} B  record {:.1} B  pred p99 {:.2} mm  rollbacks {}  mismatches {}  tick p99 {:.2} ms  {}",
            get("clients"),
            report.kb_s_down_mean,
            report.kb_s_down_max,
            get("kb_s_up_mean"),
            get("bytes_per_snapshot_mean"),
            get("bytes_per_record_mean"),
            get("prediction_error_mm_p99"),
            get("rollbacks"),
            get("position_bit_mismatches"),
            get("tick_ms_p99"),
            if report.failures.is_empty() {
                "PASS".to_string()
            } else {
                format!("FAIL: {}", report.failures.join("; "))
            },
        );
        if !report.failures.is_empty() {
            failed.push((*name).to_string());
        }
        all.push(report.metrics);
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join("metrics.json");
    let doc = obj(vec![
        ("passed", json::bool(failed.is_empty())),
        ("cases", json::array(all)),
    ]);
    std::fs::write(&path, json::encode(&doc)).map_err(|e| format!("{}: {e}", path.display()))?;
    let _ = writeln!(text, "metrics {}", path.display());
    if failed.is_empty() {
        Ok(text)
    } else {
        Err(format!("{text}check failed: {}", failed.join(", ")))
    }
}

/// The default output directory.
#[must_use]
pub fn default_out() -> PathBuf {
    PathBuf::from("genos-debug").join("networking")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_restores_to_the_same_bits() {
        let mut run = Run::of(case("duel").unwrap());
        run.seconds = 1;
        let (session, _) = execute(&run).unwrap();
        let snap = snapshot_value(&run, &session);
        let text = json::encode(&snap);
        let (_, again) = restore(&json::parse(&text).unwrap()).unwrap();
        assert_eq!(again.server_checksum(), session.server_checksum());
    }

    #[test]
    fn the_duel_passes_and_a_knocked_out_replay_fails() {
        let mut run = Run::of(case("duel").unwrap());
        run.settings.link_loss_pct = 10.0;
        run.seconds = 4;
        let (_, report) = execute(&run).unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        run.knockout_replay = true;
        let (_, report) = execute(&run).unwrap();
        assert!(
            !report.failures.is_empty(),
            "the knock-out must fail the check"
        );
    }
}
