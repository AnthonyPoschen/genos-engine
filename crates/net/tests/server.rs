use genos_math::Vec3;
use genos_net::{
    replay::ReplayReader,
    server::{client::Client, Scope, Server},
    ConnectionId, NetBody, NetId, NetPos, NetSettings, SIM_HZ,
};
use genos_physics::Body;

const fn id(index: u32) -> NetId {
    NetId {
        index,
        generation: 1,
    }
}
fn at(x: f64) -> NetBody {
    NetBody {
        pos: NetPos::snap([x, 0., 0.]),
        ..NetBody::default()
    }
}

fn deliver<W: std::io::Write>(
    server: &mut Server<W>,
    peers: &mut [(ConnectionId, Client)],
) -> Result<(), String> {
    for (conn, parts) in server.step()? {
        let (_, client) = peers
            .iter_mut()
            .find(|(c, _)| *c == conn)
            .ok_or("unexpected peer")?;
        for part in parts.into_iter().rev() {
            client.receive(server.now_us(), &part)?;
        }
        server.receive(conn, &client.send(server.now_us(), None))?;
    }
    Ok(())
}

#[test]
fn a_budgeted_connection_rotates_updates_even_with_constant_nearby_motion() -> Result<(), String> {
    let mut host = Server::new(
        NetSettings {
            snapshot_bytes: 48,
            snapshot_every: 1,
            ..NetSettings::default()
        },
        std::io::sink(),
    )?;
    for n in 0..24 {
        host.insert(id(n), at(f64::from(n) * 4.))?;
    }
    let conn = host.connect(id(0))?;
    let mut peers = [(conn, Client::new(conn))];
    let mut oldest = 0;
    for tick in 1..120 {
        for n in 0..24 {
            host.body_mut(id(n)).ok_or("missing body")?.state = tick;
        }
        deliver(&mut host, &mut peers)?;
        let (_, view) = peers[0].1.view().ok_or("missing view")?;
        assert_eq!(view[&id(0)].body.state, tick);
        oldest = oldest.max(tick - view[&id(23)].body.state);
    }
    assert!(host.stats.deferred > 0);
    assert!(oldest < 40, "far object missed {oldest} ticks");
    Ok(())
}

#[test]
fn scope_controls_delivery_and_only_configuration_follows_object_into_view() -> Result<(), String> {
    let settings = NetSettings {
        snapshot_every: 1,
        interest_radius_m: 50.,
        relevancy_hold_ticks: 0,
        ..NetSettings::default()
    };
    let mut host = Server::new(settings, std::io::sink())?;
    for (i, x) in [(1, 0.), (2, 300.), (3, 5.), (4, 1.)] {
        host.insert(id(i), at(x))?;
    }
    let a = host.connect(id(1))?;
    let b = host.connect(id(2))?;
    let mut peers = vec![(a, Client::new(a)), (b, Client::new(b))];
    host.publish(id(3), Scope::Global, 1, vec![9])?;
    host.publish(id(1), Scope::Owner, 5, vec![42])?;
    host.publish(
        id(3),
        Scope::Regional {
            center: at(300.).pos,
            radius_m: 10,
        },
        2,
        vec![],
    )?;
    host.publish(id(3), Scope::Object, 3, vec![7])?;
    host.publish(id(3), Scope::Configuration, 4, vec![1])?;
    deliver(&mut host, &mut peers)?;
    let kinds = |c: &mut Client| c.take_actions().iter().map(|a| a.kind).collect::<Vec<_>>();
    assert_eq!(kinds(&mut peers[0].1), [1, 5, 3, 4]);
    assert_eq!(kinds(&mut peers[1].1), [1, 2]);
    host.publish(id(3), Scope::Configuration, 4, vec![2])?;
    deliver(&mut host, &mut peers)?;
    assert_eq!(kinds(&mut peers[1].1), Vec::<u16>::new());
    host.body_mut(id(2)).ok_or("missing guest")?.pos = at(3.).pos;
    let late = host.connect(id(4))?;
    peers.push((late, Client::new(late)));
    deliver(&mut host, &mut peers)?;
    for (_, client) in &mut peers[1..] {
        let actions = client.take_actions();
        assert_eq!(actions.len(), 1);
        assert_eq!(
            (
                actions[0].actor,
                actions[0].kind,
                actions[0].data.as_slice()
            ),
            (id(3), 4, &[2][..])
        );
    }
    host.remove(id(3));
    deliver(&mut host, &mut peers)?;
    for (_, c) in &peers {
        assert!(!c.view().ok_or("no view")?.1.contains_key(&id(3)));
    }
    Ok(())
}

