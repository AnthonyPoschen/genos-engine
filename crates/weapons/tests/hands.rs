//! The hand actions: which reload the state asks for, the events at a human
//! clip's markers, and the rack timed by those markers.

use genos_weapons::hands::{self, HandClip, HandKind};
use genos_weapons::motion::{self, HandTiming};
use genos_weapons::state::{Bolt, Chamber, Event, WeaponState};
use genos_weapons::{Mechanism, Role};

fn weapon(name: &str) -> Mechanism {
    let path = format!("{}/../../assets/weapons/{name}.weapon", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    Mechanism::parse(&text).unwrap_or_else(|e| unreachable!("{path}: {e}"))
}

fn clip(text: &str, duration: f64) -> HandClip {
    let value = genos_json::parse(text).unwrap_or_else(|e| unreachable!("{e}"));
    HandClip::from_json("test", duration, &value).unwrap_or_else(|e| unreachable!("{e}"))
}

/// Play `kind`'s events on `s` at the clip's markers, the clip starting at tick 0.
fn play(m: &Mechanism, s: &mut WeaponState, kind: HandKind, c: &HandClip) {
    for (at, event) in hands::events(kind, c, m.capacity).unwrap_or_else(|e| unreachable!("{e}")) {
        s.apply(m, event, m.tick_at(at));
    }
}

const MAG: &str = r#"{"markers": {"grab": 0.5, "pull": 0.85, "seat": 1.9, "press": 2.65, "release": 2.71},
    "reach": [{"grip": "magazine", "start": 0.1, "on": "grab", "off": "grab", "end": 0.75, "wrist": [0.05, -0.09, 0]}],
    "carry": {"from": "grab", "to": 2.2}}"#;

#[test]
fn a_reload_is_tactical_with_a_round_chambered_and_empty_with_the_bolt_locked_and_the_bolt_ends_forward() {
    for name in ["m4_rifle", "pistol"] {
        let m = weapon(name);
        let c = clip(MAG, 3.2);
        // Rounds left, a round chambered: the tactical change, no rack.
        let mut s = WeaponState::loaded(&m);
        s.mag = Some(10);
        assert_eq!(hands::reload_plan(&s), vec![HandKind::MagTactical], "{name}");
        play(&m, &mut s, HandKind::MagTactical, &c);
        assert_eq!((s.mag, s.chamber, s.bolt), (Some(m.capacity), Chamber::Loaded, Bolt::Forward), "{name}: tactical");
        // The last shot locks the bolt: the empty change ends with the bolt catch.
        let mut s = WeaponState::loaded(&m);
        s.mag = Some(0);
        s.apply(&m, Event::Fire, 0);
        assert_eq!(s.bolt, Bolt::LockedBack);
        assert_eq!(hands::reload_plan(&s), vec![HandKind::MagEmpty], "{name}");
        let mut late = s;
        late.current = None;
        play(&m, &mut late, HandKind::MagEmpty, &c);
        assert_eq!((late.mag, late.chamber, late.bolt), (Some(m.capacity - 1), Chamber::Loaded, Bolt::Forward), "{name}: empty");
        // A tactical change on a locked bolt leaves it locked: the empty change is the one that releases it.
        let mut wrong = s;
        wrong.current = None;
        play(&m, &mut wrong, HandKind::MagTactical, &c);
        assert_eq!(wrong.bolt, Bolt::LockedBack, "{name}: a tactical change does not chamber a round");
        // No magazine, an empty chamber: a magazine, then a rack.
        let mut s = WeaponState::loaded(&m);
        s.mag = None;
        s.chamber = Chamber::Empty;
        assert_eq!(hands::reload_plan(&s), vec![HandKind::MagTactical, HandKind::Rack], "{name}");
    }
}

#[test]
fn a_rack_holds_the_handle_back_until_the_clips_release_marker() {
    let m = weapon("m4_rifle");
    let c = clip(r#"{"markers": {"grab": 0.5, "pull": 0.7, "release": 0.95}}"#, 1.5);
    let timing = hands::timing(HandKind::Rack, &c);
    let t = timing.unwrap_or(HandTiming { pull: 0.0, release: 0.0 });
    assert!((t.pull - 0.2).abs() < 1e-9 && (t.release - 0.45).abs() < 1e-9, "{t:?}");
    let mut s = WeaponState::loaded(&m);
    s.apply(&m, Event::Rack, 0);
    let value = |t: f64, timed: Option<HandTiming>, role: Role| motion::role_values_timed(&m, &s, t, &[], timed).into_iter().find(|(r, _)| *r == role).map_or(-1.0, |(_, v)| v);
    // The mechanism's own timing lets the handle go at 65 % of 0.45 s; the clip holds it to 0.45 s.
    assert!(value(0.40, None, Role::ChargingHandle) < 0.08, "the default rack has let go by 0.40 s");
    assert!((value(0.40, timing, Role::ChargingHandle) - 0.08).abs() < 1e-9, "the hand still holds the handle back");
    assert!((value(0.40, timing, Role::BoltCarrier) - 0.08).abs() < 1e-9, "the carrier follows it");
    assert!(value(0.45 + 0.06, timing, Role::ChargingHandle).abs() < 1e-9, "home after the spring");
    // A clock a little before the event's tick reads the action's start, not the state before it.
    assert!(value(-0.001, timing, Role::ChargingHandle).abs() < 1e-12);
}

#[test]
fn a_clip_without_a_marker_its_action_needs_is_refused() {
    let c = clip(r#"{"markers": {"grab": 0.5, "pull": 0.7}}"#, 1.0);
    assert!(hands::events(HandKind::Rack, &c, 30).is_err_and(|e| e.contains("release")));
    assert!(HandClip::from_json("bad", 1.0, &genos_json::parse(r#"{"markers": {"grab": 2.0}}"#).unwrap_or(genos_json::Value::Null)).is_err(), "a marker past the clip's end");
}

#[test]
fn overlapping_reach_windows_hand_over_from_one_grip_to_the_next() {
    let c = clip(r#"{"reach": [{"grip": "magazine", "start": 0, "on": 0.1, "off": 1.0, "end": 1.2}, {"grip": "release", "start": 1.0, "on": 1.2, "off": 1.3, "end": 1.5}]}"#, 2.0);
    let at = |t: f64| c.reaches_at(t).into_iter().map(|(r, w)| (r.grip.clone(), (w * 1000.0).round() / 1000.0)).collect::<Vec<_>>();
    assert_eq!(at(0.5), vec![("magazine".to_owned(), 1.0)]);
    assert_eq!(at(1.1), vec![("magazine".to_owned(), 0.5), ("release".to_owned(), 0.5)]);
    assert_eq!(at(1.6), Vec::new());
}

#[test]
fn each_weapon_maps_every_hand_action_to_a_clip_and_every_grip_to_its_socket() {
    for (name, rack, handle) in [("m4_rifle", "rack_handle", "charging_handle_grab"), ("pistol", "rack_slide", "slide_grab")] {
        let m = weapon(name);
        assert_eq!(m.hands.clip(HandKind::Rack), Some(rack));
        assert_eq!(m.hands.socket("handle"), Some(handle));
        for kind in HandKind::ALL {
            assert!(m.hands.clip(kind).is_some(), "{name} has a clip for {}", kind.name());
        }
    }
}
