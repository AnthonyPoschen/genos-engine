//! The state model's rules, the motion and the replication, on the
//! repository's two weapons.

use genos_weapons::state::{Action, Bolt, Chamber, Event, Outcome, Refusal, WeaponState};
use genos_weapons::hands::HandSet;
use genos_weapons::{casing, gates, motion, net, Mechanism, Role};

fn weapon(name: &str) -> Mechanism {
    let path = format!("{}/../../assets/weapons/{name}.weapon", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    Mechanism::parse(&text).unwrap_or_else(|e| unreachable!("{path}: {e}"))
}

/// Ticks after `seconds` of action, so the next event is not refused as busy.
fn after(m: &Mechanism, tick: u32, seconds: f64) -> u32 {
    tick + m.ticks(seconds) + 1
}

#[test]
fn a_shot_feeds_the_next_round_and_the_last_round_locks_the_bolt_open() {
    for name in ["m4_rifle", "pistol"] {
        let m = weapon(name);
        let mut s = WeaponState::loaded(&m);
        s.mag = Some(1);
        assert_eq!(s.apply(&m, Event::Fire, 0), Outcome::Started(Action::Fire));
        assert_eq!((s.mag, s.chamber, s.bolt), (Some(0), Chamber::Loaded, Bolt::Forward), "{name}");
        s.apply(&m, Event::TriggerRelease, 1);
        let t = after(&m, 0, m.cycle.seconds);
        assert_eq!(s.apply(&m, Event::Fire, t), Outcome::Started(Action::Fire));
        assert_eq!((s.mag, s.chamber, s.bolt), (Some(0), Chamber::Empty, Bolt::LockedBack), "{name}: the last round locks open");
        assert!(s.current.is_some_and(|c| c.to_locked));
    }
}

#[test]
fn the_last_round_with_no_magazine_closes_the_bolt_on_an_empty_chamber() {
    let m = weapon("m4_rifle");
    let mut s = WeaponState::loaded(&m);
    s.apply(&m, Event::MagOut, 0);
    s.apply(&m, Event::Fire, after(&m, 0, m.durations.mag_out));
    assert_eq!((s.chamber, s.bolt), (Chamber::Empty, Bolt::Forward));
}

#[test]
fn a_semi_detent_needs_the_trigger_released_and_auto_does_not() {
    let m = weapon("m4_rifle");
    let mut s = WeaponState::loaded(&m);
    s.selector = m.detent("semi").unwrap_or(1);
    s.apply(&m, Event::Fire, 0);
    let t = after(&m, 0, m.cycle.seconds);
    assert_eq!(s.apply(&m, Event::Fire, t), Outcome::Refused(Refusal::TriggerNotReset));
    s.apply(&m, Event::TriggerRelease, t);
    assert_eq!(s.apply(&m, Event::Fire, t), Outcome::Started(Action::Fire));
    s.selector = m.detent("auto").unwrap_or(2);
    let t2 = after(&m, t, m.cycle.seconds);
    assert_eq!(s.apply(&m, Event::Fire, t2), Outcome::Started(Action::Fire), "auto fires with the trigger held");
}

#[test]
fn safe_blocks_the_trigger_and_a_busy_cycle_refuses_the_next_action() {
    let m = weapon("m4_rifle");
    let mut s = WeaponState::loaded(&m);
    s.apply(&m, Event::Selector(m.detent("safe").unwrap_or(0)), 0);
    assert_eq!(s.apply(&m, Event::Fire, 0), Outcome::Refused(Refusal::Safe));
    s.apply(&m, Event::Selector(m.detent("semi").unwrap_or(1)), 0);
    s.apply(&m, Event::Fire, 0);
    assert_eq!(s.apply(&m, Event::MagOut, 1), Outcome::Refused(Refusal::Busy));
    assert_eq!(s.apply(&m, Event::Selector(9), 1), Outcome::Refused(Refusal::NoDetent));
}

#[test]
fn a_tactical_reload_needs_no_rack() {
    let m = weapon("m4_rifle");
    let mut s = WeaponState::loaded(&m);
    s.mag = Some(4);
    s.apply(&m, Event::MagOut, 0);
    assert_eq!(s.reload_kind(), "tactical");
    let t = after(&m, 0, m.durations.mag_out);
    s.apply(&m, Event::MagIn(30), t);
    assert_eq!((s.mag, s.chamber, s.rounds()), (Some(30), Chamber::Loaded, 31), "30 + 1");
    assert_eq!(s.apply(&m, Event::Fire, after(&m, t, m.durations.mag_in)), Outcome::Started(Action::Fire));
}

#[test]
fn an_empty_reload_needs_the_bolt_catch_or_a_rack() {
    for name in ["m4_rifle", "pistol"] {
        let m = weapon(name);
        let mut s = WeaponState::loaded(&m);
        s.mag = Some(0);
        s.apply(&m, Event::Fire, 0);
        s.apply(&m, Event::TriggerRelease, 0);
        let mut t = after(&m, 0, m.cycle.seconds);
        assert_eq!(s.reload_kind(), "empty");
        s.apply(&m, Event::MagOut, t);
        t = after(&m, t, m.durations.mag_out);
        assert_eq!(s.apply(&m, Event::MagIn(m.capacity + 1), t), Outcome::Refused(Refusal::TooManyRounds));
        s.apply(&m, Event::MagIn(m.capacity), t);
        t = after(&m, t, m.durations.mag_in);
        assert_eq!(s.bolt, Bolt::LockedBack, "{name}: a magazine does not close the bolt");
        assert_eq!(s.apply(&m, Event::Fire, t), Outcome::Refused(Refusal::BoltOpen));
        let mut racked = s;
        assert_eq!(s.apply(&m, Event::BoltCatchRelease, t), Outcome::Started(Action::BoltCatchRelease));
        racked.apply(&m, Event::Rack, t);
        for w in [s, racked] {
            assert_eq!((w.chamber, w.bolt, w.mag), (Chamber::Loaded, Bolt::Forward, Some(m.capacity - 1)), "{name}");
        }
        assert_eq!(s.apply(&m, Event::BoltCatchRelease, after(&m, t, 1.0)), Outcome::Refused(Refusal::BoltForward));
    }
}

#[test]
fn a_rack_ejects_the_chambered_round_and_feeds_the_next() {
    let m = weapon("pistol");
    let mut s = WeaponState::loaded(&m);
    let before = s.rounds();
    s.apply(&m, Event::Rack, 0);
    assert_eq!(s.current.map(|c| c.ejected), Some(Chamber::Loaded));
    assert_eq!(s.rounds(), before - 1, "the live round left through the port");
    assert!(s.port_open);
}

#[test]
fn a_dry_fire_drops_the_hammer_only() {
    let m = weapon("m4_rifle");
    let mut s = WeaponState::loaded(&m);
    s.chamber = Chamber::Empty;
    s.mag = Some(5);
    assert_eq!(s.apply(&m, Event::Fire, 0), Outcome::Started(Action::DryFire));
    assert_eq!((s.mag, s.chamber, s.shots), (Some(5), Chamber::Empty, 0));
}

#[test]
fn the_cycle_runs_back_and_forward_and_ends_at_the_lock_on_the_last_round() {
    let m = weapon("m4_rifle");
    let mut s = WeaponState::loaded(&m);
    s.apply(&m, Event::Fire, 0);
    let value = |s: &WeaponState, t: f64, role: Role| motion::role_values(&m, s, t, &[]).into_iter().find(|(r, _)| *r == role).map_or(-1.0, |(_, v)| v);
    let mid = m.cycle.seconds * m.cycle.back;
    assert!((value(&s, mid, Role::BoltCarrier) - 0.08).abs() < 1e-9, "full travel at the end of the stroke");
    assert!(value(&s, m.cycle.seconds * 0.2, Role::ChargingHandle).abs() < 1e-12, "the handle stays forward while firing");
    assert!(value(&s, m.cycle.seconds + 0.01, Role::BoltCarrier).abs() < 1e-12, "forward again");
    let mut last = WeaponState::loaded(&m);
    last.mag = Some(0);
    last.apply(&m, Event::Fire, 0);
    assert!((value(&last, m.cycle.seconds + 0.01, Role::BoltCarrier) - m.lock_value).abs() < 1e-9, "held at the lock");
    assert!((value(&last, 1.0, Role::BoltCatch) + 8.0).abs() < 1e-9, "the bolt catch is up");
    // A pull on the charging handle drags the carrier with it.
    let mut r = WeaponState::loaded(&m);
    r.apply(&m, Event::Rack, 0);
    let t = m.durations.rack * 0.6;
    assert!((value(&r, t, Role::ChargingHandle) - 0.08).abs() < 1e-9);
    assert!((value(&r, t, Role::BoltCarrier) - 0.08).abs() < 1e-9);
}

#[test]
fn the_pistol_barrel_tilts_only_after_the_slide_unlocks() {
    let m = weapon("pistol");
    let tilt = |slide: f64| motion::role_values(&m, &WeaponState::loaded(&m), 0.0, &[(Role::Slide, slide)]).into_iter().find(|(r, _)| *r == Role::Barrel).map_or(-1.0, |(_, v)| v);
    assert!(tilt(0.002).abs() < 1e-12);
    assert!((tilt(0.0055) - 1.25).abs() < 1e-9);
    assert!((tilt(0.03) - 2.5).abs() < 1e-9);
}

#[test]
#[expect(clippy::many_single_char_names, reason = "the skinning formula in its usual letters")]
fn a_turn_keeps_its_pivot_and_the_dual_quaternion_moves_points_the_same() {
    let m = weapon("m4_rifle");
    let rig = m.rig(Role::EjectionPortCover).unwrap_or_else(|| unreachable!());
    let r = motion::rig_transform(rig, 90.0);
    let p = r.apply(rig.pivot);
    assert!((0..3).all(|k| (p[k] - rig.pivot[k]).abs() < 1e-12));
    let up = r.turn([0.0, 1.0, 0.0]);
    assert!((up[0] + 1.0).abs() < 1e-9, "the cover swings out to the right (-x): {up:?}");
    // The skinning formula of genos-scene: t = 2 (w_r d - w_d r + r x d).
    let [q, d] = r.dual_quat();
    let t = [
        2.0 * (q[3] * d[0] - d[3] * q[0] + (q[1] * d[2] - q[2] * d[1])),
        2.0 * (q[3] * d[1] - d[3] * q[1] + (q[2] * d[0] - q[0] * d[2])),
        2.0 * (q[3] * d[2] - d[3] * q[2] + (q[0] * d[1] - q[1] * d[0])),
    ];
    assert!((0..3).all(|k| (t[k] - r.trans[k]).abs() < 1e-12));
}

#[test]
fn the_state_round_trips_through_its_bytes_and_the_hash_names_it() {
    let m = weapon("m4_rifle");
    let mut s = WeaponState::loaded(&m);
    s.apply(&m, Event::Fire, 77);
    let back = net::decode(&net::encode(&s)).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(back, s);
    let mut other = s;
    other.mag = Some(3);
    assert_ne!(net::hash(&s), net::hash(&other));
}

#[test]
fn a_predicted_shot_is_reconciled_to_the_server_state() {
    let m = weapon("m4_rifle");
    let start = WeaponState::loaded(&m);
    let mut server = start;
    let mut client = net::Predictor::new(start, 0);
    // The client fires at tick 10 and predicts the round at once.
    client.input(&m, 10, Event::Fire);
    assert_eq!(client.predicted.mag, Some(28));
    // The server had a magazine change at tick 5 the client did not know of:
    // the shot is refused there (busy), so the prediction was wrong.
    server.apply(&m, Event::MagOut, 5);
    server.apply(&m, Event::Fire, 10);
    let wrong = client.reconcile(&m, &HandSet::default(), server, 10);
    assert!(wrong);
    assert_eq!(client.predicted, server);
    assert_eq!(client.pending.len(), 0);
    // An input after the confirmed tick is applied again on top.
    client.input(&m, 300, Event::MagIn(30));
    let mut confirmed = server;
    confirmed.apply(&m, Event::TriggerRelease, 200);
    client.reconcile(&m, &HandSet::default(), confirmed, 200);
    assert_eq!(client.predicted.mag, Some(30));
}

#[test]
fn every_client_throws_the_same_casing_from_the_same_shot() {
    let m = weapon("m4_rifle");
    let a = casing::spawn(&m, [-0.014, 0.049, 0.095], 7, 0.0);
    let b = casing::spawn(&m, [-0.014, 0.049, 0.095], 7, 0.0);
    let c = casing::spawn(&m, [-0.014, 0.049, 0.095], 8, 0.0);
    assert_eq!(a, b);
    assert_ne!(a.vel, c.vel);
    let speed = (a.vel[0] * a.vel[0] + a.vel[1] * a.vel[1] + a.vel[2] * a.vel[2]).sqrt();
    assert!((m.ejection.speed[0]..=m.ejection.speed[1]).contains(&speed));
    let later = casing::at(&a, -0.5, 1.0).unwrap_or_else(|| unreachable!());
    assert!(later.pos[1] >= -0.5 && later.bounces >= 1, "it lands and bounces: {later:?}");
    assert!(casing::at(&a, -0.5, m.ejection.lifetime + 0.1).is_none(), "and is gone after its lifetime");
}

#[test]
fn the_travel_gate_fails_a_follower_mapped_past_its_travel() {
    let mut m = weapon("m4_rifle");
    let (s, e, end) = gates::full_cycle(&m);
    assert!(gates::travel(&m, &gates::run(&m, s, &e, end)).ok);
    if let Some(f) = m.roles.iter_mut().find_map(|r| r.follows.as_mut()) {
        f.map = vec![[0.0, 0.0], [0.08, 0.1]];
    }
    assert!(!gates::travel(&m, &gates::run(&m, s, &e, end)).ok);
}

#[test]
fn the_lock_and_reload_gates_fail_a_broken_state_model() {
    let m = weapon("pistol");
    assert!(gates::lock_open(&m).ok && gates::reloads(&m).ok);
    let never_locks = gates::lock_open_with(&m, &mut |s, m, e, t| {
        let o = s.apply(m, e, t);
        s.bolt = Bolt::Forward;
        o
    });
    assert!(!never_locks.ok);
    let auto_chamber = gates::reloads_with(&m, &mut |s, m, e, t| {
        let o = s.apply(m, e, t);
        if matches!(e, Event::MagIn(_)) {
            s.bolt = Bolt::Forward;
            s.chamber = Chamber::Loaded;
        }
        o
    });
    assert!(!auto_chamber.ok);
}

#[test]
fn a_document_that_is_not_a_weapon_is_refused_with_the_reason() {
    assert!(Mechanism::parse("{\"format\":\"genos-mesh-document\"}").is_err());
    let m = weapon("m4_rifle");
    let text = std::fs::read_to_string(format!("{}/../../assets/weapons/m4_rifle.weapon", env!("CARGO_MANIFEST_DIR"))).unwrap_or_default();
    let bad = text.replace("\"role\": \"hammer\"", "\"role\": \"firing_pin\"");
    let err = Mechanism::parse(&bad).err().unwrap_or_default();
    assert!(err.contains("firing_pin is not a weapon role"), "{err}");
    assert_eq!(m.rig(Role::Slide), None, "the M4 has no slide");
}