#[test]
fn lost_event_retries_once_and_playback_matches_the_falling_body() -> Result<(), String> {
    let mut log = Vec::new();
    let mut host = Server::new(NetSettings::default(), &mut log)?;
    host.insert(id(1), at(0.))?;
    host.insert(id(2), at(0.))?;
    host.physics.world_mut().insert(Body::plane(Vec3::Y, 0.));
    let index = host
        .physics
        .world_mut()
        .insert(Body::sphere(Vec3::Y * 2., 1., 0.5));
    host.physics.bind(id(2), index)?;
    let conn = host.connect(id(1))?;
    let mut peers = [(conn, Client::new(conn))];
    peers[0].1.queue_action(0, 7, vec![0, 255])?;
    let packet = peers[0].1.send(0, None);
    host.receive(conn, &packet)?;
    host.receive(conn, &packet)?;
    let requests = host.take_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].owner, id(1));
    assert_eq!(requests[0].data, [0, 255]);
    host.publish(id(2), Scope::Object, 8, vec![42])?;
    host.step()?;
    let dropped = host.step()?;
    assert_eq!(dropped.len(), 1);
    let mut poses = Vec::new();
    for _ in 2..2 * SIM_HZ {
        deliver(&mut host, &mut peers)?;
        if host.tick().is_multiple_of(2) {
            let (t, view) = peers[0].1.view().ok_or("no view")?;
            poses.push((t, view[&id(2)].body));
        }
    }
    let actions = peers[0].1.take_actions();
    assert_eq!(actions.len(), 1);
    assert_eq!((actions[0].kind, actions[0].tick), (8, 1));
    assert!(poses[0].1.vel.y < 0);
    assert!((poses.last().ok_or("no pose")?.1.pos.to_f64()[1] - 0.5).abs() < 0.005);
    host.flush()?;
    drop(host);
    let mut reader = ReplayReader::new(log.as_slice())?;
    for tick in 1..=2 * SIM_HZ {
        let frame = reader.next_frame()?.ok_or("short replay")?;
        assert_eq!(frame.tick, tick);
        if tick == 1 {
            assert_eq!(frame.actions, actions);
        } else {
            assert_eq!(frame.actions, Vec::new());
        }
        if let Some((_, body)) = poses.iter().find(|(t, _)| *t == tick) {
            assert_eq!(frame.world[&id(2)], *body);
        }
    }
    assert!(reader.next_frame()?.is_none());
    Ok(())
}

#[test]
fn required_bodies_reserve_slots_and_refreshes_restore_configuration_without_repeating_actions(
) -> Result<(), String> {
    let settings = NetSettings {
        snapshot_every: 1,
        interest_radius_m: 10.,
        relevancy_hold_ticks: 0,
        max_relevant: 2,
        ..NetSettings::default()
    };
    let mut host = Server::new(settings, std::io::sink())?;
    for (i, x) in [(1, 0.), (2, 1.), (3, 500.)] {
        host.insert(id(i), at(x))?;
    }
    let conn = host.connect(id(1))?;
    let mut peers = [(conn, Client::new(conn))];
    host.set_required(conn, &[id(3)])?;
    assert!(host.set_required(conn, &[id(2), id(3)]).is_err());
    host.publish(id(3), Scope::Configuration, 5, vec![33])?;
    host.publish(id(3), Scope::Object, 6, vec![22])?;
    for _ in 0..=5 * SIM_HZ {
        deliver(&mut host, &mut peers)?;
    }
    let client = &mut peers[0].1;
    assert_eq!(host.stats.full, 2);
    assert_eq!(client.take_actions().len(), 2);
    assert_eq!(client.configuration(id(3), 5), Some(&[33][..]));
    assert!(!client.view().ok_or("no view")?.1.contains_key(&id(2)));
    host.set_required(conn, &[])?;
    deliver(&mut host, &mut peers)?;
    assert!(peers[0].1.configuration(id(3), 5).is_none());
    assert!(peers[0].1.view().ok_or("no view")?.1.contains_key(&id(2)));
    Ok(())
}

