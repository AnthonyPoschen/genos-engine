//! The port gates on a small receiver made of quads, driven by the M4's
//! mechanism data: the eye must see across an empty receiver to the far
//! wall and into the chamber, not into a wall just behind the port.

use genos_weapons::doc::{MeshDoc, Socket};
use genos_weapons::{port, Mechanism};

fn m4() -> Mechanism {
    let path = format!("{}/../../assets/weapons/m4_rifle.weapon", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    Mechanism::parse(&text).unwrap_or_else(|e| unreachable!("{path}: {e}"))
}

fn quad(doc: &mut MeshDoc, part: &str, corners: [[f64; 3]; 4]) {
    let base = u64::try_from(doc.vertices.len()).unwrap_or(0);
    let ids: Vec<u64> = (0..4).map(|k| base + k).collect();
    for (id, c) in ids.iter().zip(corners) {
        doc.vertices.insert(*id, c);
    }
    doc.faces.push(ids.clone());
    doc.parts.entry(part.to_owned()).or_default().1.extend(ids);
}

/// The cover over the port, a bolt carrier behind it, the barrel extension's
/// rear face ahead of the port, and the receiver's inner wall at `wall_x`.
fn receiver(wall_x: f64) -> MeshDoc {
    let mut d = MeshDoc::default();
    d.sockets.push(Socket { name: "ejection_port".into(), bone: Some("weapon".into()), position: [-0.0141, 0.049, 0.095] });
    quad(&mut d, "ejection_port_cover", [[-0.0141, 0.0387, 0.057], [-0.0141, 0.0387, 0.133], [-0.0141, 0.057, 0.133], [-0.0141, 0.057, 0.057]]);
    quad(&mut d, "bolt_carrier", [[-0.008, 0.035, 0.03], [-0.008, 0.035, 0.104], [-0.008, 0.055, 0.104], [-0.008, 0.055, 0.03]]);
    quad(&mut d, "barrel_extension", [[-0.009, 0.035, 0.1255], [0.009, 0.035, 0.1255], [0.009, 0.053, 0.1255], [-0.009, 0.053, 0.1255]]);
    quad(&mut d, "upper_receiver", [[wall_x, 0.02, 0.0], [wall_x, 0.02, 0.14], [wall_x, 0.07, 0.14], [wall_x, 0.07, 0.0]]);
    d
}

#[test]
fn the_port_view_sees_across_an_empty_receiver_and_fails_on_a_wall_behind_the_port() {
    let m = m4();
    let hollow = port::port_view(&m, &receiver(0.0095), None);
    assert!(hollow.ok, "{}", hollow.detail);
    let walled = port::port_view(&m, &receiver(-0.0095), None);
    assert!(!walled.ok, "a wall 4.6 mm behind the port passed: {}", walled.detail);
    assert!(walled.detail.contains("upper_receiver at 4.6 mm"), "{}", walled.detail);
}

#[test]
fn the_port_casings_clear_the_open_cover_and_fail_when_thrown_into_it() {
    let m = m4();
    let doc = receiver(0.0095);
    let g = port::port_casings(&m, &doc, 16);
    assert!(g.ok, "{}", g.detail);
    let mut down = m.clone();
    down.ejection.direction = [-0.5, -0.85, 0.0];
    down.ejection.spread_deg = 0.0;
    assert!(!port::port_casings(&down, &doc, 16).ok, "a casing thrown down into the open cover passed");
}

#[test]
fn the_m4_names_an_offset_sight_turned_to_the_left() {
    let m = m4();
    let offset = m.sights.iter().find(|s| s.name == "offset").map(|s| (s.slot.as_str(), s.roll_deg));
    assert_eq!(offset, Some(("optic_offset", -45.0)));
    // One source for the eye relief: the fitted optic's (the ACOG's 38 mm).
    let primary = m.sights.iter().find(|s| s.name == "primary").cloned().unwrap_or_else(|| m.sights[0].clone());
    assert_eq!(primary.eye_relief, None, "the sight repeats an eye relief its optics give");
    assert_eq!(m.eye_relief(&primary, "assets/meshes/m4/optic_acog.json"), Some(0.038));
    assert_eq!(m.eye_relief(&primary, "assets/meshes/m4/optic_iron.json"), Some(0.08));
}
