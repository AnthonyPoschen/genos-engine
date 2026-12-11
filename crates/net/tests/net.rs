//! Core networking steps N1 to N7 (and the byte budget of N9): each test
//! names the plan's step. `docs/systems/core-networking/plan.md`.

#![expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")]

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use genos_ecs::{SceneHandle, World};
use genos_net::channel::Endpoint;
use genos_net::interp;
use genos_net::link::{LinkConfig, MemLink, UdpEdge};
use genos_net::session::{Session, SessionConfig};
use genos_net::snapshot::{self, Candidate, EncodeParams, View, ViewEntry};
use genos_net::{NetBody, NetId, NetPos, NetSettings, NetVel, QuatQ, TickClock};

fn bodies_of(view: &View) -> Vec<(NetId, NetBody)> {
    view.iter().map(|(id, e)| (*id, e.body)).collect()
}

fn candidates(world: &World) -> Vec<Candidate> {
    let mut out = Vec::new();
    world.for_each::<NetBody>(|h, b| {
        out.push(Candidate {
            id: NetId::from(h),
            body: *b,
            written: world.tick_of::<NetBody>(h).unwrap(),
            priority: 0.0,
            must: false,
        });
    });
    out.sort_by_key(|c| c.id);
    out
}

/// N1.
#[test]
fn net_settings_round_trip() {
    let mut s = NetSettings::default();
    s.set_key("snapshot_bytes", "2400").unwrap();
    s.set_key("net.link_loss_pct", "2.5").unwrap();
    s.set_key("relay", "10.0.0.1:7777").unwrap();
    s.set_key("delta", "off").unwrap();
    let back = NetSettings::parse(&s.to_text()).unwrap();
    assert_eq!(back, s);
    assert_ne!(back, NetSettings::default());
    assert!(s.set_key("snapshot_every", "0").is_err());
    assert!(s.set_key("no_such_key", "1").is_err());
    assert_eq!(s.snapshot_every, 2, "a refused value leaves the old one");
    let short = "snapshot_every=2\n";
    assert!(NetSettings::parse(short).is_err(), "every key is required");
}

/// N2.
#[test]
fn ten_frames_of_25_ms_run_15_ticks() {
    let mut clock = TickClock::new(8);
    let ran: u32 = (0..10)
        .map(|_| clock.advance(Duration::from_millis(25)))
        .sum();
    assert_eq!(ran, 15);
    assert_eq!(clock.tick(), 15);
    // An odd frame length keeps its remainder: 7 frames of 1/70 s are 6 ticks.
    let mut odd = TickClock::new(8);
    let ran: u32 = (0..7)
        .map(|_| odd.advance(Duration::from_nanos(14_285_714)))
        .sum();
    assert_eq!(ran, 5, "6 ticks need 100 ms; 7 x 14.285714 ms is 99.99 ms");
    assert_eq!(odd.advance(Duration::from_nanos(10)), 1);
    // A frame of 1 s runs the cap and records the rest as behind.
    let mut slow = TickClock::new(8);
    assert_eq!(slow.advance(Duration::from_secs(1)), 8);
    assert_eq!(slow.ticks_behind(), 52);
}

