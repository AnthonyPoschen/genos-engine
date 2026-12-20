//! 2 lines of moving bodies along one front. Datagrams pass directly between
//! clients and server so the check isolates replication and replay costs.

use std::collections::BTreeMap;
use std::time::Instant;

use genos_net::replay::ReplayReader;
use genos_net::server::{client::Client, Action, Scope, Server};
use genos_net::{InputFrame, NetBody, NetId, NetPos, NetSettings, INTERP_TICKS, SNAPSHOT_EVERY};

const PLAYERS: u32 = 256;
const TOTAL: u32 = PLAYERS + 512;
const STEP: i64 = 4096;

fn id(index: u32) -> NetId {
    NetId {
        index,
        generation: 1,
    }
}

fn position(index: u32, tick: u32) -> NetPos {
    let mut pos = NetPos::snap([
        2. * f64::from(index % 64),
        0.,
        2. * f64::from(index / 64) + if index < PLAYERS { 0. } else { 32. },
    ]);
    let offset = STEP * i64::from(tick);
    pos.x += if index < PLAYERS { offset } else { -offset };
    pos
}

fn event() -> Action {
    Action {
        scope: Scope::Global,
        tick: 1,
        actor: id(0),
        sequence: 1,
        kind: 7,
        data: vec![1, 2, 3],
    }
}

fn private_event() -> Action {
    Action {
        scope: Scope::Owner,
        sequence: 2,
        kind: 8,
        ..event()
    }
}

fn check_replay(bytes: &[u8], ticks: u32) -> Result<(), String> {
    let mut reader = ReplayReader::new(bytes)?;
    for tick in 1..=ticks {
        let frame = reader.next_frame()?.ok_or("early replay EOF")?;
        let expected = if tick == 1 {
            vec![event(), private_event()]
        } else {
            vec![]
        };
        if frame.tick != tick
            || frame.actions != expected
            || u32::try_from(frame.world.len()) != Ok(TOTAL)
        {
            return Err(format!("replay frame mismatch at tick {tick}"));
        }
        for (index, (entity, body)) in (0..TOTAL).zip(frame.world) {
            if entity != id(index) || body.pos != position(index, tick) {
                return Err(format!("replay mismatch for {entity} at tick {tick}"));
            }
        }
    }
    if reader.next_frame()?.is_some() {
        return Err("extra replay frame".into());
    }
    Ok(())
}

#[derive(Default)]
struct Ages {
    samples: BTreeMap<u32, u64>,
    starved: u64,
}

impl Ages {
    fn observe(&mut self, client: &Client, tick: u32, last: u32) -> Result<(), String> {
        let (at, view) = client.view().ok_or("no snapshot")?;
        if at != tick || u32::try_from(view.len()) != Ok(TOTAL) {
            return Err(format!(
                "incomplete view at tick {tick}: {at}, {} bodies",
                view.len()
            ));
        }
        for (index, (&entity, entry)) in (0..TOTAL).zip(view) {
            let delta = entry.body.pos.x.abs_diff(position(index, 0).x);
            let seen = u32::try_from(delta / STEP.unsigned_abs()).map_err(|e| e.to_string())?;
            if seen > tick
                || seen < SNAPSHOT_EVERY
                || entity != id(index)
                || entry.body.pos != position(index, seen)
            {
                return Err(format!("invalid position for {entity} at tick {tick}"));
            }
            *self.samples.entry(tick - seen).or_default() += 1;
            if tick == last && last > SNAPSHOT_EVERY && seen == SNAPSHOT_EVERY {
                self.starved += 1;
            }
        }
        Ok(())
    }

    fn report(&self) {
        let total: u64 = self.samples.values().sum();
        let mut count = 0;
        let p99 = self
            .samples
            .iter()
            .find_map(|(&age, &n)| {
                count += n;
                (count * 100 >= total * 99).then_some(age)
            })
            .unwrap_or_default();
        let max = self.samples.keys().next_back().copied().unwrap_or_default();
        let stale: u64 = self
            .samples
            .range((INTERP_TICKS + 1)..)
            .map(|(_, n)| n)
            .sum();
        println!("samples={total} age_p99_ticks={p99} age_max_ticks={max} stale_over_{INTERP_TICKS}_ticks={stale} starved_pairs={}", self.starved);
    }
}

