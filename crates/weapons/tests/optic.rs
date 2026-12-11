#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

//! The M4's optic data and the optics of aiming (`docs/systems/scopes.md`).

use genos_weapons::mechanism::Mechanism;
use genos_weapons::optic::{Bore, OpticKind, SightFrame, MOA};

fn m4() -> Mechanism {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/weapons/m4_rifle.weapon");
    Mechanism::parse(&std::fs::read_to_string(path).expect("m4 weapon")).expect("parses")
}

fn line() -> (SightFrame, Bore) {
    // The ACOG's sight line 66 mm over the bore, the muzzle 43 cm ahead.
    (
        SightFrame { origin: [0.0, 0.11, -0.025], axis: [0.0, 0.0, 1.0], up: [0.0, 1.0, 0.0] },
        Bore { muzzle: [0.0, 0.044, 0.4795], dir: [0.0, 0.0, 1.0] },
    )
}

#[test]
fn every_optic_option_of_the_m4_has_its_data() {
    let m = m4();
    let acog = m.optic_for("assets/meshes/m4/optic_acog.json").expect("acog");
    assert_eq!(acog.kind, OpticKind::Magnified);
    assert!((acog.magnification - 4.0).abs() < 1e-9 && (acog.eye_relief - 0.038).abs() < 1e-9);
    for doc in ["optic_red_dot", "riser_mini_reflex", "offset_mount_reflex", "offset_mount_red_dot", "optic_holographic"] {
        let o = m.optic_for(&format!("assets/meshes/m4/{doc}.json"));
        assert!(o.is_some_and(|o| o.kind != OpticKind::Magnified), "{doc} has no reflex optic data");
    }
}

#[test]
fn a_reflex_dot_has_no_parallax_at_its_distance_and_some_elsewhere() {
    let m = m4();
    let dot = m.optic_for("assets/meshes/m4/riser_mini_reflex.json").expect("mini reflex");
    let (sight, bore) = line();
    let off_axis = sight.eye(dot.eye_relief, [0.006, -0.004, 0.0]);
    let at_zero = dot.parallax(&sight, &bore, off_axis, dot.parallax_free_m) / MOA;
    let near = dot.parallax(&sight, &bore, off_axis, 10.0) / MOA;
    assert!(at_zero < 1e-6, "{at_zero} MOA at the parallax-free distance");
    // 7.2 mm of eye offset seen at 10 m against 50 m: about 2 MOA.
    assert!(near > 1.0, "{near} MOA at 10 m");
    // The magnified optic's reticle is a fixed direction: an eye in the exit
    // pupil does not move it against the zero.
    let acog = m.optic_for("assets/meshes/m4/optic_acog.json").expect("acog");
    let moved = sight.eye(acog.eye_relief, [0.003, 0.0, 0.0]);
    let at_zero = acog.parallax(&sight, &bore, moved, acog.zero_m) / MOA;
    assert!(at_zero < 0.15, "{at_zero} MOA for the ACOG at its zero");
}