/// N3.
#[test]
fn a_delta_against_the_baseline_restores_the_world() {
    let mut world = World::new();
    world.register::<NetBody>().unwrap();
    let mut handles: Vec<SceneHandle> = Vec::new();
    for i in 0..50 {
        let body = NetBody {
            pos: NetPos::snap([4_000.0 + f64::from(i) * 3.25, 1.5, -7_000.0 + f64::from(i)]),
            rot: QuatQ::from_yaw(f64::from(i) * 0.1),
            vel: NetVel::snap([1.0, 0.0, -0.5]),
            state: i,
        };
        handles.push(world.spawn_with(body).unwrap());
    }
    let params = |tick, baseline_tick, clock| EncodeParams {
        tick,
        baseline_tick,
        budget_bytes: 0,
        delta: true,
        clock,
    };
    let full = snapshot::encode(&params(2, None, world.clock()), None, &candidates(&world));
    let client0 = snapshot::decode(&full.payload, None).unwrap();
    assert_eq!(bodies_of(&client0.view), bodies_of(&full.view));
    assert_eq!(full.stats.full_form, 50);

    // Move five bodies, spawn one, despawn one.
    for h in handles.iter().take(5) {
        let mut b = world.get_mut::<NetBody>(*h).unwrap();
        b.pos.x += 6_554; // 0.1 m
        b.vel = NetVel::snap([6.0, 0.0, 0.0]);
    }
    world.despawn(handles[49]).unwrap();
    world
        .spawn_with(NetBody {
            pos: NetPos::snap([-12.0, 0.0, 33.0]),
            ..NetBody::default()
        })
        .unwrap();
    let delta = snapshot::encode(
        &params(4, Some(2), world.clock()),
        Some(&full.view),
        &candidates(&world),
    );
    let client1 = snapshot::decode(&delta.payload, Some(&client0.view)).unwrap();
    let truth: Vec<(NetId, NetBody)> = candidates(&world).iter().map(|c| (c.id, c.body)).collect();
    assert_eq!(
        bodies_of(&client1.view),
        truth,
        "client holds the server's bits"
    );
    assert_eq!(delta.stats.records, 7, "5 moved, 1 spawn, 1 despawn");
    assert_eq!(
        delta.stats.clean_skipped, 44,
        "the write tick skips still bodies"
    );
    assert!(
        delta.payload.len() * 8 < full.payload.len(),
        "delta {} bytes vs full {} bytes",
        delta.payload.len(),
        full.payload.len()
    );
}

/// N4.
#[test]
fn the_same_seed_drops_the_same_packets() {
    let config = LinkConfig {
        latency_ms: 50.0,
        jitter_ms: 10.0,
        loss_pct: 20.0,
        seed: 42,
    };
    let pattern = |config: LinkConfig| -> Vec<bool> {
        let mut link = MemLink::new(config);
        (0..1000u64)
            .map(|i| link.send(i * 1000, vec![0; 8]))
            .collect()
    };
    let a = pattern(config);
    assert_eq!(a, pattern(config));
    let other = pattern(LinkConfig { seed: 43, ..config });
    assert_ne!(a, other);
    let dropped = a.iter().filter(|kept| !**kept).count();
    assert!((150..250).contains(&dropped), "20 % of 1000, got {dropped}");
    let mut link = MemLink::new(LinkConfig {
        loss_pct: 0.0,
        ..config
    });
    link.send(0, vec![1]);
    assert!(
        link.receive(39_999).is_empty(),
        "50 ms less 10 ms jitter at least"
    );
    assert_eq!(
        link.receive(60_001).len(),
        1,
        "50 ms plus 10 ms jitter at most"
    );
}

/// N5.
#[test]
fn a_notice_arrives_once_under_20_percent_loss() {
    let config = LinkConfig {
        latency_ms: 30.0,
        jitter_ms: 5.0,
        loss_pct: 20.0,
        seed: 9,
    };
    let mut there = MemLink::new(config);
    // The first packet carries every notice. Losing it must not count as an ack.
    there.drop_next(1);
    let mut back = MemLink::new(LinkConfig { seed: 10, ..config });
    let mut a = Endpoint::new(3);
    let mut b = Endpoint::new(3);
    for i in 0..50u32 {
        a.notice(0, i.to_le_bytes().to_vec());
    }
    let mut got: Vec<u32> = Vec::new();
    for step in 0..600u64 {
        let now = step * 16_667;
        let d = a.build(now, &[]);
        there.send(now, d);
        for d in there.receive(now) {
            for n in b.receive(now, &d).unwrap().notices {
                got.push(u32::from_le_bytes(n.try_into().unwrap()));
            }
        }
        let d = b.build(now, &[]);
        back.send(now, d);
        for d in back.receive(now) {
            a.receive(now, &d).unwrap();
        }
    }
    assert_eq!(got, (0..50).collect::<Vec<u32>>(), "each once, in order");
    assert_eq!(a.unacked(600 * 16_667).0, 0, "every notice acknowledged");
    assert!(there.stats().dropped > 0);
}

