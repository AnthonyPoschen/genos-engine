//! A worn slot option gives or overrides a character socket: the outermost
//! worn layer that gives it wins (A3 round 4: the rifle's butt goes on the
//! skin, the coat or the plate carrier, whichever is outermost).

use std::collections::BTreeMap;

use genos_docstore::Editable;
use genos_json::{parse, Value};
use genos_meshkernel::layers::resolved_sockets;
use genos_meshkernel::{primitives, Mesh};

fn run(mesh: &mut Mesh, command: &str) -> Result<Value, String> {
    mesh.run(&parse(command)?).map(|reply| reply.1)
}

/// A body with a skin pocket, a coat (order 1) and a carrier (order 3), each
/// optional and each moving the pocket further out; the carrier also gives a
/// socket the body has not got.
fn dressed() -> Mesh {
    let mut mesh = primitives::cuboid([0.4, 0.6, 0.25]).unwrap_or_default();
    for command in [
        r#"{"command":"set_socket","name":"shoulder_pocket_r","position":[-0.15,1.4,0.14]}"#,
        r#"{"command":"set_socket","name":"weapon","position":[-0.6,0.94,0.13]}"#,
        r#"{"command":"set_slot","name":"coat","order":1,"optional":true,"default":"coat","options":[{"name":"coat","parts":[],"sockets":[{"name":"shoulder_pocket_r","position":[-0.15,1.4,0.165]}]}]}"#,
        r#"{"command":"set_slot","name":"carrier","order":3,"optional":true,"default":"plates","options":[{"name":"plates","parts":[],"sockets":[{"name":"shoulder_pocket_r","position":[-0.15,1.4,0.21]},{"name":"mag_pouch_l","position":[0.09,1.26,0.22]}]}]}"#,
    ] {
        let reply = run(&mut mesh, command);
        assert!(reply.is_ok(), "{command}: {reply:?}");
    }
    mesh
}

fn pocket(mesh: &Mesh, worn: &[(&str, &str)]) -> Option<f64> {
    let worn: BTreeMap<String, String> = worn.iter().map(|(s, o)| ((*s).to_owned(), (*o).to_owned())).collect();
    resolved_sockets(mesh, &worn).iter().find(|s| s.name == "shoulder_pocket_r").map(|s| s.position[2])
}

#[test]
fn the_outermost_worn_layer_gives_the_shoulder_pocket_and_taking_it_off_gives_the_one_under_it() {
    let mesh = dressed();
    assert_eq!(pocket(&mesh, &[]), Some(0.21), "both worn by default: the carrier's");
    assert_eq!(pocket(&mesh, &[("carrier", "none")]), Some(0.165), "the carrier off: the coat's");
    assert_eq!(pocket(&mesh, &[("carrier", "none"), ("coat", "none")]), Some(0.14), "both off: the body's");
    assert_eq!(pocket(&mesh, &[("coat", "none")]), Some(0.21), "the coat off under the carrier: still the carrier's");
    let worn = BTreeMap::from([("carrier".to_owned(), "none".to_owned())]);
    let names: Vec<String> = resolved_sockets(&mesh, &worn).into_iter().map(|s| s.name).collect();
    assert!(!names.contains(&"mag_pouch_l".to_owned()), "a socket only the carrier gives goes with it: {names:?}");
    assert!(names.contains(&"weapon".to_owned()), "the body's other sockets stay");
}

#[test]
fn an_options_sockets_save_and_load_and_the_same_choice_resolves_the_same_way() {
    let mesh = dressed();
    let again = Mesh::load_text(&mesh.save_text()).unwrap_or_default();
    for worn in [vec![], vec![("carrier", "none")], vec![("carrier", "none"), ("coat", "none")]] {
        assert_eq!(pocket(&again, &worn), pocket(&mesh, &worn), "after a save, wearing {worn:?}");
    }
    let mut bad = dressed();
    let reply = run(&mut bad, r#"{"command":"set_slot","name":"helmet","order":4,"optional":true,"options":[{"name":"lid","parts":[],"sockets":[{"name":"nvg","position":[0,1.8]}]}]}"#);
    assert!(reply.is_err_and(|e| e.contains("sockets")), "a bad option socket is refused");
}