#[test]
fn partial_snapshots_and_lost_acks_converge_without_repeating_events() -> Result<(), String> {
    use genos_net::link::{LinkConfig, MemLink};
    let config = LinkConfig {
        latency_ms: 95.,
        jitter_ms: 50.,
        loss_pct: 15.,
        seed: 17,
    };
    let mut up = MemLink::new(config);
    let mut down = MemLink::new(LinkConfig { seed: 99, ..config });
    let mut server = Server::new(NetSettings::default(), std::io::sink())?;
    for index in 0..160 {
        server.insert(id(index), at(f64::from(index)))?;
    }
    let conn = server.connect(id(0))?;
    let mut client = Client::new(conn);
    let mut received = Vec::new();
    for tick in 1..=420 {
        let now = server.now_us();
        if tick == 50 {
            up.drop_next(6);
            client.queue_action(now, 77, vec![23; 512])?;
        }
        if tick == 120 {
            down.drop_next(8);
            server.publish(id(1), Scope::Configuration, 1, vec![12; 512])?;
            server.publish(id(0), Scope::Global, 21, vec![1])?;
        }
        for bytes in down.receive(now) {
            client.receive(now, &bytes)?;
        }
        up.send(now, client.send(now, None));
        for bytes in up.receive(now) {
            server.receive(conn, &bytes)?;
        }
        received.extend(server.take_requests());
        if tick <= 240 {
            for index in 0..160 {
                server.body_mut(id(index)).ok_or("missing body")?.pos.z += 1500;
            }
        }
        for (_, parts) in server.step()? {
            for bytes in parts {
                down.send(now, bytes);
            }
        }
    }
    assert!(up.stats().dropped >= 6 && down.stats().dropped >= 8);
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].data, vec![23; 512]);
    assert_eq!(client.configuration(id(1), 1), Some(&[12; 512][..]));
    assert_eq!(
        client
            .take_actions()
            .iter()
            .map(|a| a.kind)
            .collect::<Vec<_>>(),
        [1, 21]
    );
    let (tick, view) = client.view().ok_or("no verified state")?;
    assert!(tick > 390);
    for (key, body) in server.bodies() {
        assert_eq!(view[key].body, *body);
    }
    Ok(())
}

#[test]
fn a_crowded_join_delivers_the_owners_kit_first_and_catches_up_without_disconnect(
) -> Result<(), String> {
    let mut host = Server::new(NetSettings::default(), std::io::sink())?;
    let owner = id(767);
    for i in 0..768 {
        host.insert(id(i), at(f64::from(i)))?;
    }
    let conn = host.connect(owner)?;
    let mut peers = [(conn, Client::new(conn))];
    // The first two ticks feed a single snapshot. A later guest needs the same retained values.
    for kind in [1, 2] {
        for i in 0..768 {
            host.publish(id(i), Scope::Configuration, kind, vec![3; 128])?;
        }
        deliver(&mut host, &mut peers)?;
    }
    assert_eq!(peers[0].1.configuration(owner, 1), Some(&[3; 128][..]));
    let late = host.connect(id(766))?;
    let mut peers = Vec::from(peers);
    peers.push((late, Client::new(late)));
    host.publish(id(750), Scope::Configuration, 2, vec![5])?;
    host.publish(owner, Scope::Global, 3, vec![4])?;
    for _ in 0..SIM_HZ * 4 {
        deliver(&mut host, &mut peers)?;
    }
    for (_, client) in &mut peers {
        assert_eq!(client.view().ok_or("no snapshot")?.1.len(), 768);
        assert_eq!(
            client.take_actions().iter().filter(|a| a.kind == 3).count(),
            1
        );
        for i in 0..768 {
            for kind in [1, 2] {
                let expected = if (i, kind) == (750, 2) {
                    &[5][..]
                } else {
                    &[3; 128][..]
                };
                assert_eq!(
                    client.configuration(id(i), kind),
                    Some(expected),
                    "{i} {kind}"
                );
            }
        }
    }
    assert_eq!(host.stats.disconnected, 0);
    Ok(())
}