fn lossy(latency: f64, jitter: f64, loss: f64) -> NetSettings {
    NetSettings {
        link_latency_ms: latency,
        link_jitter_ms: jitter,
        link_loss_pct: loss,
        ..NetSettings::default()
    }
}

/// N5: each packet carries the last 4 input frames, so one lost packet
/// loses no input.
#[test]
fn one_lost_packet_loses_no_input() {
    let run = |redundancy: u32| -> u64 {
        let mut settings = lossy(40.0, 0.0, 0.0);
        settings.input_redundancy = redundancy;
        let config = SessionConfig {
            settings,
            clients: 1,
            objects: 0,
            still: 0,
            ..SessionConfig::default()
        };
        let mut session = Session::new(config).unwrap();
        session.run_ticks(240).unwrap();
        let before = session.server().conn_stats(0).unwrap().input_missing;
        session.uplink(0).unwrap().drop_next(1);
        session.run_ticks(60).unwrap();
        session.server().conn_stats(0).unwrap().input_missing - before
    };
    assert_eq!(run(4), 0);
    assert!(
        run(1) > 0,
        "without redundancy the lost packet's inputs are missing"
    );
}

/// N6.
#[test]
fn owned_body_reconciles_after_a_dropped_input() {
    let config = SessionConfig {
        settings: lossy(50.0, 0.0, 0.0),
        clients: 1,
        objects: 2,
        still: 0,
        ..SessionConfig::default()
    };
    let mut session = Session::new(config).unwrap();
    session.run_ticks(300).unwrap();
    let steady = session.clients()[0].stats.rollbacks;
    // Lose 100 ticks of input: the server repeats the last input and the
    // body moves differently from the prediction (the bot turns every 90).
    session.uplink(0).unwrap().drop_next(50);
    session.run_ticks(100).unwrap();
    session.run_ticks(120).unwrap();
    let client = &session.clients()[0];
    assert!(
        client.stats.rollbacks > steady,
        "the prediction was restored"
    );
    let newest = client.newest().unwrap();
    let owned = client.owned().unwrap();
    let server = session.server().world_at(newest).unwrap()[&owned].body;
    assert_eq!(
        client.predicted_at(newest),
        Some(server),
        "after the replay the prediction holds the server's bits"
    );
    let matched_before = client.stats.matched;
    session.run_ticks(60).unwrap();
    let client = &session.clients()[0];
    assert!(
        client.stats.matched >= matched_before + 25,
        "later snapshots match"
    );
}

/// N7.
#[test]
fn a_remote_body_is_drawn_at_now_minus_6_ticks() {
    let id = NetId {
        index: 4,
        generation: 1,
    };
    let mut frames: VecDeque<(u32, View)> = VecDeque::new();
    for tick in (2..=20).step_by(2) {
        let body = NetBody {
            pos: NetPos {
                x: i64::from(tick) * 1000,
                y: 0,
                z: 0,
            },
            ..NetBody::default()
        };
        let mut view = View::new();
        view.insert(id, ViewEntry { body, clock: 0 });
        frames.push_back((tick, view));
    }
    let at = |now: u32| interp::sample(&frames, id, interp::render_tick(now, 0.0, 6)).unwrap();
    let on = at(20);
    assert_eq!(on.exact.unwrap().pos.x, 14_000, "now 20 draws tick 14");
    let between = at(21);
    assert!(between.exact.is_none());
    assert!(
        (between.pos[0] - 15_000.0 / 65_536.0).abs() < 1e-12,
        "tick 15 is between 14 and 16"
    );
    assert_eq!(between.span, 2);
    assert!(!at(25).held, "tick 19 still has a snapshot after it");
    assert!(at(27).held, "tick 21 is past the newest snapshot");
}