fn run(ticks: u32) -> Result<(), String> {
    let settings = NetSettings {
        max_players: PLAYERS,
        ..NetSettings::default()
    };
    let mut replay = Vec::new();
    let mut server = Server::new(settings, &mut replay)?;
    let mut clients = BTreeMap::new();
    for index in 0..TOTAL {
        server.insert(
            id(index),
            NetBody {
                pos: position(index, 0),
                ..NetBody::default()
            },
        )?;
        if index < PLAYERS {
            let connection = server.connect(id(index))?;
            clients.insert(connection, Client::new(connection));
        }
    }
    for message in [event(), private_event()] {
        server.publish(message.actor, message.scope, message.kind, message.data)?;
    }
    let mut ages = Ages::default();
    let mut times = Vec::new();
    let mut upload = 0;
    for tick in 1..=ticks {
        let input = InputFrame {
            tick,
            sequence: tick,
            aim_tick: tick - 1,
            move_x: 127,
            ..InputFrame::default()
        };
        for (&connection, client) in &mut clients {
            let packet = client.send(server.now_us(), Some(input));
            upload += packet.len();
            server.receive(connection, &packet)?;
        }
        let inputs = server.take_inputs();
        if inputs.len() != clients.len() {
            return Err(format!("missing input at tick {tick}"));
        }
        for (_, owner, received) in inputs {
            if received != input {
                return Err(format!("invalid input at tick {tick}"));
            }
            server.body_mut(owner).ok_or("lost player")?.pos.x +=
                i64::from(received.move_x) * STEP / 127;
        }
        for index in PLAYERS..TOTAL {
            server.body_mut(id(index)).ok_or("lost defender")?.pos.x -= STEP;
        }
        let start = Instant::now();
        let packets = server.step()?;
        times.push(start.elapsed());
        for (connection, parts) in packets {
            let client = clients.get_mut(&connection).ok_or("unknown recipient")?;
            for part in parts {
                client.receive(server.now_us(), &part)?;
            }
        }
        if tick.is_multiple_of(SNAPSHOT_EVERY) {
            for client in clients.values() {
                ages.observe(client, tick, ticks - ticks % SNAPSHOT_EVERY)?;
            }
        }
    }
    server.flush()?;
    for (&connection, client) in &mut clients {
        let owner = server.owner(connection).ok_or("missing owner")?;
        let mut expected = vec![event()];
        if owner == id(0) {
            expected.push(private_event());
        }
        if client.take_actions() != expected {
            return Err(format!("disconnected or missed broadcast: {connection:?}"));
        }
    }
    let stats = server.stats;
    drop(server);
    check_replay(&replay, ticks)?;
    times.sort_unstable();
    let p99 = times[(times.len() * 99).div_ceil(100) - 1].as_secs_f64() * 1000.;
    println!("ticks={ticks} connected={} defenders={} broadcast_receivers={} replay_frames={ticks} replay_bytes={}", clients.len(), TOTAL-PLAYERS, clients.len(), replay.len());
    println!("step_p99_ms={p99:.3} encoders={} snapshots={} deferred={} server_bytes={} client_bytes={upload}", stats.encoders, stats.snapshots, stats.deferred, stats.bytes);
    ages.report();
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut ticks = 120;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("town [--ticks N]\n  --ticks N   Simulate 2 to 3600 ticks (default 120).\n  --help      Show this help.\nMeasures Server::step including in-memory replay. Age samples cover all bodies on snapshot ticks. Starved pairs never advanced beyond the first snapshot.");
                return Ok(());
            }
            "--ticks" => {
                ticks = args
                    .next()
                    .ok_or("missing tick count")?
                    .parse()
                    .map_err(|_| "invalid tick count")?;
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    if !(2..=3600).contains(&ticks) {
        return Err("expected 2 to 3600 ticks".into());
    }
    run(ticks)
}
