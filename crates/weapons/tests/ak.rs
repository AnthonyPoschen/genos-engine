//! The AK's rules (no hold-open) and the weapon finish.

use genos_weapons::finish::Finish;
use genos_weapons::hands::{reload_plan, HandKind};
use genos_weapons::state::{Action, Bolt, Chamber, Event, Outcome, WeaponState};
use genos_weapons::Mechanism;

fn weapon(name: &str) -> Mechanism {
    let path = format!("{}/../../assets/weapons/{name}.weapon", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    Mechanism::parse(&text).unwrap_or_else(|e| unreachable!("{path}: {e}"))
}

#[test]
fn an_ak_has_no_hold_open_so_an_empty_reload_is_a_magazine_then_a_rack() {
    let m = weapon("ak_rifle");
    assert!(!m.hold_open);
    let mut s = WeaponState::loaded(&m);
    s.mag = Some(0);
    assert_eq!(s.apply(&m, Event::Fire, 0), Outcome::Started(Action::Fire));
    assert_eq!((s.chamber, s.bolt), (Chamber::Empty, Bolt::Forward), "the last shot closes the bolt on an empty chamber");
    assert_eq!(s.reload_kind(), "rack");
    assert_eq!(reload_plan(&s), [HandKind::MagTactical, HandKind::Rack]);
    assert!(weapon("m4_rifle").hold_open, "the M4 keeps its bolt catch");
}

#[test]
fn a_finish_is_two_bytes_and_the_ak_gives_new_instances_its_default() {
    let f = weapon("ak_rifle").finish.unwrap_or_else(|| unreachable!("the AK has a default finish"));
    assert!((f.wear() - 0.25).abs() < 0.003 && (f.dirt() - 0.45).abs() < 0.003, "{f:?}");
    assert_eq!(Finish::decode(f.encode()), f);
    assert_eq!(f.with(Some(1.0), None), Finish { wear: 255, dirt: f.dirt });
    assert_eq!(weapon("m4_rifle").finish, None, "the M4 draws its maps as baked until a finish is set");
    let bad = genos_json::parse(r#"{"wear": 1.5, "dirt": 0}"#).unwrap_or(genos_json::Value::Null);
    assert!(Finish::from_json(Some(&bad)).is_err(), "a wear over 1 is refused");
}