/// The exit test's `position_bit_mismatches == 0`, at 100 ms ± 20 ms and 2 % loss,
/// 4 km from the origin.
#[test]
fn every_client_holds_the_server_bits_under_loss() {
    let config = SessionConfig {
        settings: lossy(100.0, 20.0, 2.0),
        clients: 6,
        objects: 20,
        still: 10,
        origin_m: [4_000.0, 12.0, -6_000.0],
        ..SessionConfig::default()
    };
    let mut session = Session::new(config).unwrap();
    session.run_ticks(600).unwrap();
    for (c, client) in session.clients().iter().enumerate() {
        assert!(
            client.stats.snapshots > 200,
            "client {c} decoded {}",
            client.stats.snapshots
        );
        assert_eq!(client.stats.position_bit_mismatches, 0, "client {c}");
        assert_eq!(client.stats.checksum_mismatches, 0, "client {c}");
        let p99 = percentile(&client.stats.prediction_error_mm, 99);
        assert!(p99 <= 50.0, "client {c} p99 prediction error {p99} mm");
    }
}

fn percentile(values: &[f64], per_hundred: usize) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let at = v.len().saturating_sub(1) * per_hundred / 100;
    v.get(at).copied().unwrap_or(0.0)
}

/// N9 (byte budget part): the nearest, highest-priority records go first.
#[test]
fn a_full_budget_defers_far_records_first() {
    let mut base = View::new();
    let mut current = Vec::new();
    for i in 0..40u32 {
        let id = NetId {
            index: i,
            generation: 1,
        };
        let old = NetBody {
            pos: NetPos::snap([f64::from(i) * 10.0, 0.0, 0.0]),
            ..NetBody::default()
        };
        base.insert(
            id,
            ViewEntry {
                body: old,
                clock: 1,
            },
        );
        let mut new = old;
        new.pos.x += 30_000;
        new.vel = NetVel::snap([3.0, 0.0, 0.0]);
        current.push(Candidate {
            id,
            body: new,
            written: 5,
            priority: 1.0 / (1.0 + f64::from(i)),
            must: i == 39,
        });
    }
    let params = EncodeParams {
        tick: 10,
        baseline_tick: Some(8),
        budget_bytes: 120,
        delta: true,
        clock: 9,
    };
    let out = snapshot::encode(&params, Some(&base), &current);
    assert!(out.stats.deferred > 0);
    assert!(out.payload.len() <= 120 + 8, "{} bytes", out.payload.len());
    let written: Vec<u32> = out.written.iter().map(|id| id.index).collect();
    assert!(written.contains(&39), "the owned body is always written");
    let near = written.iter().filter(|i| **i < 39).max().copied().unwrap();
    let count = written.iter().filter(|i| **i < 39).count();
    assert_eq!(
        usize::try_from(near).unwrap() + 1,
        count,
        "a prefix of the nearest"
    );
    // A deferred body keeps its baseline value in the view.
    let deferred = NetId {
        index: 38,
        generation: 1,
    };
    assert_eq!(out.view[&deferred], base[&deferred]);
}

/// The UDP edge: one datagram crosses a loopback socket; another protocol
/// version is refused.
#[test]
fn a_datagram_crosses_a_loopback_socket() {
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = UdpEdge::bind(any).unwrap();
    let client = UdpEdge::bind(any).unwrap();
    let mut out = Endpoint::new(1);
    let mut inn = Endpoint::new(1);
    let d = out.build(0, b"hello");
    client.send(server.local_addr().unwrap(), &d).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut got = Vec::new();
    while got.is_empty() && Instant::now() < deadline {
        got = server.receive().unwrap();
    }
    let (from, bytes) = got.pop().unwrap();
    assert_eq!(from, client.local_addr().unwrap());
    assert_eq!(inn.receive(0, &bytes).unwrap().payload, b"hello");
    let mut wrong = bytes.clone();
    wrong[0] ^= 0xff;
    assert!(inn
        .receive(0, &wrong)
        .unwrap_err()
        .contains("protocol version"));
}
